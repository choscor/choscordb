use choscordb_core::{
    ObjectAction, ObjectScript, ObjectScriptText, object_action_availability, object_script,
    object_script_availability, prepare_object_action, truncate_traits,
};

fn truncate(cascade: bool, restart_identity: bool) -> ObjectAction {
    ObjectAction::Truncate {
        cascade,
        restart_identity,
    }
}

#[test]
fn drop_uses_trusted_identity_and_quotes_each_dialect() {
    let sqlite = prepare_object_action(
        ObjectAction::Drop,
        "sqlite",
        "table",
        r#"["main","a.\"b"]"#,
        "untrusted display text",
        "",
        "",
    )
    .unwrap();
    assert_eq!(sqlite.sql, "DROP TABLE \"main\".\"a.\"\"b\";");

    let postgres = prepare_object_action(
        ObjectAction::Drop,
        "postgres",
        "view",
        "pg:relation:42",
        "\"public\".\"order\"",
        "",
        "",
    )
    .unwrap();
    assert_eq!(postgres.sql, "DROP VIEW \"public\".\"order\";");

    let mysql = prepare_object_action(
        ObjectAction::Drop,
        "mysql",
        "table",
        "[\"db\",\"a`b\"]",
        "untrusted display text",
        "",
        "",
    )
    .unwrap();
    assert_eq!(mysql.sql, "DROP TABLE `db`.`a``b`;");
}

#[test]
fn rename_preserves_identity_and_escapes_the_target_name() {
    let sqlite = prepare_object_action(
        ObjectAction::Rename,
        "sqlite",
        "table",
        "[\"aux\",\"old.name\"]",
        "ignored",
        "x\"; DROP TABLE victims;--",
        "",
    )
    .unwrap();
    assert_eq!(
        sqlite.sql,
        "ALTER TABLE \"aux\".\"old.name\" RENAME TO \"x\"\"; DROP TABLE victims;--\";"
    );
    assert_eq!(
        sqlite.new_object_id,
        "[\"aux\",\"x\\\"; DROP TABLE victims;--\"]"
    );
    assert_eq!(
        sqlite.new_qualified_name,
        "\"aux\".\"x\"\"; DROP TABLE victims;--\""
    );

    let postgres = prepare_object_action(
        ObjectAction::Rename,
        "postgres",
        "view",
        "pg:relation:42",
        "\"odd.schema\".\"a\"\"b\"",
        "select.x",
        "",
    )
    .unwrap();
    assert_eq!(
        postgres.sql,
        "ALTER VIEW \"odd.schema\".\"a\"\"b\" RENAME TO \"select.x\";"
    );
    assert_eq!(postgres.new_object_id, "pg:relation:42");

    let mysql = prepare_object_action(
        ObjectAction::Rename,
        "mysql",
        "view",
        "[\"db\",\"order\"]",
        "ignored",
        "x`y",
        "",
    )
    .unwrap();
    assert_eq!(mysql.sql, "RENAME TABLE `db`.`order` TO `db`.`x``y`;");
    assert_eq!(mysql.new_object_id, "[\"db\",\"x`y\"]");
}

#[test]
fn rejects_unsupported_relations_and_invalid_identifiers() {
    let sqlite_id = "[\"main\",\"orders\"]";
    for target in ["", "orders", "  ", "bad\0name", "SQLite_foo"] {
        assert!(
            prepare_object_action(
                ObjectAction::Rename,
                "sqlite",
                "table",
                sqlite_id,
                "ignored",
                target,
                ""
            )
            .is_err(),
            "target {target:?} should be rejected"
        );
    }
    let nearby_valid = prepare_object_action(
        ObjectAction::Rename,
        "sqlite",
        "table",
        sqlite_id,
        "ignored",
        "sqlitefoo",
        "",
    )
    .unwrap();
    assert_eq!(
        nearby_valid.sql,
        "ALTER TABLE \"main\".\"orders\" RENAME TO \"sqlitefoo\";"
    );
    assert_eq!(
        prepare_object_action(
            ObjectAction::Rename,
            "sqlite",
            "view",
            sqlite_id,
            "ignored",
            "other",
            ""
        ),
        Err("SQLite does not support renaming views directly.")
    );
    for (driver, kind, id, qualified, subtype) in [
        ("sqlite", "index", sqlite_id, "ignored", ""),
        ("sqlite", "table", "[\"main\",\"a\",\"b\"]", "ignored", ""),
        ("sqlite", "table", "not-json", "ignored", ""),
        (
            "postgres",
            "table",
            "pg:relation:42",
            "\"main\".\"safe\";DROP TABLE x;",
            "",
        ),
        (
            "postgres",
            "table",
            "pg:relation:0",
            "\"main\".\"safe\"",
            "",
        ),
        (
            "postgres",
            "view",
            "pg:relation:42",
            "\"s\".\"v\"",
            "foreign_table",
        ),
        ("sqlite", "table", sqlite_id, "ignored", "foreign_table"),
        (
            "postgres",
            "table",
            "pg:relation:42",
            "\"s\".\"v\"",
            "materialized_view",
        ),
        (
            "postgres",
            "view",
            "pg:relation:42",
            "\"s\".\"v\"",
            "unknown",
        ),
    ] {
        assert!(
            prepare_object_action(ObjectAction::Drop, driver, kind, id, qualified, "", subtype)
                .is_err(),
            "invalid {driver} {kind} relation should be rejected"
        );
    }
    for (driver, id, qualified, target) in [
        (
            "postgres",
            "pg:relation:42",
            "\"main\".\"safe\"",
            "x".repeat(64),
        ),
        ("mysql", "[\"db\",\"old\"]", "ignored", "x".repeat(65)),
        (
            "mysql",
            "[\"db\",\"old\"]",
            "ignored",
            "trailing ".to_owned(),
        ),
        ("mysql", "[\"db\",\"old\"]", "ignored", "😀".to_owned()),
    ] {
        assert!(
            prepare_object_action(
                ObjectAction::Rename,
                driver,
                "table",
                id,
                qualified,
                &target,
                ""
            )
            .is_err()
        );
    }
}

#[test]
fn postgres_special_relations_use_their_own_ddl() {
    for (kind, subtype, verb) in [
        ("view", "materialized_view", "MATERIALIZED VIEW"),
        ("table", "foreign_table", "FOREIGN TABLE"),
    ] {
        let drop = prepare_object_action(
            ObjectAction::Drop,
            "postgres",
            kind,
            "pg:relation:84",
            "\"s\".\"old\"",
            "",
            subtype,
        )
        .unwrap();
        assert_eq!(drop.sql, format!("DROP {verb} \"s\".\"old\";"));
        let rename = prepare_object_action(
            ObjectAction::Rename,
            "postgres",
            kind,
            "pg:relation:84",
            "\"s\".\"old\"",
            "new.name",
            subtype,
        )
        .unwrap();
        assert_eq!(
            rename.sql,
            format!("ALTER {verb} \"s\".\"old\" RENAME TO \"new.name\";")
        );
    }
}

#[test]
fn display_identity_preserves_quoted_dots_and_escaped_delimiters() {
    use choscordb_core::object_display_identity;
    for (id, label, schema, name) in [
        (r#"["main","a.\"b"]"#, "ignored", Some("main"), "a.\"b"),
        (
            "pg:relation:42",
            r#""odd.schema"."a""b""#,
            Some("odd.schema"),
            "a\"b",
        ),
        ("opaque", "`odd.db`.`a``b`", Some("odd.db"), "a`b"),
        ("opaque", "public.table", Some("public"), "table"),
        ("opaque", "table", None, "table"),
        ("opaque", "\"unterminated", None, "\"unterminated"),
    ] {
        let actual = object_display_identity(id, label);
        assert_eq!(
            actual,
            (schema.map(str::to_owned), name.to_owned()),
            "{label}"
        );
    }
}

#[test]
fn display_name_drops_the_quotes_of_each_part() {
    use choscordb_core::object_display_name;
    for (qualified, expected) in [
        (r#""main"."customers""#, "main.customers"),
        ("`odd.db`.`a``b`", "odd.db.a`b"),
        ("`project`.`data`.`events`", "project.data.events"),
        ("public.table", "public.table"),
        ("\"unterminated", "\"unterminated"),
        ("", ""),
    ] {
        assert_eq!(object_display_name(qualified), expected);
    }
}

#[test]
fn availability_needs_no_identity_and_matches_preparation() {
    for driver in ["sqlite", "postgres", "mysql"] {
        for action in [ObjectAction::Drop, ObjectAction::Rename] {
            assert_eq!(
                object_action_availability(action, driver, "table", ""),
                Ok(())
            );
        }
    }
    assert_eq!(
        object_action_availability(ObjectAction::Rename, "sqlite", "view", ""),
        Err("SQLite does not support renaming views directly.")
    );
    assert_eq!(
        object_action_availability(ObjectAction::Drop, "sqlite", "view", ""),
        Ok(())
    );
    assert!(object_action_availability(ObjectAction::Drop, "postgres", "index", "").is_err());
    assert!(object_action_availability(ObjectAction::Drop, "oracle", "table", "").is_err());
    assert_eq!(
        object_action_availability(ObjectAction::Drop, "postgres", "view", "materialized_view"),
        Ok(())
    );
    assert!(
        object_action_availability(ObjectAction::Drop, "mysql", "view", "materialized_view")
            .is_err()
    );
}

#[test]
fn mariadb_relations_use_the_mysql_dialect() {
    let drop = prepare_object_action(
        ObjectAction::Drop,
        "mariadb",
        "table",
        "[\"db\",\"a`b\"]",
        "ignored",
        "",
        "",
    )
    .unwrap();
    assert_eq!(drop.sql, "DROP TABLE `db`.`a``b`;");
    let rename = prepare_object_action(
        ObjectAction::Rename,
        "mariadb",
        "view",
        "[\"db\",\"order\"]",
        "ignored",
        "x`y",
        "",
    )
    .unwrap();
    assert_eq!(rename.sql, "RENAME TABLE `db`.`order` TO `db`.`x``y`;");
    assert_eq!(rename.new_object_id, "[\"db\",\"x`y\"]");
    assert!(
        prepare_object_action(
            ObjectAction::Rename,
            "mariadb",
            "table",
            "[\"db\",\"old\"]",
            "ignored",
            &"x".repeat(65),
            "",
        )
        .is_err()
    );
}

#[test]
fn mariadb_sequences_drop_and_rename_like_tables() {
    let drop = prepare_object_action(
        ObjectAction::Drop,
        "mariadb",
        "sequence",
        "[\"db\",\"order_ids\"]",
        "ignored",
        "",
        "",
    )
    .unwrap();
    assert_eq!(drop.sql, "DROP SEQUENCE `db`.`order_ids`;");
    let rename = prepare_object_action(
        ObjectAction::Rename,
        "mariadb",
        "sequence",
        "[\"db\",\"order_ids\"]",
        "ignored",
        "invoice_ids",
        "",
    )
    .unwrap();
    assert_eq!(
        rename.sql,
        "RENAME TABLE `db`.`order_ids` TO `db`.`invoice_ids`;"
    );
    assert_eq!(rename.new_object_id, "[\"db\",\"invoice_ids\"]");
    for driver in ["mysql", "postgres", "sqlite"] {
        assert_eq!(
            object_action_availability(ObjectAction::Drop, driver, "sequence", ""),
            Err("This connection does not support sequence actions."),
            "{driver}"
        );
    }
}

#[test]
fn mariadb_system_versioned_tables_drop_and_rename() {
    for action in [ObjectAction::Drop, ObjectAction::Rename] {
        assert_eq!(
            object_action_availability(action, "mariadb", "table", "system_versioned"),
            Ok(())
        );
    }
    assert_eq!(
        prepare_object_action(
            ObjectAction::Drop,
            "mariadb",
            "table",
            "[\"db\",\"audit\"]",
            "ignored",
            "",
            "system_versioned",
        )
        .unwrap()
        .sql,
        "DROP TABLE `db`.`audit`;"
    );
    assert!(
        object_action_availability(ObjectAction::Drop, "mysql", "table", "system_versioned")
            .is_err()
    );
    assert!(
        object_action_availability(ObjectAction::Drop, "mariadb", "view", "system_versioned")
            .is_err()
    );
}

#[test]
fn truncate_uses_each_dialect_and_postgres_options() {
    let postgres = prepare_object_action(
        truncate(true, true),
        "postgres",
        "table",
        "pg:relation:7",
        "\"public\".\"orders\"",
        "",
        "",
    )
    .unwrap();
    assert_eq!(
        postgres.statements,
        ["TRUNCATE TABLE \"public\".\"orders\" RESTART IDENTITY CASCADE;"]
    );
    let plain = prepare_object_action(
        truncate(false, false),
        "postgres",
        "table",
        "pg:relation:7",
        "\"public\".\"orders\"",
        "",
        "",
    )
    .unwrap();
    assert_eq!(plain.sql, "TRUNCATE TABLE \"public\".\"orders\";");
    let mysql = prepare_object_action(
        truncate(false, false),
        "mariadb",
        "table",
        "[\"shop\",\"orders\"]",
        "",
        "",
        "",
    )
    .unwrap();
    assert_eq!(mysql.sql, "TRUNCATE TABLE `shop`.`orders`;");
    let sqlite = prepare_object_action(
        truncate(false, false),
        "sqlite",
        "table",
        "[\"main\",\"orders\"]",
        "",
        "",
        "",
    )
    .unwrap();
    assert_eq!(sqlite.sql, "DELETE FROM \"main\".\"orders\";");
}

#[test]
fn truncate_rejects_options_and_kinds_that_a_driver_cannot_run() {
    assert!(truncate_traits("postgres").cascade && truncate_traits("postgres").restart_identity);
    for driver in ["sqlite", "mysql", "mariadb"] {
        let traits = truncate_traits(driver);
        assert!(!traits.cascade && !traits.restart_identity, "{driver}");
    }
    assert_eq!(
        prepare_object_action(
            truncate(true, false),
            "mysql",
            "table",
            "[\"shop\",\"orders\"]",
            "",
            "",
            ""
        ),
        Err("This connection does not support CASCADE for truncate.")
    );
    assert_eq!(
        prepare_object_action(
            truncate(false, true),
            "sqlite",
            "table",
            "[\"main\",\"orders\"]",
            "",
            "",
            ""
        ),
        Err("This connection does not support RESTART IDENTITY for truncate.")
    );
    assert_eq!(
        object_action_availability(truncate(false, false), "postgres", "view", ""),
        Err("Only tables support this action.")
    );
    assert_eq!(
        object_action_availability(truncate(false, false), "postgres", "table", "foreign_table"),
        Err("Only tables support this action.")
    );
}

#[test]
fn clone_copies_structure_and_optional_rows() {
    let postgres = prepare_object_action(
        ObjectAction::Clone { with_data: true },
        "postgres",
        "table",
        "pg:relation:7",
        "\"public\".\"orders\"",
        "orders copy",
        "",
    )
    .unwrap();
    assert_eq!(
        postgres.statements,
        [
            "CREATE TABLE \"public\".\"orders copy\" (LIKE \"public\".\"orders\" INCLUDING ALL);",
            "INSERT INTO \"public\".\"orders copy\" OVERRIDING SYSTEM VALUE SELECT * FROM \"public\".\"orders\";"
        ]
    );
    assert_eq!(postgres.new_qualified_name, "\"public\".\"orders copy\"");
    let mysql = prepare_object_action(
        ObjectAction::Clone { with_data: false },
        "mysql",
        "table",
        "[\"shop\",\"orders\"]",
        "",
        "orders_copy",
        "",
    )
    .unwrap();
    assert_eq!(
        mysql.statements,
        ["CREATE TABLE `shop`.`orders_copy` LIKE `shop`.`orders`;"]
    );
    assert_eq!(mysql.new_object_id, "[\"shop\",\"orders_copy\"]");
    assert_eq!(
        prepare_object_action(
            ObjectAction::Clone { with_data: false },
            "mysql",
            "table",
            "[\"shop\",\"orders\"]",
            "",
            "orders",
            ""
        ),
        Err("Enter a different object name.")
    );
    assert_eq!(
        object_action_availability(
            ObjectAction::Clone { with_data: true },
            "sqlite",
            "table",
            ""
        ),
        Err("SQLite cannot clone a table with its keys and indexes.")
    );
}

#[test]
fn action_codes_select_each_action() {
    assert_eq!(
        ObjectAction::from_code("truncate", true, false, true),
        Some(truncate(true, false))
    );
    assert_eq!(
        ObjectAction::from_code("clone", false, false, true),
        Some(ObjectAction::Clone { with_data: true })
    );
    assert_eq!(
        ObjectAction::from_code("drop", true, true, true),
        Some(ObjectAction::Drop)
    );
    assert_eq!(ObjectAction::from_code("purge", false, false, false), None);
}

#[test]
fn copy_scripts_build_sql_or_request_ddl() {
    let id = "[\"main\",\"orders\"]";
    let script = |script| object_script(script, "sqlite", "table", id, "", "");
    assert_eq!(script(ObjectScript::Create), Ok(ObjectScriptText::Ddl));
    assert_eq!(
        script(ObjectScript::Drop),
        Ok(ObjectScriptText::Sql(
            "DROP TABLE \"main\".\"orders\";".into()
        ))
    );
    assert_eq!(
        script(ObjectScript::Truncate),
        Ok(ObjectScriptText::Sql(
            "DELETE FROM \"main\".\"orders\";".into()
        ))
    );
    assert_eq!(
        script(ObjectScript::SelectRows),
        Ok(ObjectScriptText::Sql(
            "SELECT * FROM \"main\".\"orders\" LIMIT 100;".into()
        ))
    );
    assert_eq!(
        object_script(ObjectScript::Create, "sqlite", "table", "bad", "", ""),
        Err("The selected object has an invalid identity.")
    );
    assert_eq!(
        object_script_availability(ObjectScript::Truncate, "mysql", "view", ""),
        Err("Only tables support this action.")
    );
    assert_eq!(
        object_script_availability(ObjectScript::SelectRows, "mariadb", "sequence", ""),
        Err("Only tables and views support this script.")
    );
    assert_eq!(ObjectScript::SelectRows.label(), "SELECT 100 rows");
    assert_eq!(
        ObjectScript::from_code("select"),
        Some(ObjectScript::SelectRows)
    );
}

#[test]
fn sql_server_actions_read_the_driver_object_id() {
    let run = |action, kind: &str, id: &str, name: &str| {
        prepare_object_action(action, "sqlserver", kind, id, "untrusted", name, "")
    };
    let renamed = run(
        ObjectAction::Rename,
        "table",
        "mssql:table:d%3Ao:it's",
        "new:name",
    )
    .unwrap();
    assert_eq!(
        renamed.sql,
        "EXEC sp_rename N'\"d:o\".\"it''s\"', N'new:name';"
    );
    assert_eq!(renamed.new_object_id, "mssql:table:d%3Ao:new%3Aname");
    assert_eq!(renamed.new_qualified_name, "\"d:o\".\"new:name\"");
    assert_eq!(
        run(ObjectAction::Drop, "sequence", "mssql:sequence:dbo:s", "")
            .unwrap()
            .sql,
        "DROP SEQUENCE \"dbo\".\"s\";"
    );
    assert_eq!(
        run(truncate(false, false), "table", "mssql:table:dbo:t", "")
            .unwrap()
            .sql,
        "TRUNCATE TABLE \"dbo\".\"t\";"
    );
    assert!(run(ObjectAction::Rename, "view", "mssql:view:dbo:v", "w").is_err());
    assert!(run(ObjectAction::Drop, "table", "mssql:index:dbo:t", "").is_err());
    assert_eq!(
        object_script(
            ObjectScript::SelectRows,
            "sqlserver",
            "view",
            "mssql:view:dbo:v",
            "",
            ""
        ),
        Ok(ObjectScriptText::Sql(
            "SELECT TOP (100) * FROM \"dbo\".\"v\";".into()
        ))
    );
}

#[test]
fn duckdb_actions_read_the_driver_object_id() {
    let run = |action, kind: &str, id: &str, name: &str| {
        prepare_object_action(action, "duckdb", kind, id, "untrusted", name, "")
    };
    let renamed = run(
        ObjectAction::Rename,
        "view",
        "duckdb:view:s%3A1:v",
        "new:name",
    )
    .unwrap();
    assert_eq!(
        renamed.sql,
        "ALTER VIEW \"s:1\".\"v\" RENAME TO \"new:name\";"
    );
    assert_eq!(renamed.new_object_id, "duckdb:view:s%3A1:new%3Aname");
    assert_eq!(
        run(ObjectAction::Drop, "sequence", "duckdb:sequence:main:s", "")
            .unwrap()
            .sql,
        "DROP SEQUENCE \"main\".\"s\";"
    );
    assert_eq!(
        run(truncate(false, false), "table", "duckdb:table:main:t", "")
            .unwrap()
            .sql,
        "TRUNCATE TABLE \"main\".\"t\";"
    );
    assert!(
        run(
            ObjectAction::Rename,
            "sequence",
            "duckdb:sequence:main:s",
            "r"
        )
        .is_err()
    );
    assert!(run(ObjectAction::Drop, "table", "mssql:table:main:t", "").is_err());
}

#[test]
fn clickhouse_actions_follow_the_relation_kind() {
    let run = |action, kind: &str, id: &str, name: &str, subtype: &str| {
        prepare_object_action(action, "clickhouse", kind, id, "untrusted", name, subtype)
    };
    let renamed = run(
        ObjectAction::Rename,
        "view",
        "clickhouse:view:d%3A1:v",
        r"new:\name",
        "",
    )
    .unwrap();
    assert_eq!(
        renamed.sql,
        r#"RENAME TABLE "d:1"."v" TO "d:1"."new:\\name";"#
    );
    assert_eq!(
        renamed.new_object_id,
        format!(
            "clickhouse:view:d%3A1:{}",
            choscordb_driver_api::escape_object_part(r"new:\name")
        )
    );
    for (kind, id, subtype, drop, rename) in [
        (
            "table",
            "clickhouse:table:db:t",
            "",
            r#"DROP TABLE "db"."t";"#,
            r#"RENAME TABLE "db"."t" TO "db"."n";"#,
        ),
        (
            "view",
            "clickhouse:matview:db:t",
            "materialized_view",
            r#"DROP VIEW "db"."t";"#,
            r#"RENAME TABLE "db"."t" TO "db"."n";"#,
        ),
        (
            "view",
            "clickhouse:dictionary:db:t",
            "dictionary",
            r#"DROP DICTIONARY "db"."t";"#,
            r#"RENAME DICTIONARY "db"."t" TO "db"."n";"#,
        ),
    ] {
        assert_eq!(
            run(ObjectAction::Drop, kind, id, "", subtype).unwrap().sql,
            drop
        );
        assert_eq!(
            run(ObjectAction::Rename, kind, id, "n", subtype)
                .unwrap()
                .sql,
            rename
        );
        assert_eq!(
            run(truncate(false, false), kind, id, "", subtype).is_ok(),
            kind == "table"
        );
        assert!(
            object_script(
                ObjectScript::SelectRows,
                "clickhouse",
                kind,
                id,
                "",
                subtype
            )
            .is_ok()
        );
    }
    let clone = |with_data| {
        run(
            ObjectAction::Clone { with_data },
            "table",
            "clickhouse:table:db:t",
            "c",
            "",
        )
        .unwrap()
    };
    assert_eq!(clone(false).sql, r#"CREATE TABLE "db"."c" AS "db"."t";"#);
    assert_eq!(
        clone(true).statements[1],
        r#"INSERT INTO "db"."c" SELECT * FROM "db"."t";"#
    );
    assert_eq!(clone(true).new_object_id, "clickhouse:table:db:c");
    assert!(
        run(
            truncate(true, false),
            "table",
            "clickhouse:table:db:t",
            "",
            ""
        )
        .is_err()
    );
    assert!(
        run(
            ObjectAction::Drop,
            "sequence",
            "clickhouse:sequence:db:s",
            "",
            ""
        )
        .is_err()
    );
    assert!(run(ObjectAction::Drop, "table", "duckdb:table:db:t", "", "").is_err());
}

#[test]
fn mongodb_actions_use_shell_statements_with_escaped_names() {
    let id = "mongodb:table:shop:order\"s";
    let prepare = |action, kind: &str, name: &str| {
        let id = id.replace("table", kind);
        prepare_object_action(action, "mongodb", kind, &id, "ignored", name, "")
    };
    let collection = "db.getSiblingDB(\"shop\").getCollection(\"order\\\"s\")";
    let dropped = prepare(ObjectAction::Drop, "view", "").unwrap();
    assert_eq!(dropped.sql, format!("{collection}.drop();"));
    let emptied = prepare(truncate(false, false), "table", "").unwrap();
    assert_eq!(emptied.sql, format!("{collection}.deleteMany({{}});"));
    let renamed = prepare(ObjectAction::Rename, "table", "a:b\"").unwrap();
    assert_eq!(
        renamed.sql,
        format!("{collection}.renameCollection(\"a:b\\\"\");")
    );
    assert_eq!(renamed.new_qualified_name, "\"shop\".\"a:b\"\"\"");
    assert_ne!(renamed.new_object_id, "mongodb:table:shop:a:b\"");
    assert_eq!(
        prepare(ObjectAction::Rename, "table", "order\"s"),
        Err("Enter a different object name.")
    );
    assert_eq!(
        prepare(ObjectAction::Rename, "table", " "),
        Err("Enter a valid unqualified object name.")
    );
}

#[test]
fn mongodb_refuses_actions_that_the_server_does_not_have() {
    let available = |action, kind| object_action_availability(action, "mongodb", kind, "").is_ok();
    assert!(available(ObjectAction::Rename, "table"));
    assert!(!available(ObjectAction::Rename, "view"));
    assert!(!available(truncate(false, false), "view"));
    assert!(!available(truncate(true, false), "table"));
    assert!(!available(truncate(false, true), "table"));
    assert!(!available(ObjectAction::Clone { with_data: true }, "table"));
    assert!(!available(ObjectAction::Drop, "sequence"));
    let rows = object_script(
        ObjectScript::SelectRows,
        "mongodb",
        "table",
        "mongodb:table:shop:orders",
        "",
        "",
    );
    assert_eq!(
        rows,
        Ok(ObjectScriptText::Sql(
            "db.getSiblingDB(\"shop\").getCollection(\"orders\").find().limit(100);".into()
        ))
    );
}

#[test]
fn each_database_without_sql_writes_its_actions_in_its_own_language() {
    use choscordb_driver_api::NosqlEngine;
    use choscordb_sql_language::{
        AssistantStatement, SqlDialect, assistant_statement, statement_ranges,
    };
    for engine in NosqlEngine::ALL {
        let driver = engine.traits().id;
        let (object, named) = match engine {
            NosqlEngine::Redis | NosqlEngine::Valkey => ("db0:*", "SELECT 0"),
            _ => ("shop:orders", "orders"),
        };
        let id = format!("{driver}:table:{object}");
        let judged = |sql: &str| {
            let last = statement_ranges(sql, engine.into()).pop().unwrap();
            assistant_statement(&sql[last], engine.into())
        };
        assert_eq!(SqlDialect::for_driver(driver, ""), engine.into());
        for action in [
            ObjectAction::Drop,
            ObjectAction::Rename,
            truncate(false, false),
            truncate(true, true),
            ObjectAction::Clone { with_data: true },
        ] {
            let plan = prepare_object_action(action, driver, "table", &id, "", "copy", "");
            let available = object_action_availability(action, driver, "table", "").is_ok();
            assert_eq!(plan.is_ok(), available, "{driver} {action:?} {plan:?}");
            if let Ok(plan) = plan {
                assert!(plan.sql.contains(named), "{driver} {}", plan.sql);
                assert_eq!(
                    judged(&plan.sql),
                    Ok(AssistantStatement::Change),
                    "{}",
                    plan.sql
                );
            }
        }
        let create = object_script(ObjectScript::Create, driver, "table", &id, "", "");
        assert_eq!(create, Ok(ObjectScriptText::Ddl), "{driver}");
        let rows = object_script(ObjectScript::SelectRows, driver, "table", &id, "", "");
        let Ok(ObjectScriptText::Sql(rows)) = rows else {
            panic!("{driver} {rows:?}");
        };
        assert_eq!(
            judged(&rows),
            Ok(AssistantStatement::Read),
            "{driver} {rows}"
        );
    }
}

#[test]
fn only_the_group_of_all_redis_keys_offers_truncate() {
    for driver in ["redis", "valkey"] {
        let available =
            |script, subtype| object_script_availability(script, driver, "table", subtype);
        assert!(available(ObjectScript::Truncate, "").is_ok());
        assert!(available(ObjectScript::Truncate, "key_prefix").is_err());
        assert!(available(ObjectScript::SelectRows, "key_prefix").is_ok());
        assert!(
            object_action_availability(truncate(false, false), driver, "table", "key_prefix")
                .is_err()
        );
    }
}

#[test]
fn an_object_action_waits_for_the_first_blocker_in_order() {
    use choscordb_core::{ObjectActionGate, ObjectActionRefusal, object_action_refusal};
    let ready = ObjectActionGate {
        connection_available: true,
        object_current: true,
        ..Default::default()
    };
    assert_eq!(object_action_refusal(ready), None);
    let message = |gate| match object_action_refusal(gate) {
        Some(ObjectActionRefusal::Wait(message)) => message,
        other => panic!("expected a notice, got {other:?}"),
    };
    let mut gate = ObjectActionGate {
        object_data_active: true,
        ..ready
    };
    assert!(message(gate).contains("object data work"));
    gate.inspection_active = true;
    assert!(message(gate).contains("object inspection"));
    gate.database_work_active = true;
    assert!(message(gate).contains("active database work"));
    gate.object_current = false;
    assert!(message(gate).starts_with("The selected object changed. Refresh the navigator"));
    gate.connection_available = false;
    assert!(matches!(
        object_action_refusal(gate),
        Some(ObjectActionRefusal::Failed(message))
            if message.starts_with("The selected connection is no longer available. ")
    ));
    gate.another_action_active = true;
    assert!(message(gate).contains("current object action"));
}
