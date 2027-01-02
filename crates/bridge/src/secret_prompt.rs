use crate::{ffi, ssh_tunnel};
use choscordb_core::secret_prompt::PromptedSecret;
use choscordb_driver_api::ErrorKind;

pub fn secret_prompt(
    profile: &ffi::ProfileDto,
    error_kind: &str,
    server_message: &str,
) -> ffi::SecretPromptDto {
    let ssh = ssh_tunnel(profile, None)
        .ok()
        .flatten()
        .filter(|tunnel| tunnel.options.jump_hosts.is_empty())
        .map(|tunnel| tunnel.authentication);
    ErrorKind::from_name(error_kind)
        .and_then(|kind| {
            choscordb_core::secret_prompt::secret_prompt(kind, &profile.name, ssh, server_message)
        })
        .map(|prompt| ffi::SecretPromptDto {
            asked: true,
            ssh: prompt.secret == PromptedSecret::Ssh,
            title: prompt.title,
            reason: prompt.reason,
            label: prompt.label.into(),
            can_save: prompt.can_save,
        })
        .unwrap_or_default()
}
