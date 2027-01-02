use choscordb_driver_api::{ErrorKind, SshAuthentication};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptedSecret {
    Database,
    Ssh,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretPrompt {
    pub secret: PromptedSecret,
    pub title: String,
    pub reason: String,
    pub label: &'static str,
    pub can_save: bool,
}

pub fn secret_prompt(
    kind: ErrorKind,
    connection: &str,
    ssh: Option<SshAuthentication>,
    server_message: &str,
) -> Option<SecretPrompt> {
    let (secret, name, label, refused) = match (kind, ssh) {
        (ErrorKind::Authentication, _) => (
            PromptedSecret::Database,
            "password",
            "Password",
            "The server did not accept the sign-in. Enter the password to connect.",
        ),
        (ErrorKind::SshAuthentication, Some(SshAuthentication::Password)) => (
            PromptedSecret::Ssh,
            "SSH password",
            "SSH password",
            "The SSH server needs a password. Enter the SSH password to connect.\nTo save it, edit the connection.",
        ),
        (ErrorKind::SshAuthentication, Some(SshAuthentication::PublicKey)) => (
            PromptedSecret::Ssh,
            "SSH key passphrase",
            "Passphrase",
            "The SSH server did not accept the key. If the key has a passphrase, enter it to connect.\nTo save it, edit the connection.",
        ),
        _ => return None,
    };
    Some(SecretPrompt {
        secret,
        title: format!("Enter the {name} for {connection}"),
        reason: match server_message.trim() {
            "" => refused.into(),
            message => format!("{refused}\nServer message: {message}"),
        },
        label,
        can_save: secret == PromptedSecret::Database,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_asks_for_the_secret_that_was_refused() {
        let password = || Some(SshAuthentication::Password);
        let asked = |kind, ssh| {
            secret_prompt(kind, "Shop", ssh, "").map(|prompt| (prompt.secret, prompt.title))
        };
        assert_eq!(
            asked(ErrorKind::Authentication, password()),
            Some((
                PromptedSecret::Database,
                "Enter the password for Shop".into()
            ))
        );
        assert_eq!(
            asked(ErrorKind::SshAuthentication, password()),
            Some((
                PromptedSecret::Ssh,
                "Enter the SSH password for Shop".into()
            ))
        );
        assert_eq!(
            asked(
                ErrorKind::SshAuthentication,
                Some(SshAuthentication::PublicKey)
            ),
            Some((
                PromptedSecret::Ssh,
                "Enter the SSH key passphrase for Shop".into()
            ))
        );
    }

    #[test]
    fn nothing_is_asked_that_the_prompt_cannot_answer() {
        for (kind, ssh) in [
            (ErrorKind::SshAuthentication, Some(SshAuthentication::Agent)),
            (ErrorKind::SshAuthentication, None),
            (ErrorKind::ProxyAuthentication, None),
            (ErrorKind::Connection, None),
        ] {
            assert_eq!(secret_prompt(kind, "Shop", ssh, "refused"), None);
        }
    }

    #[test]
    fn the_prompt_shows_the_server_message_and_offers_only_a_save_that_works() {
        let prompt = secret_prompt(ErrorKind::Authentication, "Shop", None, " no entry ").unwrap();
        assert!(prompt.reason.ends_with("\nServer message: no entry"));
        assert!(prompt.can_save);
        let ssh = Some(SshAuthentication::Password);
        let prompt = secret_prompt(ErrorKind::SshAuthentication, "Shop", ssh, "").unwrap();
        assert!(prompt.reason.contains("To save it, edit the connection."));
        assert!(!prompt.can_save);
    }
}
