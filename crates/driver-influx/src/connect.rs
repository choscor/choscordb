use crate::{
    reply::{failure, statements},
    store::InfluxStore,
};
use async_trait::async_trait;
use choscordb_driver_api::{ErrorKind, NosqlEngine, Result};
use choscordb_nosql::{
    Endpoint, HTTP_GREETING, Http, HttpReply, HttpRequest, Login, Method, Server, TimeSeries,
    authorization, error::invalid, header,
};
use std::sync::Arc;

const PING: &str = "/ping";
const VERSION: &str = "x-influxdb-version";

pub struct Influx {
    pub(crate) endpoint: Endpoint,
    login: Login,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Generation {
    InfluxQl,
    Sql,
}

pub(crate) fn path(base: &str, parameters: &[(&str, &str)]) -> String {
    let mut path = base.to_owned();
    for (index, (name, value)) in parameters.iter().enumerate() {
        path.push(if index == 0 { '?' } else { '&' });
        path.push_str(name);
        path.push('=');
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                path.push(char::from(byte));
            } else {
                path.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    path
}

impl Influx {
    pub(crate) async fn send(
        &self,
        http: &mut Http,
        method: Method,
        path: &str,
        body: (&str, &[u8]),
    ) -> Result<HttpReply> {
        let mut headers = vec![(header::CONTENT_TYPE, body.0.to_owned())];
        if let Some(authorization) = authorization(&self.login, "Token") {
            headers.push((header::AUTHORIZATION, authorization));
        }
        let sent = HttpRequest {
            method,
            path,
            headers: &headers,
            body: body.1,
        };
        let reply = http.send(&self.endpoint, &sent).await?;
        if reply.is_success() {
            Ok(reply)
        } else if path == PING && reply.denies_a_request() && reply.header(VERSION).is_none() {
            Err(self.endpoint.stranger())
        } else {
            Err(failure(&reply))
        }
    }

    async fn generation(&self, http: &mut Http) -> Result<Generation> {
        let reply = self
            .send(http, Method::GET, PING, ("text/plain", b""))
            .await?;
        let version = reply
            .header(VERSION)
            .ok_or_else(|| invalid("A server answered at this address, but it is not InfluxDB."))?;
        let major = version
            .trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok());
        Ok(match major {
            Some(3..) => Generation::Sql,
            _ => Generation::InfluxQl,
        })
    }
}

#[async_trait]
impl Server for Influx {
    const ENGINE: NosqlEngine = NosqlEngine::InfluxDb;
    const PLAIN_GREETING: &'static [u8] = HTTP_GREETING;
    type Store = InfluxStore;
    type Family = TimeSeries;

    fn new(endpoint: Endpoint, login: Login) -> Self {
        Self { endpoint, login }
    }

    async fn connect(self: &Arc<Self>) -> Result<InfluxStore> {
        let mut http = Http::default();
        let generation = self.generation(&mut http).await?;
        let mut store = InfluxStore::new(self.clone(), http, generation);
        let database = self.login.database.clone();
        if database.is_empty() {
            let reply = store.influxql("", "SHOW DATABASES").await?;
            statements(&self.endpoint, &reply)?;
        } else {
            store.enter(database).await?;
        }
        Ok(store)
    }
}

pub(crate) fn unknown_database(name: &str) -> choscordb_driver_api::DriverError {
    choscordb_driver_api::DriverError::new(
        ErrorKind::InvalidInput,
        format!("The database {name} does not exist."),
    )
}

#[cfg(test)]
mod tests {
    use super::path;

    #[test]
    fn a_parameter_cannot_add_another_parameter() {
        assert_eq!(
            path("/query", &[("db", "a&b=c d"), ("q", "é")]),
            "/query?db=a%26b%3Dc%20d&q=%C3%A9"
        );
    }
}
