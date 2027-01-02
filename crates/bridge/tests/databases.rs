use choscordb_bridge::{
    ffi, object_tab_context, object_tab_place, parse_object_tab_context, profile_database_label,
    profile_with_database,
};

fn profile(driver: &str) -> ffi::ProfileDto {
    ffi::ProfileDto {
        driver: driver.into(),
        path: "/data/main.sqlite".into(),
        database: "app".into(),
        ..Default::default()
    }
}

#[test]
fn switching_sets_the_field_that_each_driver_connects_with() {
    let sqlite = profile_with_database(profile("sqlite"), "/data/archive.db");
    assert!(sqlite.valid, "{}", sqlite.error);
    assert_eq!(sqlite.profile.path, "/data/archive.db");
    assert_eq!(sqlite.profile.database, "app");
    for driver in ["postgres", "mysql", "mariadb"] {
        let switched = profile_with_database(profile(driver), "reports");
        assert!(switched.valid, "{driver}");
        assert_eq!(switched.profile.database, "reports");
        assert_eq!(switched.profile.path, "/data/main.sqlite");
    }
}

#[test]
fn switching_rejects_empty_targets_and_unknown_drivers() {
    assert_eq!(
        profile_with_database(profile("postgres"), "").error,
        "Choose a database."
    );
    let unknown = profile_with_database(profile("oracle"), "reports");
    assert!(!unknown.valid);
    assert_eq!(unknown.error, "This connection cannot switch databases.");
}

#[test]
fn a_table_tab_keeps_the_database_that_it_was_opened_in() {
    let place = |driver: &str, tab: &str, now: &str| {
        let at = |database: &str| {
            let mut profile = profile_with_database(profile(driver), database).profile;
            profile.id = "p".into();
            object_tab_context(&profile, 7)
        };
        object_tab_place(&at(tab), &at(now))
    };
    for driver in ["postgres", "sqlserver", "sqlite"] {
        assert!(place(driver, "/a.db", "/a.db") == ffi::ObjectTabPlace::Here);
        assert!(place(driver, "/a.db", "/b.db") == ffi::ObjectTabPlace::OtherDatabase);
    }
    assert!(place("mysql", "shop", "copy") == ffi::ObjectTabPlace::Here);
    let mut owner = profile("postgres");
    owner.id = "p".into();
    let context = parse_object_tab_context(&object_tab_context(&owner, 7));
    assert_eq!(context.profile_id, "p");
    assert_eq!(context.database, "app");
    assert_eq!(profile_database_label(&owner), "app");
    assert_eq!(profile_database_label(&profile("sqlite")), "main.sqlite");
}
