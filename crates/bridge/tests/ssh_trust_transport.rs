use choscordb_bridge::{
    ssh_default_known_hosts_path, ssh_known_hosts_path_error, ssh_known_hosts_path_note,
};

#[test]
fn known_hosts_path_error_comes_from_the_engine() {
    let valid = if cfg!(windows) {
        "C:/Users/user/.ssh/known_hosts"
    } else {
        "/home/user/.ssh/known_hosts"
    };
    assert_eq!(ssh_known_hosts_path_error(valid), "");
    assert_eq!(ssh_known_hosts_path_error("~/.ssh/known_hosts"), "");
    assert!(ssh_known_hosts_path_error("relative/known_hosts").starts_with("Use a full file path"));
}

#[test]
fn the_dialog_starts_with_the_known_hosts_file_that_ssh_reads() {
    let path = ssh_default_known_hosts_path();
    assert!(path.ends_with("/.ssh/known_hosts"), "{path}");
    assert_eq!(ssh_known_hosts_path_error(&path), "");
    assert!(ssh_known_hosts_path_note().contains("~/.ssh/known_hosts"));
}
