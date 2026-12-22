use crate::BridgeEngine;
use crate::ffi::DriverEngineDto;
use choscordb_driver_duckdb::{
    DuckDbDriver, EngineRelease, engine_installed, unsupported_platform,
};
use choscordb_update::{Component, ComponentInstaller, ComponentPhase, ComponentStatus};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ENGINES_FOLDER: &str = "engines";

fn component(release: &EngineRelease) -> Component {
    Component {
        name: "DuckDB",
        version: release.version,
        url: release.url,
        archive_bytes: release.archive_bytes,
        archive_sha256: release.archive_sha256,
        archive_member: release.archive_member,
        file_name: release.library_name,
        file_bytes: release.library_bytes,
        file_sha256: release.library_sha256,
    }
}

struct Managed {
    library: PathBuf,
    installer: Arc<ComponentInstaller>,
}

#[derive(Default)]
pub(crate) struct DriverEngines {
    duckdb: Option<Managed>,
}

impl DriverEngines {
    pub(crate) fn new(storage: Option<&Path>) -> Self {
        let duckdb = storage
            .and_then(Path::parent)
            .zip(EngineRelease::current())
            .and_then(|(data, release)| {
                let component = component(&release);
                let folder = data.join(ENGINES_FOLDER);
                Some(Managed {
                    library: ComponentInstaller::destination(&component, &folder),
                    installer: ComponentInstaller::new(component, &folder).ok()?,
                })
            });
        Self { duckdb }
    }

    pub(crate) fn duckdb_driver(&self) -> DuckDbDriver {
        DuckDbDriver::new(self.duckdb.as_ref().map(|engine| engine.library.clone()))
    }

    fn managed(&self, driver: &str) -> Option<&Managed> {
        self.duckdb.as_ref().filter(|_| driver == "duckdb")
    }
}

fn dto(status: ComponentStatus) -> DriverEngineDto {
    let busy = matches!(
        status.phase,
        ComponentPhase::Downloading | ComponentPhase::Installing
    );
    DriverEngineDto {
        required: true,
        busy,
        failed: status.phase == ComponentPhase::Failed,
        percent: status.percent,
        text: status.text,
        action: match status.phase {
            ComponentPhase::Missing => "Download engine",
            ComponentPhase::Failed => "Try again",
            ComponentPhase::Downloading | ComponentPhase::Installing => "Cancel",
            ComponentPhase::Ready => "",
        }
        .into(),
    }
}

pub fn driver_engine_status(engine: &BridgeEngine, driver: &str) -> DriverEngineDto {
    match engine.driver_engines.managed(driver) {
        Some(managed) => dto(managed.installer.status(engine_installed(&managed.library))),
        None if driver == "duckdb" => DriverEngineDto {
            required: true,
            failed: true,
            text: unsupported_platform().message,
            ..Default::default()
        },
        None => DriverEngineDto::default(),
    }
}

pub fn driver_engine_download(engine: &BridgeEngine, driver: &str) -> DriverEngineDto {
    let runtime = engine
        .engine
        .as_ref()
        .and_then(choscordb_core::Engine::runtime_handle);
    if let Some((managed, runtime)) = engine.driver_engines.managed(driver).zip(runtime) {
        managed.installer.start(&runtime);
    }
    driver_engine_status(engine, driver)
}

pub fn driver_engine_cancel(engine: &BridgeEngine, driver: &str) -> DriverEngineDto {
    if let Some(managed) = engine.driver_engines.managed(driver) {
        managed.installer.cancel();
    }
    driver_engine_status(engine, driver)
}
