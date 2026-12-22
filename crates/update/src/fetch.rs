use std::{io::Write, time::Duration};
use tokio_util::sync::CancellationToken;

const MAX_REDIRECTS: usize = 10;

#[derive(Debug)]
pub(crate) enum FetchError {
    Cancelled,
    Failed,
    Write(std::io::Error),
}

pub(crate) struct Fetch<'a> {
    pub client: &'a reqwest::Client,
    pub allowed: fn(&url::Url) -> bool,
    pub max_bytes: u64,
    pub cancel: &'a CancellationToken,
}

pub(crate) fn client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
}

pub(crate) fn https_from(url: &url::Url, hosts: &[&str]) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|host| hosts.contains(&host))
}

impl Fetch<'_> {
    async fn response(&self, mut url: url::Url) -> Result<reqwest::Response, FetchError> {
        for redirects in 0..=MAX_REDIRECTS {
            let next = tokio::select! {
                _ = self.cancel.cancelled() => return Err(FetchError::Cancelled),
                result = self.client.get(url.clone()).send() => {
                    result.map_err(|_| FetchError::Failed)?
                }
            };
            if !next.status().is_redirection() {
                return Ok(next);
            }
            if redirects == MAX_REDIRECTS {
                break;
            }
            let location = next
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(FetchError::Failed)?;
            url = url.join(location).map_err(|_| FetchError::Failed)?;
            if !(self.allowed)(&url) {
                return Err(FetchError::Failed);
            }
        }
        Err(FetchError::Failed)
    }

    pub(crate) async fn to_file(
        &self,
        url: url::Url,
        file: &mut std::fs::File,
        mut progress: impl FnMut(u64),
    ) -> Result<(), FetchError> {
        let mut response = self.response(url).await?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(FetchError::Failed);
        }
        let mut received = 0u64;
        loop {
            let chunk = tokio::select! {
                _ = self.cancel.cancelled() => return Err(FetchError::Cancelled),
                result = response.chunk() => result.map_err(|_| FetchError::Failed)?,
            };
            let Some(chunk) = chunk else {
                break;
            };
            received = received.saturating_add(chunk.len() as u64);
            if received > self.max_bytes {
                return Err(FetchError::Failed);
            }
            file.write_all(&chunk).map_err(FetchError::Write)?;
            progress(received);
        }
        file.flush().map_err(FetchError::Write)
    }
}
