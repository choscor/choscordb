use crate::object::{Key, OracleObject, Relation, Routine};
use crate::session::{Guard, call};
use choscordb_driver_api::{DriverError, ErrorKind, ObjectId, Result};
use std::sync::Arc;

const MAX_DDL: usize = 8 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Script {
    metadata_types: &'static [&'static str],
    plsql: bool,
}

pub(crate) fn script(object: &OracleObject) -> Result<Script> {
    let (metadata_types, plsql): (&'static [&'static str], bool) = match object {
        OracleObject::Relation(_, Relation::Table) => (&["TABLE"], false),
        OracleObject::Relation(_, Relation::View) => (&["VIEW"], false),
        OracleObject::Relation(_, Relation::MaterializedView) => (&["MATERIALIZED_VIEW"], false),
        OracleObject::Sequence(_) => (&["SEQUENCE"], false),
        OracleObject::Index(_) => (&["INDEX"], false),
        OracleObject::Key(_, Key::Primary | Key::Unique) => (&["CONSTRAINT"], false),
        OracleObject::Key(_, Key::Foreign) => (&["REF_CONSTRAINT"], false),
        OracleObject::Routine(_, Routine::Procedure) => (&["PROCEDURE"], true),
        OracleObject::Routine(_, Routine::Function) => (&["FUNCTION"], true),
        OracleObject::Routine(_, Routine::Package) => (&["PACKAGE_SPEC", "PACKAGE_BODY"], true),
        OracleObject::Trigger(_) => (&["TRIGGER"], true),
        OracleObject::Schema(_) | OracleObject::Group(..) | OracleObject::Column(..) => {
            return Err(DriverError::new(
                ErrorKind::Unsupported,
                "DDL is unavailable for this Oracle object",
            ));
        }
    };
    Ok(Script {
        metadata_types,
        plsql,
    })
}

pub(crate) fn join(parts: &[String], plsql: bool) -> String {
    let separator = if plsql { "\n/\n" } else { ";\n" };
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

pub(crate) async fn object_ddl(
    conn: &Arc<oracle::Connection>,
    object: &ObjectId,
) -> Result<String> {
    let target = OracleObject::parse(object)?;
    let Script {
        metadata_types,
        plsql,
    } = script(&target)?;
    let name = target.named().ok_or_else(crate::object::invalid)?.clone();
    let parts = call(conn, Guard::NONE, move |conn| {
        let mut parts = Vec::with_capacity(metadata_types.len());
        for (position, metadata_type) in metadata_types.iter().enumerate() {
            if position > 0
                && *metadata_type == "PACKAGE_BODY"
                && conn.query_row_as::<i64>(
                    "SELECT COUNT(*) FROM all_objects WHERE owner=:1 AND object_name=:2 AND object_type='PACKAGE BODY'",
                    &[&name.owner, &name.name],
                )? == 0
            {
                continue;
            }
            parts.push(conn.query_row_as::<String>(
                "SELECT DBMS_METADATA.GET_DDL(:1, :2, :3) FROM dual",
                &[metadata_type, &name.name, &name.owner],
            )?);
        }
        Ok(parts)
    })
    .await?;
    if parts.iter().map(String::len).sum::<usize>() > MAX_DDL {
        return Err(DriverError::new(
            ErrorKind::ResourceLimit,
            "The Oracle object DDL exceeds 8 MiB",
        ));
    }
    Ok(join(&parts, plsql))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::{Group, Name};

    #[test]
    fn each_object_kind_selects_its_metadata_type() {
        let name = || Name::new("S", "N");
        for (object, types, plsql) in [
            (
                OracleObject::Relation(name(), Relation::Table),
                &["TABLE"][..],
                false,
            ),
            (
                OracleObject::Relation(name(), Relation::View),
                &["VIEW"][..],
                false,
            ),
            (
                OracleObject::Relation(name(), Relation::MaterializedView),
                &["MATERIALIZED_VIEW"][..],
                false,
            ),
            (OracleObject::Sequence(name()), &["SEQUENCE"][..], false),
            (OracleObject::Index(name()), &["INDEX"][..], false),
            (
                OracleObject::Key(name(), Key::Primary),
                &["CONSTRAINT"][..],
                false,
            ),
            (
                OracleObject::Key(name(), Key::Unique),
                &["CONSTRAINT"][..],
                false,
            ),
            (
                OracleObject::Key(name(), Key::Foreign),
                &["REF_CONSTRAINT"][..],
                false,
            ),
            (
                OracleObject::Routine(name(), Routine::Procedure),
                &["PROCEDURE"][..],
                true,
            ),
            (
                OracleObject::Routine(name(), Routine::Function),
                &["FUNCTION"][..],
                true,
            ),
            (
                OracleObject::Routine(name(), Routine::Package),
                &["PACKAGE_SPEC", "PACKAGE_BODY"][..],
                true,
            ),
            (OracleObject::Trigger(name()), &["TRIGGER"][..], true),
        ] {
            assert_eq!(
                script(&object).unwrap(),
                Script {
                    metadata_types: types,
                    plsql
                }
            );
        }
        for object in [
            OracleObject::Schema("S".into()),
            OracleObject::Group("S".into(), Group::Tables),
            OracleObject::Column(name(), "C".into()),
        ] {
            assert_eq!(script(&object).unwrap_err().kind, ErrorKind::Unsupported);
        }
    }

    #[test]
    fn script_parts_are_trimmed_and_terminated_by_kind() {
        let parts = [
            "\n  CREATE PACKAGE p AS END;".to_owned(),
            "  CREATE PACKAGE BODY p AS END;\n".to_owned(),
        ];
        assert_eq!(
            join(&parts, true),
            "CREATE PACKAGE p AS END;\n/\nCREATE PACKAGE BODY p AS END;"
        );
        assert_eq!(
            join(&["\n  CREATE TABLE t (x NUMBER)".to_owned()], false),
            "CREATE TABLE t (x NUMBER)"
        );
    }
}
