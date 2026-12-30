use crate::{ffi, profile_draft};
use choscordb_core::connection_url;

pub fn profile_url_detected(text: &str) -> bool {
    connection_url::looks_like_connection_url(text)
}

pub fn profile_draft_from_url(current: ffi::ProfileDto, url: &str) -> ffi::ProfileUrlDto {
    let details = match connection_url::parse_connection_url(url) {
        Ok(details) => details,
        Err(error) => {
            return ffi::ProfileUrlDto {
                error,
                ..Default::default()
            };
        }
    };
    let draft = connection_url::fill_draft(&profile_draft::draft(&current), details.draft);
    ffi::ProfileUrlDto {
        profile: profile_draft::apply(current, draft),
        password: details.password,
        ssh_secret: details.ssh_secret,
        notes: details.notes.join(" "),
        error: String::new(),
    }
}
