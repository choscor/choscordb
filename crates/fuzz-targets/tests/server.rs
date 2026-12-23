use choscordb_driver_api::ErrorKind;
use choscordb_fuzz_targets::server::{Conversation, Protocol, SERVERS, converse};
use std::{path::Path, time::Duration};

const SILENCE: Duration = Duration::from_secs(5);

fn recorded(target: &str, name: &str) -> Conversation {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus");
    serde_json::from_slice(&std::fs::read(corpus.join(target).join(name)).unwrap()).unwrap()
}

#[test]
fn a_replayed_server_gives_the_driver_a_usable_connection() {
    for server in SERVERS {
        for name in ["children_root", "ddl_table_item", "query_table_item"] {
            let outcome =
                converse(server.protocol, recorded(server.target, name), SILENCE).unwrap();
            assert!(outcome.is_ok(), "{} {name}: {outcome:?}", server.target);
        }
    }
}

#[test]
fn unreadable_catalog_data_is_a_typed_error() {
    for (server, name) in [
        (Protocol::Postgres, "postgres_server/unreadable_key_columns"),
        (Protocol::Mysql, "mysql_server/unreadable_table_type"),
    ] {
        let failure = converse(server, recorded("", name), SILENCE)
            .unwrap()
            .unwrap_err();
        assert_eq!(failure.kind, ErrorKind::Query, "{name}: {failure:?}");
        assert!(
            failure
                .message
                .contains("catalog data that ChoscorDB cannot read"),
            "{name}: {failure:?}"
        );
    }
}

#[test]
fn an_object_that_returns_other_columns_asks_to_reopen_it() {
    let conversation = recorded("mysql_server", "changed_columns");
    let failure = converse(Protocol::Mysql, conversation, SILENCE)
        .unwrap()
        .unwrap_err();
    assert_eq!(
        failure.message,
        "MySQL object schema changed; reopen the object"
    );
}
