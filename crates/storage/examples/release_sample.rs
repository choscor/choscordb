use choscordb_storage::{ShortcutCommand, Storage, WorkspaceSnapshot};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const TIMESTAMP: i64 = 4_000_000_000;

fn server(driver: &str, extra: Value) -> Value {
    let mut configuration = json!({
        "driver": driver, "host": "db.example", "port": 5432, "database": "app", "user": "ada",
        "tls": {"mode": "VerifyFull", "root_certificate_path": "/certificates/ca.pem"},
    });
    merge(&mut configuration, extra);
    configuration
}

fn merge(target: &mut Value, extra: Value) {
    if let (Value::Object(target), Value::Object(extra)) = (target, extra) {
        target.extend(extra);
    }
}

fn profiles() -> Vec<Value> {
    let old_ssh = json!({"host": "jump.example", "port": 22, "user": "ops",
        "identity_file": "/keys/id_ed25519"});
    let ssh = |extra: Value| {
        let mut value = old_ssh.clone();
        merge(&mut value, extra);
        json!({"ssh": value})
    };
    let options = json!({"connect_timeout_seconds": 9, "server_alive_interval_seconds": 11,
        "server_alive_count_max": 2, "agent_socket": null, "known_hosts_file": "/keys/known_hosts",
        "jump_hosts": [{"id": "hop", "authentication": "password", "host": "hop.example",
            "port": 2222, "user": "hopper"}]});
    let proxy = json!({"proxy": {"protocol": "socks5", "host": "proxy.example", "port": 1080,
        "username": "proxy-user"}});
    let certificate = json!({"tls": {"mode": "VerifyCa", "root_certificate_path": "/ca.pem",
        "client_identity_path": "/client.p12"}});
    let service = |kind: &str| {
        json!({"driver": "oracle", "host": "ora.example", "port": 1521, "user": "ada",
            "service": {kind: "FREEPDB1"}, "tls": "Require"})
    };
    let mut sql_server = server("sqlserver", json!({"tls": "Require"}));
    sql_server["port"] = 1433.into();
    let entries = [
        (
            "sqlite",
            json!({"driver": "sqlite", "path": "/data/é.db", "read_only": true}),
            json!({}),
        ),
        (
            "postgres",
            server("postgres", json!({})),
            json!({"credential_ref": "password"}),
        ),
        (
            "postgres-off",
            server(
                "postgres",
                json!({"tls": {"mode": "Disable", "root_certificate_path": null}}),
            ),
            json!({}),
        ),
        (
            "postgres-ssh",
            server("postgres", ssh(json!({}))),
            json!({}),
        ),
        (
            "postgres-ssh-password",
            server(
                "postgres",
                ssh(json!({"identity_file": null, "authentication": "password"})),
            ),
            json!({"ssh_credential_ref": "ssh-password"}),
        ),
        (
            "postgres-hops",
            server(
                "postgres",
                ssh(json!({"authentication": "public_key", "options": options})),
            ),
            json!({"ssh_jump_credential_refs": {"hop": "hop-password"}}),
        ),
        (
            "postgres-proxy",
            server("postgres", proxy.clone()),
            json!({"proxy_credential_ref": "proxy-password"}),
        ),
        (
            "postgres-certificate",
            server("postgres", certificate),
            json!({"tls_credential_ref": "certificate-password"}),
        ),
        (
            "postgres-pgpass",
            server("postgres", json!({})),
            json!({"authentication": {"method": "pg_pass", "path": "/home/ada/.pgpass"}}),
        ),
        (
            "postgres-pgpass-user",
            server("postgres", json!({"user": ""})),
            json!({"authentication": {"method": "pg_pass"}}),
        ),
        (
            "postgres-command",
            server("postgres", json!({})),
            json!({"authentication": {"method": "command", "command": "vault read db"}}),
        ),
        (
            "postgres-tags",
            server("postgres", json!({})),
            json!({"environment": "production",
            "color": "red", "safety": "confirm_writes", "row_limit": 500}),
        ),
        (
            "mysql",
            server("mysql", json!({})),
            json!({"credential_ref": "mysql-password"}),
        ),
        ("mysql-ssh", server("mysql", ssh(json!({}))), json!({})),
        ("mysql-proxy", server("mysql", proxy), json!({})),
        ("mariadb", server("mariadb", json!({})), json!({})),
        ("oracle-service", service("service_name"), json!({})),
        ("oracle-sid", service("sid"), json!({})),
        ("sqlserver", sql_server, json!({})),
        (
            "duckdb",
            json!({"driver": "duckdb", "path": "/data/a.duckdb", "read_only": false}),
            json!({}),
        ),
    ];
    entries
        .into_iter()
        .map(|(id, configuration, extra)| {
            let mut profile = json!({"id": id, "name": format!("Connection {id}"),
                "group_id": null, "credential_ref": null, "configuration": configuration});
            merge(&mut profile, extra);
            profile
        })
        .collect()
}

fn newest<T: DeserializeOwned>(candidates: Vec<Value>) -> T {
    candidates
        .into_iter()
        .find_map(|value| serde_json::from_value(value).ok())
        .expect("this version accepts one of the candidates")
}

fn tabs() -> Vec<Value> {
    let sql = |id: &str, sql: &str, file: Value| {
        json!({"kind": "sql", "data": {"id": id, "title": format!("Query {id}"), "sql": sql,
            "profile_id": "postgres", "file_path": file, "cursor_offset": 7, "selection_anchor": 0,
            "modified": true}})
    };
    let mut tabs = vec![
        sql("one", "SELECT 'é';\nSELECT 2;", Value::Null),
        sql("two", "SELECT 3;", "/sql/report.sql".into()),
    ];
    for (pane, kind) in ["table", "view", "index", "sequence", "function"]
        .iter()
        .enumerate()
    {
        tabs.push(
            json!({"kind": "object", "data": {"profile_id": "postgres", "object_type": kind,
            "object_id": format!("[\"public\",\"{kind}\"]"), "label": kind, "pane": pane}}),
        );
    }
    tabs
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("give the path of the new file");
    let mut storage = Storage::open(&path).unwrap();
    for profile in profiles() {
        if let Ok(profile) = serde_json::from_value(profile) {
            if let Err(error) = storage.save_profile(&profile) {
                eprintln!("{}: {error}", profile.id);
            }
        }
    }
    storage
        .save_workspace_tabs(&WorkspaceSnapshot {
            tabs: tabs()
                .into_iter()
                .map(|tab| serde_json::from_value(tab).unwrap())
                .collect(),
            active_index: 1,
        })
        .unwrap();
    for (index, status) in ["completed", "failed", "cancelled", "disconnected"]
        .iter()
        .enumerate()
    {
        let entry = serde_json::from_value(json!({"id": format!("query-{index}"),
            "profile_id": "postgres", "sql": format!("SELECT {index}"),
            "timestamp": TIMESTAMP + index as i64, "duration_ms": 12, "status": status,
            "row_count": index}))
        .unwrap();
        storage.record_history(&entry, TIMESTAMP).unwrap();
    }
    let policy = json!({"enabled": true, "max_age_days": 30, "max_records": 500});
    storage
        .set_history_policy(serde_json::from_value(policy).unwrap())
        .unwrap();
    let shortcuts: Vec<Value> = ShortcutCommand::ALL
        .iter()
        .enumerate()
        .map(|(index, command)| {
            json!({"command": command, "sequence": format!("Ctrl+Alt+Shift+F{}", index + 1)})
        })
        .collect();
    storage
        .set_editor_preferences(&newest(
            [2, 1]
                .into_iter()
                .filter(|version| *version == choscordb_storage::EDITOR_PREFERENCES_VERSION)
                .flat_map(|version| {
                    let old = json!({"version": version, "font_family": "Menlo", "font_size": 17,
                        "shortcuts": shortcuts});
                    let mut new = old.clone();
                    merge(&mut new, json!({"format_indent": 3}));
                    [new, old]
                })
                .collect(),
        ))
        .unwrap();
    let old = json!({"version": 1, "page_size": 250, "timeout_seconds": 45});
    let mut middle = old.clone();
    merge(
        &mut middle,
        json!({"connection_timeout_seconds": 33, "show_system_schemas": true}),
    );
    let mut new = middle.clone();
    merge(&mut new, json!({"stop_on_first_error": false}));
    storage
        .set_query_preferences(&newest(vec![new, middle, old]))
        .unwrap();
    let layout = json!({"navigator_width": 333, "editor_results_split": 400, "history_height": 222,
        "navigator_visible": true, "history_visible": true});
    let geometry = json!({"x": 10, "y": 20, "width": 1200, "height": 800, "maximized": false,
        "screen_name": "Main"});
    let mut wide = layout.clone();
    merge(
        &mut wide,
        json!({"sidebar_tab": "query_history",
        "result_column_widths": [{"name": "email", "width": 240}]}),
    );
    let version = choscordb_storage::APPEARANCE_LAYOUT_VERSION;
    let plain = |layout: &Value| json!({"version": version, "theme": "dark", "layout": layout, "geometry": geometry});
    let mut accented = plain(&layout);
    merge(
        &mut accented,
        json!({"density": "compact", "accent": {"kind": "preset", "value": "teal"}}),
    );
    storage
        .set_appearance_layout(&newest(vec![plain(&wide), plain(&layout), accented]))
        .unwrap();

    let workspace = storage.restore_workspace_tabs().unwrap();
    let saved = json!({
        "profiles": storage.profiles().unwrap(),
        "tabs": workspace.tabs,
        "active_tab": workspace.active_index,
        "history": storage.history(100, 0).unwrap(),
        "history_policy": storage.history_policy().unwrap(),
        "editor_preferences": storage.editor_preferences().unwrap(),
        "query_preferences": storage.query_preferences().unwrap(),
        "appearance": storage.appearance_layout().unwrap(),
    });
    println!("{}", serde_json::to_string_pretty(&saved).unwrap());
}
