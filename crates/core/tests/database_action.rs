use choscordb_core::{
    DatabaseActionField, DatabaseActionKind, DatabaseActionRequest, database_action_outcome,
    database_actions_unavailable, plan_database_action,
};
use choscordb_driver_api::ErrorKind;

fn request(driver: &str, kind: DatabaseActionKind) -> DatabaseActionRequest {
    DatabaseActionRequest {
        driver: driver.into(),
        kind,
        current: "app".into(),
        name: "sales".into(),
        new_name: String::new(),
        encoding: String::new(),
        collation: String::new(),
        confirmation: String::new(),
    }
}

#[test]
fn create_quotes_the_name_and_adds_encoding_and_collation() {
    assert_eq!(
        plan_database_action(&request("postgres", DatabaseActionKind::Create)).unwrap(),
        "CREATE DATABASE \"sales\";"
    );
    let postgres = DatabaseActionRequest {
        name: "a\"b".into(),
        encoding: "UTF8".into(),
        collation: "en_US.UTF-8".into(),
        ..request("postgres", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&postgres).unwrap(),
        "CREATE DATABASE \"a\"\"b\" TEMPLATE template0 ENCODING 'UTF8' LC_COLLATE 'en_US.UTF-8' LC_CTYPE 'en_US.UTF-8';"
    );
    let mysql = DatabaseActionRequest {
        name: "a`b".into(),
        encoding: "utf8mb4".into(),
        collation: "utf8mb4_unicode_ci".into(),
        ..request("mariadb", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&mysql).unwrap(),
        "CREATE DATABASE `a``b` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;"
    );
    let unsafe_encoding = DatabaseActionRequest {
        encoding: "UTF8'; DROP".into(),
        ..request("postgres", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&unsafe_encoding).unwrap_err().message,
        "An encoding or a collation has only letters, digits, dots, hyphens, underscores and @."
    );
    let empty = DatabaseActionRequest {
        name: " ".into(),
        ..request("mysql", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&empty).unwrap_err().message,
        "Enter a database name."
    );
}

#[test]
fn rename_and_drop_need_another_database_and_drop_needs_the_typed_name() {
    let rename = DatabaseActionRequest {
        new_name: "archive".into(),
        ..request("postgres", DatabaseActionKind::Rename)
    };
    assert_eq!(
        plan_database_action(&rename).unwrap(),
        "ALTER DATABASE \"sales\" RENAME TO \"archive\";"
    );
    assert_eq!(
        plan_database_action(&DatabaseActionRequest {
            name: "app".into(),
            ..rename.clone()
        })
        .unwrap_err()
        .message,
        "Switch to another database before you rename or drop this one."
    );
    assert_eq!(
        plan_database_action(&DatabaseActionRequest {
            new_name: "sales".into(),
            ..rename
        })
        .unwrap_err()
        .message,
        "Enter a new name that is different from the old name."
    );
    let drop = request("mysql", DatabaseActionKind::Drop);
    assert_eq!(
        plan_database_action(&drop).unwrap_err().message,
        "Type the database name sales to drop it."
    );
    assert_eq!(
        plan_database_action(&DatabaseActionRequest {
            confirmation: "sales".into(),
            ..drop
        })
        .unwrap(),
        "DROP DATABASE `sales`;"
    );
}

#[test]
fn unsupported_drivers_and_actions_return_a_typed_unsupported_error() {
    for kind in DatabaseActionKind::ALL {
        assert_eq!(
            plan_database_action(&request("sqlite", kind))
                .unwrap_err()
                .kind,
            ErrorKind::Unsupported
        );
        assert_eq!(
            plan_database_action(&request("sqlite", kind))
                .unwrap_err()
                .message,
            "SQLite keeps each database in its own file. Create, rename or delete the file instead."
        );
    }
    assert_eq!(
        plan_database_action(&DatabaseActionRequest {
            new_name: "archive".into(),
            ..request("mysql", DatabaseActionKind::Rename)
        })
        .unwrap_err()
        .message,
        "MySQL and MariaDB cannot rename a database."
    );
    assert_eq!(
        plan_database_action(&DatabaseActionRequest {
            new_name: "archive".into(),
            ..request("mariadb", DatabaseActionKind::Rename)
        })
        .unwrap_err()
        .kind,
        ErrorKind::Unsupported
    );
    assert_eq!(
        plan_database_action(&request("oracle", DatabaseActionKind::Create))
            .unwrap_err()
            .kind,
        ErrorKind::Unsupported
    );
    assert_eq!(
        plan_database_action(&DatabaseActionRequest {
            name: " ".into(),
            ..request("postgres", DatabaseActionKind::Create)
        })
        .unwrap_err()
        .kind,
        ErrorKind::InvalidInput
    );
    assert_eq!(
        DatabaseActionKind::from_code("drop"),
        Some(DatabaseActionKind::Drop)
    );
    assert_eq!(DatabaseActionKind::Create.label(), "New database");
}

#[test]
fn sql_server_actions_use_t_sql() {
    let create = DatabaseActionRequest {
        collation: "Latin1_General_100_CI_AS_SC_UTF8".into(),
        ..request("sqlserver", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&create).unwrap(),
        "CREATE DATABASE \"sales\" COLLATE Latin1_General_100_CI_AS_SC_UTF8;"
    );
    let encoded = DatabaseActionRequest {
        encoding: "UTF8".into(),
        ..request("sqlserver", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&encoded).unwrap_err().kind,
        ErrorKind::Unsupported
    );
    let rename = DatabaseActionRequest {
        new_name: "n".repeat(100),
        ..request("sqlserver", DatabaseActionKind::Rename)
    };
    assert_eq!(
        plan_database_action(&rename).unwrap(),
        format!(
            "ALTER DATABASE \"sales\" MODIFY NAME = \"{}\";",
            "n".repeat(100)
        )
    );
    let long = DatabaseActionRequest {
        name: "n".repeat(129),
        ..request("sqlserver", DatabaseActionKind::Create)
    };
    assert_eq!(
        plan_database_action(&long).unwrap_err().message,
        "A database name has at most 128 characters."
    );
}

#[test]
fn clickhouse_databases_rename_and_have_no_encoding() {
    let run = |request: &DatabaseActionRequest| plan_database_action(request);
    let long = "n".repeat(100);
    let create = DatabaseActionRequest {
        name: format!(r"a\{long}"),
        ..request("clickhouse", DatabaseActionKind::Create)
    };
    assert_eq!(
        run(&create).unwrap(),
        format!("CREATE DATABASE \"a\\\\{long}\";")
    );
    for (encoding, collation) in [("UTF8", ""), ("", "C")] {
        let error = run(&DatabaseActionRequest {
            encoding: encoding.into(),
            collation: collation.into(),
            ..request("clickhouse", DatabaseActionKind::Create)
        })
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Unsupported);
    }
    let rename = DatabaseActionRequest {
        new_name: "sold".into(),
        ..request("clickhouse", DatabaseActionKind::Rename)
    };
    assert_eq!(
        run(&rename).unwrap(),
        "RENAME DATABASE \"sales\" TO \"sold\";"
    );
    let drop = DatabaseActionRequest {
        confirmation: "sales".into(),
        ..request("clickhouse", DatabaseActionKind::Drop)
    };
    assert_eq!(run(&drop).unwrap(), "DROP DATABASE \"sales\";");
}

#[test]
fn an_error_names_its_field_and_tells_if_the_value_is_only_missing() {
    let place = |request: DatabaseActionRequest| {
        let error = plan_database_action(&request).unwrap_err();
        (error.field, error.missing)
    };
    let create = request("postgres", DatabaseActionKind::Create);
    let rename = request("postgres", DatabaseActionKind::Rename);
    let drop = request("postgres", DatabaseActionKind::Drop);
    let cases = [
        (
            DatabaseActionRequest {
                name: String::new(),
                ..create.clone()
            },
            (DatabaseActionField::Name, true),
        ),
        (
            DatabaseActionRequest {
                name: "n".repeat(64),
                ..create.clone()
            },
            (DatabaseActionField::Name, false),
        ),
        (
            DatabaseActionRequest {
                encoding: "UTF 8".into(),
                ..create.clone()
            },
            (DatabaseActionField::Encoding, false),
        ),
        (
            DatabaseActionRequest {
                collation: "a'b".into(),
                ..create
            },
            (DatabaseActionField::Collation, false),
        ),
        (
            DatabaseActionRequest {
                name: String::new(),
                ..rename.clone()
            },
            (DatabaseActionField::Name, false),
        ),
        (rename.clone(), (DatabaseActionField::NewName, true)),
        (
            DatabaseActionRequest {
                new_name: "sales".into(),
                ..rename
            },
            (DatabaseActionField::NewName, false),
        ),
        (drop.clone(), (DatabaseActionField::Confirmation, true)),
        (
            DatabaseActionRequest {
                confirmation: "sale".into(),
                ..drop
            },
            (DatabaseActionField::Confirmation, false),
        ),
        (
            request("sqlite", DatabaseActionKind::Create),
            (DatabaseActionField::Action, false),
        ),
        (
            DatabaseActionRequest {
                collation: "C".into(),
                ..request("clickhouse", DatabaseActionKind::Create)
            },
            (DatabaseActionField::Collation, false),
        ),
    ];
    for (request, expected) in cases {
        assert_eq!(place(request.clone()), expected, "{request:?}");
    }
}

#[test]
fn a_finished_action_says_what_changed() {
    let message = |kind| {
        let outcome = database_action_outcome(&DatabaseActionRequest {
            new_name: "orders".into(),
            ..request("postgres", kind)
        });
        (outcome.title, outcome.message)
    };
    assert_eq!(
        message(DatabaseActionKind::Create),
        ("Database created", "Created database sales.".into())
    );
    assert_eq!(
        message(DatabaseActionKind::Rename),
        (
            "Database renamed",
            "Renamed database sales to orders.".into()
        )
    );
    assert_eq!(
        message(DatabaseActionKind::Drop),
        ("Database dropped", "Dropped database sales.".into())
    );
}

#[test]
fn a_file_database_says_why_it_has_no_database_actions() {
    assert_eq!(database_actions_unavailable("postgres"), None);
    assert!(database_actions_unavailable("sqlite").is_some_and(|text| text.contains("file")));
    assert!(database_actions_unavailable("redis").is_some());
}
