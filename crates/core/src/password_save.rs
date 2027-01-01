use crate::password_save_machine::{PasswordSaveEvent, PasswordSaveState, step};
use crate::profiles::{
    Command, CredentialUpdate, acknowledge_created_credentials, cleanup,
    discard_created_credentials, prepare_credential_update, storage_error,
};
use crate::{ConnectionProfile, Engine, Event, SubmitError};
use choscordb_credentials::CredentialStore;
use choscordb_driver_api::{ConnectionId, DriverError, ErrorKind, Secret, TransitionError};
use choscordb_storage::{ProfileLogin, Storage};

const LOGIN_CHANGED: &str = "The connection changed while it opened.";

pub(crate) struct PasswordSave {
    state: PasswordSaveState,
    profile: String,
    login: ProfileLogin,
    replaces: Option<String>,
    password: Secret,
    request_token: u64,
}

impl PasswordSave {
    pub(crate) fn of(
        profile: &ConnectionProfile,
        password: Option<&Secret>,
        request_token: u64,
    ) -> Option<Self> {
        let password = password.filter(|password| !password.expose().is_empty())?;
        Some(Self {
            state: PasswordSaveState::default(),
            profile: profile.id.clone(),
            login: profile.configuration.login()?,
            replaces: profile.credential_ref.clone(),
            password: Secret::new(password.expose()),
            request_token,
        })
    }

    pub(crate) fn token(&self) -> u64 {
        self.request_token
    }

    fn advance(
        &mut self,
        event: PasswordSaveEvent,
    ) -> Result<PasswordSaveState, TransitionError<PasswordSaveState, PasswordSaveEvent>> {
        self.state = step(&self.state, &event)?;
        Ok(self.state)
    }

    fn profile_to_change(&self, storage: &Storage) -> Result<ConnectionProfile, DriverError> {
        let stored = storage
            .profile(&self.profile)
            .and_then(|found| found.ok_or(choscordb_storage::StorageError::ProfileMissing))
            .map_err(storage_error)?;
        if stored.configuration.login().as_ref() == Some(&self.login)
            && stored.credential_ref == self.replaces
        {
            Ok(stored)
        } else {
            Err(DriverError::new(ErrorKind::InvalidInput, LOGIN_CHANGED))
        }
    }

    fn write(
        &self,
        storage: &mut Storage,
        credentials: &dyn CredentialStore,
    ) -> Result<ConnectionProfile, DriverError> {
        let mut profile = self.profile_to_change(storage)?;
        let password = CredentialUpdate::Replace(Secret::new(self.password.expose()));
        let (reference, _) = prepare_credential_update(storage, credentials, None, password)?;
        let created: Vec<String> = reference.iter().cloned().collect();
        profile.credential_ref = reference;
        if let Err(error) = storage.save_profile(&profile) {
            discard_created_credentials(storage, credentials, &created);
            return Err(storage_error(error));
        }
        acknowledge_created_credentials(storage, &created);
        Ok(profile)
    }

    pub(crate) fn store(
        mut self,
        storage: &mut Storage,
        credentials: &dyn CredentialStore,
    ) -> Result<Event, DriverError> {
        let written = self.write(storage, credentials);
        let outcome = match written {
            Ok(_) => PasswordSaveEvent::Store,
            Err(_) => PasswordSaveEvent::Refuse,
        };
        self.advance(outcome)
            .map_err(|error| DriverError::new(ErrorKind::Internal, error.to_string()))?;
        Ok(Event::ProfileSaved {
            request_token: self.request_token,
            profile: Box::new(written?),
            warning: cleanup(storage, credentials)
                .err()
                .map(|_| "Connection saved; credential cleanup will be retried".into()),
        })
    }
}

impl Engine {
    pub fn connect_profile_saving_password(
        &mut self,
        profile: ConnectionProfile,
        secrets: crate::ProfileSecrets,
        request_token: u64,
    ) -> Result<ConnectionId, SubmitError> {
        let save = PasswordSave::of(&profile, secrets.database.as_ref(), request_token);
        let connection = self.connect_profile_with_secrets(profile, secrets)?;
        if let Some(save) = save {
            self.password_saves.insert(connection, save);
        }
        Ok(connection)
    }

    pub(crate) fn follow_password_save(&mut self, event: &Event) {
        let (connection, event) = match event {
            Event::Connected { connection, .. } => (connection, PasswordSaveEvent::Connected),
            Event::ConnectionFailed { connection, .. } | Event::Disconnected { connection } => {
                (connection, PasswordSaveEvent::ConnectionEnded)
            }
            _ => return,
        };
        let Some(mut save) = self.password_saves.remove(connection) else {
            return;
        };
        if save.advance(event) != Ok(PasswordSaveState::Storing) {
            return;
        }
        let request_token = save.token();
        if let Err(error) = self.submit_profile(Command::SavePassword(Box::new(save))) {
            self.jobs.delay(Event::ProfileFailed {
                request_token,
                error: DriverError::new(ErrorKind::ResourceLimit, error.to_string()),
            });
        }
    }
}
