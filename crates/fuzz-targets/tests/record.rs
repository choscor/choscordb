use choscordb_fuzz_targets::server::{Account, SERVERS, record};
use std::path::Path;

fn setting(name: &str) -> Option<String> {
    std::env::var(format!("CHOSCORDB_FUZZ_RECORD_{name}")).ok()
}

#[test]
#[ignore = "requires a disposable database server without encryption"]
fn record_the_replies_of_a_real_server() {
    let target = setting("TARGET").expect("CHOSCORDB_FUZZ_RECORD_TARGET names a server target");
    let server = SERVERS
        .iter()
        .find(|server| server.target == target)
        .expect("a server target");
    let account = Account {
        database: setting("DATABASE").unwrap_or_default(),
        user: setting("USER").unwrap_or_default(),
        password: setting("PASSWORD"),
    };
    let port = setting("PORT").unwrap_or_default().parse().unwrap();
    let schema = setting("SCHEMA").unwrap_or_default();
    let folder = setting("FOLDER").expect("CHOSCORDB_FUZZ_RECORD_FOLDER names an output folder");
    let recorded = record(server.protocol, port, &account, &schema).unwrap();
    assert!(!recorded.is_empty());
    for (name, conversation) in recorded {
        let text = serde_json::to_string(&conversation).unwrap();
        std::fs::write(Path::new(&folder).join(name), text).unwrap();
    }
}
