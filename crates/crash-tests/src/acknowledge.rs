use std::{io, os::unix::fs::symlink, path::Path};

const SAVED: &str = "saved";

pub fn write(folder: &Path, index: usize, outcome: &Result<(), String>) -> io::Result<()> {
    let text = match outcome {
        Ok(()) => SAVED.to_owned(),
        Err(message) => format!("failed: {message}"),
    };
    symlink(text, folder.join(index.to_string()))
}

pub fn read(folder: &Path) -> io::Result<Vec<Result<(), String>>> {
    let mut outcomes = Vec::new();
    loop {
        match std::fs::read_link(folder.join(outcomes.len().to_string())) {
            Ok(text) => {
                let text = text.to_string_lossy().into_owned();
                outcomes.push(match text.strip_prefix("failed: ") {
                    Some(message) => Err(message.to_owned()),
                    None => Ok(()),
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(outcomes),
            Err(error) => return Err(error),
        }
    }
}
