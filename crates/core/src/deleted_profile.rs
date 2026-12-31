use crate::ConnectionProfile;
use crate::profiles::{credential_error, storage_error};
use choscordb_credentials::CredentialStore;
use choscordb_driver_api::{DriverError, Secret};
use choscordb_storage::Storage;

pub(crate) struct DeletedProfile {
    profile: ConnectionProfile,
    secrets: Vec<(String, Secret)>,
}

impl DeletedProfile {
    pub(crate) fn read(
        storage: &Storage,
        credentials: &dyn CredentialStore,
        id: &str,
    ) -> Result<Option<Self>, DriverError> {
        let Some(mut profile) = storage.profile(id).map_err(storage_error)? else {
            return Ok(None);
        };
        let mut secrets = Vec::new();
        for reference in profile.credential_references() {
            match credentials.get(&reference) {
                Ok(secret) => secrets.push((reference, secret)),
                Err(_) => profile.forget_credential(&reference),
            }
        }
        Ok(Some(Self { profile, secrets }))
    }

    pub(crate) fn is(&self, id: &str) -> bool {
        self.profile.id == id
    }

    pub(crate) fn restore(
        &self,
        storage: &mut Storage,
        credentials: &dyn CredentialStore,
    ) -> Result<ConnectionProfile, DriverError> {
        for (reference, secret) in &self.secrets {
            storage
                .queue_credential_cleanup(reference)
                .map_err(storage_error)?;
            credentials
                .put(reference, secret)
                .map_err(credential_error)?;
        }
        storage.save_profile(&self.profile).map_err(storage_error)?;
        for (reference, _) in &self.secrets {
            storage
                .acknowledge_credential_cleanup(reference)
                .map_err(storage_error)?;
        }
        Ok(self.profile.clone())
    }
}
