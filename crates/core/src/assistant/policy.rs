use crate::ConnectionProfile;
use crate::assistant_machine::AssistantGrant;
use choscordb_driver_api::DriverError;
use choscordb_storage::{AssistantAccess, Storage, StorageError};
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Policy {
    enabled: bool,
    connections: Vec<Arc<ConnectionProfile>>,
    failure: Option<DriverError>,
}

impl Policy {
    pub(crate) fn read(storage: &Storage) -> Result<Self, StorageError> {
        if !storage.assistant_preferences()?.enabled {
            return Ok(Self::default());
        }
        Ok(Self {
            enabled: true,
            connections: storage
                .profiles()?
                .into_iter()
                .filter(|profile| profile.assistant != AssistantAccess::Off)
                .map(Arc::new)
                .collect(),
            failure: None,
        })
    }

    pub(crate) fn unreadable(error: DriverError) -> Self {
        Self {
            failure: Some(error),
            ..Self::default()
        }
    }

    pub(crate) fn readable(&self) -> Result<(), DriverError> {
        self.failure.clone().map_or(Ok(()), Err)
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn profile(&self, id: &str) -> Option<Arc<ConnectionProfile>> {
        self.connections
            .iter()
            .find(|profile| profile.id == id)
            .cloned()
    }

    fn grant_of(&self, profile: &ConnectionProfile) -> AssistantGrant {
        AssistantGrant {
            enabled: self.enabled,
            access: profile.assistant,
            safety: profile.safety,
        }
    }

    pub(crate) fn grant(&self, asked: &ConnectionProfile) -> Option<AssistantGrant> {
        self.connections
            .iter()
            .find(|profile| profile.id == asked.id && profile.configuration == asked.configuration)
            .map(|profile| self.grant_of(profile))
    }

    pub(crate) fn shared(&self) -> impl Iterator<Item = (&Arc<ConnectionProfile>, AssistantGrant)> {
        self.connections
            .iter()
            .map(|profile| (profile, self.grant_of(profile)))
    }
}
