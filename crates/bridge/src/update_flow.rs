use crate::ffi;
use crate::screen_state::updater_state_dto;
use choscordb_core::updater_flow::{DownloadEnd, UpdateConsent, UpdaterFlow};

#[derive(Default)]
pub struct RustUpdateFlow(UpdaterFlow);
#[derive(Default)]
pub struct RustUpdateConsent(UpdateConsent);

impl RustUpdateFlow {
    fn step(&self, result: Result<(), String>) -> ffi::UpdateFlowStepDto {
        let error = result.err().unwrap_or_default();
        ffi::UpdateFlowStepDto {
            allowed: error.is_empty(),
            state: updater_state_dto(self.0.state()),
            staged: self.0.staged(),
            error,
        }
    }
}

pub fn update_flow_new() -> Box<RustUpdateFlow> {
    Box::default()
}
pub fn update_flow_baseline(flow: &RustUpdateFlow, installed: &str) -> String {
    flow.0.installed_or_staged_version(installed).into()
}
pub fn update_flow_offered_version(flow: &RustUpdateFlow) -> String {
    flow.0.offered_version().unwrap_or_default().into()
}
pub fn update_flow_step(
    flow: &mut RustUpdateFlow,
    event: ffi::UpdateFlowEventDto,
) -> ffi::UpdateFlowStepDto {
    use ffi::UpdateFlowEventDto as E;
    let result = match event {
        E::Check => flow.0.check(),
        E::NothingFound => flow.0.nothing_found(),
        E::Found => flow.0.found(),
        E::CheckFailed => flow.0.check_failed(),
        E::Declined => flow.0.declined(),
        E::Cancel => flow.0.cancel(),
        E::Discarded => flow.0.discarded(),
        E::AskToInstall => flow.0.installable(),
        E::Install => flow.0.install(),
        E::InstallFailed => flow.0.install_failed(false),
        E::PackageRejected => flow.0.install_failed(true),
        _ => Err(format!("Unknown update event {}", event.repr)),
    };
    flow.step(result)
}
pub fn update_flow_state(flow: &RustUpdateFlow) -> ffi::UpdateFlowStepDto {
    flow.step(Ok(()))
}
pub fn update_flow_download(flow: &mut RustUpdateFlow, version: &str) -> ffi::UpdateFlowStepDto {
    let result = flow.0.download(version);
    flow.step(result)
}
pub fn update_flow_downloaded(
    flow: &mut RustUpdateFlow,
    success: bool,
    cancelled: bool,
) -> ffi::UpdateDownloadEndDto {
    use ffi::UpdateDownloadEndDto as D;
    match flow.0.downloaded(success, cancelled) {
        Ok(DownloadEnd::Ready) => D::Ready,
        Ok(DownloadEnd::Cancelled) => D::Cancelled,
        Ok(DownloadEnd::DiscardStaged) => D::DiscardStaged,
        Ok(DownloadEnd::Failed) | Err(_) => D::Failed,
    }
}

pub fn update_consent_state_new() -> Box<RustUpdateConsent> {
    Box::default()
}
pub fn update_consent_loaded(consent: &mut RustUpdateConsent, value: bool) {
    consent.0.loaded(value);
}
pub fn update_consent_begin(consent: &mut RustUpdateConsent) -> u64 {
    consent.0.begin()
}
pub fn update_consent_saved(consent: &mut RustUpdateConsent, generation: u64, value: bool) {
    consent.0.saved(generation, value);
}
pub fn update_consent_failed(
    consent: &RustUpdateConsent,
    generation: u64,
) -> ffi::UpdateConsentRestoreDto {
    let restore = consent.0.failed(generation);
    ffi::UpdateConsentRestoreDto {
        restore: restore.is_some(),
        value: restore.unwrap_or_default(),
    }
}
