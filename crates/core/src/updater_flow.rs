use crate::updater_machine::{UpdaterEvent, UpdaterState, step};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdaterFlow {
    state: UpdaterState,
    staged: bool,
    version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadEnd {
    Ready,
    Cancelled,
    DiscardStaged,
    Failed,
}

impl UpdaterFlow {
    pub fn state(&self) -> UpdaterState {
        self.state
    }
    pub fn staged(&self) -> bool {
        self.staged
    }
    pub fn installed_or_staged_version<'a>(&'a self, installed: &'a str) -> &'a str {
        match &self.version {
            Some(version) if self.staged => version,
            _ => installed,
        }
    }
    pub fn offered_version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    fn apply(&mut self, event: UpdaterEvent) -> Result<(), String> {
        self.state = step(&self.state, &event).map_err(|error| error.to_string())?;
        Ok(())
    }
    fn settle(&mut self) -> Result<(), String> {
        if self.staged {
            self.apply(UpdaterEvent::Staged)
        } else {
            Ok(())
        }
    }

    pub fn check(&mut self) -> Result<(), String> {
        self.apply(UpdaterEvent::Check)
    }
    pub fn nothing_found(&mut self) -> Result<(), String> {
        self.apply(UpdaterEvent::NoUpdate)?;
        self.settle()
    }
    pub fn found(&mut self) -> Result<(), String> {
        self.apply(UpdaterEvent::Found)
    }
    pub fn check_failed(&mut self) -> Result<(), String> {
        self.apply(UpdaterEvent::Fail)?;
        self.settle()
    }
    pub fn declined(&mut self) -> Result<(), String> {
        self.settle()
    }
    pub fn download(&mut self, version: &str) -> Result<(), String> {
        self.apply(UpdaterEvent::Download)?;
        self.staged = false;
        self.version = Some(version.into());
        Ok(())
    }
    pub fn cancel(&mut self) -> Result<(), String> {
        self.apply(UpdaterEvent::Cancel)
    }
    pub fn downloaded(&mut self, success: bool, cancelled: bool) -> Result<DownloadEnd, String> {
        let cancelling = self.state == UpdaterState::Cancelling;
        match (success, cancelling || cancelled) {
            (true, _) if cancelling => Ok(DownloadEnd::DiscardStaged),
            (true, _) => {
                self.apply(UpdaterEvent::Downloaded)?;
                self.staged = true;
                Ok(DownloadEnd::Ready)
            }
            (false, true) => {
                self.apply(UpdaterEvent::Cancel)?;
                self.discarded()?;
                Ok(DownloadEnd::Cancelled)
            }
            (false, false) => {
                self.apply(UpdaterEvent::Fail)?;
                Ok(DownloadEnd::Failed)
            }
        }
    }
    pub fn discarded(&mut self) -> Result<(), String> {
        self.apply(UpdaterEvent::CancelSettled)
    }
    pub fn installable(&self) -> Result<(), String> {
        if !self.staged {
            return Err("No staged update is available".into());
        }
        step(&self.state, &UpdaterEvent::Install)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    pub fn install(&mut self) -> Result<(), String> {
        self.installable()?;
        self.apply(UpdaterEvent::Install)
    }
    pub fn install_failed(&mut self, invalid_package: bool) -> Result<(), String> {
        self.apply(UpdaterEvent::Fail)?;
        if invalid_package {
            self.staged = false;
        }
        self.settle()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdateConsent {
    saved: bool,
    saved_generation: u64,
    generation: u64,
}

impl UpdateConsent {
    pub fn loaded(&mut self, value: bool) {
        self.saved = value;
    }
    pub fn begin(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }
    pub fn saved(&mut self, generation: u64, value: bool) {
        if generation > self.saved_generation {
            self.saved_generation = generation;
            self.saved = value;
        }
    }
    pub fn failed(&self, generation: u64) -> Option<bool> {
        (generation == self.generation).then_some(self.saved)
    }
}

pub fn download_permille(received: u64, total: u64) -> Option<u32> {
    if total == 0 {
        return None;
    }
    let permille = u128::from(received) * 1000 / u128::from(total);
    Some(u32::try_from(permille).map_or(999, |value| value.min(999)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    type Action = fn(&mut UpdaterFlow) -> Result<(), String>;
    const ACTIONS: [Action; 14] = [
        |flow| flow.check(),
        |flow| flow.nothing_found(),
        |flow| flow.found(),
        |flow| flow.check_failed(),
        |flow| flow.declined(),
        |flow| flow.download("2.0.0"),
        |flow| flow.cancel(),
        |flow| flow.downloaded(true, false).map(|_| ()),
        |flow| flow.downloaded(false, true).map(|_| ()),
        |flow| flow.downloaded(false, false).map(|_| ()),
        |flow| flow.discarded(),
        |flow| flow.install(),
        |flow| flow.install_failed(false),
        |flow| flow.install_failed(true),
    ];

    fn reachable() -> Vec<UpdaterFlow> {
        let mut found = vec![UpdaterFlow::default()];
        let mut queue = VecDeque::from(found.clone());
        while let Some(flow) = queue.pop_front() {
            for action in ACTIONS {
                let mut next = flow.clone();
                if action(&mut next).is_ok() && !found.contains(&next) {
                    found.push(next.clone());
                    queue.push_back(next);
                }
            }
        }
        found
    }

    #[test]
    fn every_reachable_state_installs_only_a_staged_update() {
        for mut flow in reachable() {
            let installed = flow.clone().install().is_ok();
            assert_eq!(
                installed,
                flow.staged && flow.state == UpdaterState::ReadyToInstall,
                "{flow:?}"
            );
            assert_eq!(flow.installable().is_ok(), installed);
            assert!(!flow.staged || flow.offered_version().is_some());
            assert!(flow.state != UpdaterState::ReadyToInstall || flow.staged);
            assert!(flow.state != UpdaterState::Installing || flow.staged);
            assert!(flow.state != UpdaterState::Downloading || !flow.staged);
            if flow.state == UpdaterState::Installing {
                flow.install_failed(true).unwrap();
                assert_eq!((flow.staged, flow.state), (false, UpdaterState::Failed));
            }
        }
    }

    #[test]
    fn a_check_with_no_newer_update_keeps_the_staged_update_installable() {
        for end in [
            UpdaterFlow::nothing_found as Action,
            UpdaterFlow::check_failed,
            |flow| flow.found().and_then(|()| flow.declined()),
        ] {
            let mut flow = UpdaterFlow::default();
            flow.check().unwrap();
            flow.found().unwrap();
            flow.download("2.0.0").unwrap();
            assert_eq!(flow.downloaded(true, false), Ok(DownloadEnd::Ready));
            flow.check().unwrap();
            assert_eq!(flow.installed_or_staged_version("1.0.0"), "2.0.0");
            end(&mut flow).unwrap();
            assert_eq!(flow.installable(), Ok(()));
        }
    }

    #[test]
    fn a_download_that_finishes_after_a_cancel_is_discarded() {
        let mut flow = UpdaterFlow::default();
        flow.check().unwrap();
        flow.found().unwrap();
        flow.download("2.0.0").unwrap();
        flow.cancel().unwrap();
        assert_eq!(flow.downloaded(true, false), Ok(DownloadEnd::DiscardStaged));
        assert!(flow.installable().is_err());
        flow.discarded().unwrap();
        assert_eq!(flow.state(), UpdaterState::Cancelled);
        assert_eq!(flow.installed_or_staged_version("1.0.0"), "1.0.0");
    }

    #[test]
    fn a_failed_save_restores_the_last_saved_choice_only_for_the_newest_request() {
        let mut consent = UpdateConsent::default();
        consent.loaded(true);
        let older = consent.begin();
        let newer = consent.begin();
        assert_eq!(consent.failed(older), None);
        assert_eq!(consent.failed(newer), Some(true));
        consent.saved(newer, false);
        consent.saved(older, true);
        assert_eq!(consent.failed(newer), Some(false));
    }

    #[test]
    fn progress_reaches_the_end_only_after_verification() {
        assert_eq!(download_permille(1, 0), None);
        assert_eq!(download_permille(1, 2), Some(500));
        assert_eq!(download_permille(2, 2), Some(999));
        assert_eq!(download_permille(u64::MAX, 1), Some(999));
    }
}
