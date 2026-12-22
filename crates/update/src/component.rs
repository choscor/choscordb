use crate::component_machine::{InstallEvent, InstallPhase, step};
use crate::fetch::{Fetch, FetchError, client, https_from};
use choscordb_driver_api::lowercase_hex;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio_util::sync::CancellationToken;

const HOSTS: [&str; 1] = ["registry.npmjs.org"];
const BYTES_PER_MEGABYTE: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Component {
    pub name: &'static str,
    pub version: &'static str,
    pub url: &'static str,
    pub archive_bytes: u64,
    pub archive_sha256: &'static str,
    pub archive_member: &'static str,
    pub file_name: &'static str,
    pub file_bytes: u64,
    pub file_sha256: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentPhase {
    Missing,
    Downloading,
    Installing,
    Failed,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentStatus {
    pub phase: ComponentPhase,
    pub percent: u8,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
enum ComponentError {
    #[error("the download was cancelled")]
    Cancelled,
    #[error("the download did not finish. Check the internet connection.")]
    Download,
    #[error("the downloaded file is not the expected file.")]
    Integrity,
    #[error("the file cannot be saved in {0}: {1}.")]
    Save(PathBuf, String),
    #[error("an internal fault stopped the download. Try again.")]
    Stopped,
}

struct State {
    phase: InstallPhase,
    received: u64,
    error: Option<ComponentError>,
    cancellation: CancellationToken,
}

impl State {
    fn fire(&mut self, event: InstallEvent) -> bool {
        let Some(next) = step(self.phase, event) else {
            return false;
        };
        self.phase = next;
        true
    }

    fn end(&mut self, outcome: Result<(), ComponentError>) {
        let event = match &outcome {
            Ok(()) => InstallEvent::Installed,
            Err(ComponentError::Cancelled) => InstallEvent::Cancelled,
            Err(_) => InstallEvent::Fail,
        };
        self.fire(event);
        self.error = outcome.err();
    }
}

pub struct ComponentInstaller {
    component: Component,
    destination: PathBuf,
    source: url::Url,
    allowed: fn(&url::Url) -> bool,
    state: Mutex<State>,
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(BYTES_PER_MEGABYTE)
}

fn allowed_component_url(url: &url::Url) -> bool {
    https_from(url, &HOSTS)
}

struct Checked<R> {
    source: R,
    digest: Sha256,
    bytes: u64,
}

impl<R: Read> Checked<R> {
    fn new(source: R) -> Self {
        Self {
            source,
            digest: Sha256::new(),
            bytes: 0,
        }
    }
    fn matches(self, bytes: u64, sha256: &str) -> bool {
        self.bytes == bytes && lowercase_hex(&self.digest.finalize()) == sha256
    }
}

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.source.read(buffer)?;
        self.digest.update(&buffer[..count]);
        self.bytes += count as u64;
        Ok(count)
    }
}

struct CancellableRead<'a, R> {
    source: R,
    cancel: &'a CancellationToken,
}

impl<R: Read> Read for CancellableRead<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        self.source.read(buffer)
    }
}

impl ComponentInstaller {
    pub fn new(component: Component, folder: &Path) -> Result<Arc<Self>, url::ParseError> {
        Ok(Self::with_source(
            component,
            folder,
            url::Url::parse(component.url)?,
            allowed_component_url,
        ))
    }

    fn with_source(
        component: Component,
        folder: &Path,
        source: url::Url,
        allowed: fn(&url::Url) -> bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            component,
            destination: Self::destination(&component, folder),
            source,
            allowed,
            state: Mutex::new(State {
                phase: InstallPhase::Idle,
                received: 0,
                error: None,
                cancellation: CancellationToken::new(),
            }),
        })
    }

    pub fn destination(component: &Component, folder: &Path) -> PathBuf {
        folder
            .join(format!(
                "{}-{}",
                component.name.to_ascii_lowercase(),
                component.version
            ))
            .join(component.file_name)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self, installed: bool) -> ComponentStatus {
        let Component {
            name,
            version,
            archive_bytes,
            file_bytes,
            ..
        } = self.component;
        let total = megabytes(archive_bytes);
        let state = self.state();
        let received = state.received;
        let (phase, percent, text) = match state.phase {
            InstallPhase::Downloading => (
                ComponentPhase::Downloading,
                u8::try_from(received.saturating_mul(100) / archive_bytes.max(1))
                    .unwrap_or(100)
                    .min(100),
                format!(
                    "Downloading the {name} engine: {} of {total} MB",
                    received / BYTES_PER_MEGABYTE
                ),
            ),
            InstallPhase::Installing => (
                ComponentPhase::Installing,
                100,
                format!("Checking and installing the {name} engine\u{2026}"),
            ),
            _ if installed => (
                ComponentPhase::Ready,
                100,
                format!("The {name} engine {version} is on this computer."),
            ),
            InstallPhase::Failed => (
                ComponentPhase::Failed,
                0,
                format!(
                    "Could not install the {name} engine: {}",
                    state.error.as_ref().unwrap_or(&ComponentError::Stopped)
                ),
            ),
            InstallPhase::Idle => (
                ComponentPhase::Missing,
                0,
                format!(
                    "{name} needs its engine, a separate {total} MB download that uses {} MB on disk. Download it once for all {name} connections.",
                    megabytes(file_bytes)
                ),
            ),
        };
        ComponentStatus {
            phase,
            percent,
            text,
        }
    }

    pub fn start(self: &Arc<Self>, runtime: &tokio::runtime::Handle) -> bool {
        let cancellation = {
            let mut state = self.state();
            if !state.fire(InstallEvent::Start) {
                return false;
            }
            state.received = 0;
            state.error = None;
            state.cancellation = CancellationToken::new();
            state.cancellation.clone()
        };
        let installer = self.clone();
        self.supervise(
            runtime,
            async move { installer.install(&cancellation).await },
        );
        true
    }

    fn supervise(
        self: &Arc<Self>,
        runtime: &tokio::runtime::Handle,
        work: impl Future<Output = Result<(), ComponentError>> + Send + 'static,
    ) {
        let installer = self.clone();
        let worker = runtime.spawn(work);
        runtime.spawn(async move {
            let outcome = worker.await.unwrap_or(Err(ComponentError::Stopped));
            installer.state().end(outcome);
        });
    }

    pub fn cancel(&self) {
        self.state().cancellation.cancel();
    }

    fn save_error(&self, error: &io::Error) -> ComponentError {
        let folder = self.destination.parent().unwrap_or(&self.destination);
        ComponentError::Save(folder.to_path_buf(), error.to_string())
    }

    async fn install(self: &Arc<Self>, cancel: &CancellationToken) -> Result<(), ComponentError> {
        let folder = self
            .destination
            .parent()
            .unwrap_or(&self.destination)
            .to_path_buf();
        std::fs::create_dir_all(&folder).map_err(|error| self.save_error(&error))?;
        let mut archive =
            tempfile::tempfile_in(&folder).map_err(|error| self.save_error(&error))?;
        let client = client().map_err(|_| ComponentError::Download)?;
        Fetch {
            client: &client,
            allowed: self.allowed,
            max_bytes: self.component.archive_bytes,
            cancel,
        }
        .to_file(self.source.clone(), &mut archive, |received| {
            self.state().received = received;
        })
        .await
        .map_err(|error| match error {
            FetchError::Cancelled => ComponentError::Cancelled,
            FetchError::Failed => ComponentError::Download,
            FetchError::Write(error) => self.save_error(&error),
        })?;
        self.state().fire(InstallEvent::Fetched);
        let (installer, cancel) = (self.clone(), cancel.clone());
        tokio::task::spawn_blocking(move || installer.unpack(archive, &folder, &cancel))
            .await
            .map_err(|_| ComponentError::Stopped)?
    }

    fn unpack(
        &self,
        mut archive: File,
        folder: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), ComponentError> {
        let failed = |error: io::Error| {
            if cancel.is_cancelled() {
                ComponentError::Cancelled
            } else {
                self.save_error(&error)
            }
        };
        archive.rewind().map_err(failed)?;
        let mut whole = Checked::new(CancellableRead {
            source: &archive,
            cancel,
        });
        io::copy(&mut whole, &mut io::sink()).map_err(failed)?;
        if !whole.matches(self.component.archive_bytes, self.component.archive_sha256) {
            return Err(ComponentError::Integrity);
        }
        archive.rewind().map_err(failed)?;
        let mut package = tar::Archive::new(flate2::read::GzDecoder::new(CancellableRead {
            source: io::BufReader::new(&archive),
            cancel,
        }));
        for entry in package.entries().map_err(failed)? {
            let entry = entry.map_err(failed)?;
            if entry.path().map_err(failed)?.as_ref() != Path::new(self.component.archive_member) {
                continue;
            }
            let mut member = Checked::new(entry.take(self.component.file_bytes + 1));
            let mut file = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
            io::copy(&mut member, &mut file).map_err(failed)?;
            if !member.matches(self.component.file_bytes, self.component.file_sha256) {
                return Err(ComponentError::Integrity);
            }
            file.flush().map_err(failed)?;
            file.as_file().sync_all().map_err(failed)?;
            return file
                .persist(&self.destination)
                .map(drop)
                .map_err(|error| failed(error.error));
        }
        Err(ComponentError::Integrity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    const ENGINE: &[u8] = b"engine bytes";

    fn hex(bytes: &[u8]) -> &'static str {
        Box::leak(lowercase_hex(&Sha256::digest(bytes)).into_boxed_str())
    }

    fn package(member: &str) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        for (name, content) in [("package/README", &b"notes"[..]), (member, ENGINE)] {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, name, content).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    fn component(archive: &[u8]) -> Component {
        Component {
            name: "Sample",
            version: "1.2.3",
            url: "https://registry.npmjs.org/sample.tgz",
            archive_bytes: archive.len() as u64,
            archive_sha256: hex(archive),
            archive_member: "package/engine.so",
            file_name: "engine.so",
            file_bytes: ENGINE.len() as u64,
            file_sha256: hex(ENGINE),
        }
    }

    async fn serve(body: Vec<u8>, held: bool) -> url::Url {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/engine.tgz", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 4096];
            assert!(stream.read(&mut request).await.unwrap() > 0);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).await.unwrap();
            stream.write_all(&body[..body.len() / 2]).await.unwrap();
            if held {
                std::future::pending::<()>().await;
            }
            stream.write_all(&body[body.len() / 2..]).await.unwrap();
        });
        url::Url::parse(&url).unwrap()
    }

    async fn settled(installer: &ComponentInstaller) -> ComponentStatus {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let status = installer.status(installer.destination.is_file());
                if !matches!(
                    status.phase,
                    ComponentPhase::Downloading | ComponentPhase::Installing
                ) {
                    return status;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    }

    fn files(folder: &Path) -> usize {
        std::fs::read_dir(folder.join("sample-1.2.3"))
            .unwrap()
            .count()
    }

    #[tokio::test]
    async fn a_verified_component_is_installed_once() {
        let archive = package("package/engine.so");
        let folder = tempfile::tempdir().unwrap();
        let url = serve(archive.clone(), false).await;
        let installer =
            ComponentInstaller::with_source(component(&archive), folder.path(), url, |_| true);
        assert_eq!(installer.status(false).phase, ComponentPhase::Missing);
        assert!(installer.start(&tokio::runtime::Handle::current()));
        assert!(!installer.start(&tokio::runtime::Handle::current()));
        assert_eq!(settled(&installer).await.phase, ComponentPhase::Ready);
        assert_eq!(std::fs::read(&installer.destination).unwrap(), ENGINE);
        assert_eq!(files(folder.path()), 1);
    }

    #[tokio::test]
    async fn a_changed_archive_or_member_is_refused_without_leftovers() {
        let good = package("package/engine.so");
        let other = package("package/other.so");
        let mut changed = good.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        for (expected, sent) in [(&good, changed), (&other, other.clone())] {
            let folder = tempfile::tempdir().unwrap();
            let url = serve(sent, false).await;
            let installer =
                ComponentInstaller::with_source(component(expected), folder.path(), url, |_| true);
            assert!(installer.start(&tokio::runtime::Handle::current()));
            let status = settled(&installer).await;
            assert_eq!(status.phase, ComponentPhase::Failed);
            assert!(status.text.contains("not the expected file"));
            assert_eq!(files(folder.path()), 0);
        }
    }

    #[tokio::test]
    async fn a_cancelled_download_can_start_again() {
        let archive = package("package/engine.so");
        let folder = tempfile::tempdir().unwrap();
        let url = serve(archive.clone(), true).await;
        let installer =
            ComponentInstaller::with_source(component(&archive), folder.path(), url, |_| true);
        assert!(installer.start(&tokio::runtime::Handle::current()));
        installer.cancel();
        assert_eq!(settled(&installer).await.phase, ComponentPhase::Missing);
        assert_eq!(files(folder.path()), 0);
        assert!(installer.start(&tokio::runtime::Handle::current()));
        installer.cancel();
        settled(&installer).await;
    }

    #[tokio::test]
    async fn a_fault_in_the_download_ends_as_a_failure_that_can_start_again() {
        let archive = package("package/engine.so");
        let folder = tempfile::tempdir().unwrap();
        let url = serve(archive.clone(), false).await;
        let installer =
            ComponentInstaller::with_source(component(&archive), folder.path(), url, |_| true);
        assert!(installer.state().fire(InstallEvent::Start));
        installer.supervise(&tokio::runtime::Handle::current(), async {
            std::panic::resume_unwind(Box::new("fixture"))
        });
        let status = settled(&installer).await;
        assert_eq!(status.phase, ComponentPhase::Failed);
        assert!(status.text.contains("an internal fault"), "{}", status.text);
        assert!(installer.start(&tokio::runtime::Handle::current()));
        assert_eq!(settled(&installer).await.phase, ComponentPhase::Ready);
    }

    #[tokio::test]
    async fn an_unreachable_server_is_a_clear_failure() {
        let folder = tempfile::tempdir().unwrap();
        let url = url::Url::parse("http://127.0.0.1:1/engine.tgz").unwrap();
        let installer =
            ComponentInstaller::with_source(component(b"archive"), folder.path(), url, |_| true);
        assert!(installer.start(&tokio::runtime::Handle::current()));
        let status = settled(&installer).await;
        assert_eq!(status.phase, ComponentPhase::Failed);
        assert!(status.text.contains("Check the internet connection"));
    }

    #[test]
    fn only_the_package_registry_is_allowed() {
        for (url, allowed) in [
            ("https://registry.npmjs.org/a.tgz", true),
            ("http://registry.npmjs.org/a.tgz", false),
            ("https://registry.npmjs.org.invalid/a.tgz", false),
            ("https://user@registry.npmjs.org/a.tgz", false),
        ] {
            assert_eq!(
                allowed_component_url(&url::Url::parse(url).unwrap()),
                allowed
            );
        }
    }
}
