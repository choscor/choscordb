use choscordb_driver_api::ObjectKind;

pub(crate) struct Relation {
    pub kind: ObjectKind,
    pub subtype: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flavor {
    Mysql,
    Mariadb,
    Tidb,
}

impl Flavor {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Mysql | Self::Tidb => "mysql",
            Self::Mariadb => "mariadb",
        }
    }

    pub(crate) fn product(self) -> &'static str {
        match self {
            Self::Mysql | Self::Tidb => "MySQL",
            Self::Mariadb => "MariaDB",
        }
    }

    pub(crate) fn of_server(version: &str) -> Self {
        if version.contains("-MariaDB") {
            Self::Mariadb
        } else if version.contains("-TiDB-") {
            Self::Tidb
        } else {
            Self::Mysql
        }
    }

    pub(crate) fn on_server(self, server: Self) -> Self {
        if server == Self::Tidb { server } else { self }
    }

    pub(crate) fn read_only_session(self) -> Option<&'static str> {
        match self {
            Self::Mysql | Self::Mariadb => Some("SET SESSION TRANSACTION READ ONLY"),
            Self::Tidb => None,
        }
    }

    pub(crate) fn begin_object_read(self) -> &'static str {
        match self {
            Self::Mysql | Self::Mariadb => "START TRANSACTION READ ONLY",
            Self::Tidb => "START TRANSACTION",
        }
    }

    pub(crate) fn base_table(self, table_type: &str) -> bool {
        table_type == "BASE TABLE" || (self == Self::Mariadb && table_type == "SYSTEM VERSIONED")
    }

    pub(crate) fn relation(self, table_type: &str) -> Relation {
        let (kind, subtype) = match (self, table_type) {
            (_, "VIEW") | (Self::Mariadb, "SYSTEM VIEW") => (ObjectKind::View, None),
            (Self::Mariadb, "SEQUENCE") => (ObjectKind::Sequence, None),
            (Self::Mariadb, "SYSTEM VERSIONED") => (ObjectKind::Table, Some("system_versioned")),
            _ => (ObjectKind::Table, None),
        };
        Relation { kind, subtype }
    }

    pub(crate) fn mismatch_notice(self, server: Self) -> Option<&'static str> {
        match (self, server) {
            (Self::Mysql, Self::Mariadb) => {
                Some("This server is MariaDB; use a MariaDB connection for MariaDB features")
            }
            (Self::Mariadb, Self::Mysql | Self::Tidb) => {
                Some("This server is MySQL; use a MySQL connection for MySQL behavior")
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Flavor;

    #[test]
    fn server_family_comes_from_the_version_suffix() {
        assert_eq!(Flavor::of_server("11.4.13-MariaDB"), Flavor::Mariadb);
        assert_eq!(Flavor::of_server("10.11.19-MariaDB-log"), Flavor::Mariadb);
        assert_eq!(Flavor::of_server("8.0.11-TiDB-v8.5.0"), Flavor::Tidb);
        assert_eq!(Flavor::of_server("8.4.6"), Flavor::Mysql);
        assert_eq!(Flavor::of_server("8.0.36-commercial"), Flavor::Mysql);
    }

    #[test]
    fn only_a_family_mismatch_produces_a_notice() {
        assert!(
            Flavor::Mysql
                .mismatch_notice(Flavor::Mariadb)
                .unwrap()
                .contains("use a MariaDB connection")
        );
        assert!(
            Flavor::Mariadb
                .mismatch_notice(Flavor::Mysql)
                .unwrap()
                .contains("use a MySQL connection")
        );
        assert_eq!(Flavor::Mysql.mismatch_notice(Flavor::Mysql), None);
        assert_eq!(Flavor::Mariadb.mismatch_notice(Flavor::Mariadb), None);
    }
}
