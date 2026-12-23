use crate::error::invalid;
use choscordb_driver_api::{
    ObjectId, ObjectKind, Result, TableRef, escape_object_part as escape,
    unescape_object_part as unescape,
};

const PREFIX: &str = "clickhouse";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relation {
    Table,
    View,
    MaterializedView,
    Dictionary,
}

impl Relation {
    pub(crate) const ALL: [Self; 4] = [
        Self::Table,
        Self::View,
        Self::MaterializedView,
        Self::Dictionary,
    ];
    fn tag(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::View => "view",
            Self::MaterializedView => "matview",
            Self::Dictionary => "dictionary",
        }
    }
    pub(crate) fn kind(self) -> ObjectKind {
        match self {
            Self::Table => ObjectKind::Table,
            Self::View | Self::MaterializedView | Self::Dictionary => ObjectKind::View,
        }
    }
    pub(crate) fn subtype(self) -> Option<&'static str> {
        match self {
            Self::Table | Self::View => None,
            Self::MaterializedView => Some("materialized_view"),
            Self::Dictionary => Some("dictionary"),
        }
    }
    pub(crate) fn engines(self) -> &'static str {
        match self {
            Self::Table => {
                "engine NOT IN ('View', 'LiveView', 'WindowView', 'MaterializedView', 'Dictionary')"
            }
            Self::View => "engine IN ('View', 'LiveView', 'WindowView')",
            Self::MaterializedView => "engine = 'MaterializedView'",
            Self::Dictionary => "engine = 'Dictionary'",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Relations(Relation),
    Functions,
}

impl Group {
    pub(crate) const ALL: [Self; 5] = [
        Self::Relations(Relation::Table),
        Self::Relations(Relation::View),
        Self::Relations(Relation::MaterializedView),
        Self::Relations(Relation::Dictionary),
        Self::Functions,
    ];
    fn tag(self) -> &'static str {
        match self {
            Self::Relations(Relation::Table) => "tables",
            Self::Relations(Relation::View) => "views",
            Self::Relations(Relation::MaterializedView) => "materialized_views",
            Self::Relations(Relation::Dictionary) => "dictionaries",
            Self::Functions => "functions",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Relations(Relation::Table) => "Tables",
            Self::Relations(Relation::View) => "Views",
            Self::Relations(Relation::MaterializedView) => "Materialized views",
            Self::Relations(Relation::Dictionary) => "Dictionaries",
            Self::Functions => "Functions",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ClickHouseObject {
    Schema(String),
    Group(String, Group),
    Relation(TableRef, Relation),
    Function(String),
    Column(TableRef, String),
    Index(TableRef, String),
    PrimaryKey(TableRef),
}

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\"\""))
}

pub(crate) fn qualified(table: &TableRef) -> String {
    format!("{}.{}", quote(&table.schema), quote(&table.name))
}

pub(crate) fn table_id(table: &TableRef) -> ObjectId {
    ClickHouseObject::Relation(table.clone(), Relation::Table).id()
}

impl ClickHouseObject {
    pub(crate) fn id(&self) -> ObjectId {
        let (tag, parts): (&str, Vec<&str>) = match self {
            Self::Schema(database) => ("schema", vec![database]),
            Self::Group(database, group) => ("group", vec![group.tag(), database]),
            Self::Relation(table, relation) => (relation.tag(), vec![&table.schema, &table.name]),
            Self::Function(name) => ("function", vec![name]),
            Self::Column(table, name) => ("column", vec![&table.schema, &table.name, name]),
            Self::Index(table, name) => ("index", vec![&table.schema, &table.name, name]),
            Self::PrimaryKey(table) => ("pk", vec![&table.schema, &table.name]),
        };
        let mut id = format!("{PREFIX}:{tag}");
        for part in parts {
            id.push(':');
            id.push_str(&escape(part));
        }
        ObjectId(id)
    }

    pub(crate) fn parse(id: &ObjectId) -> Result<Self> {
        Self::read(&id.0).ok_or_else(|| invalid("Invalid ClickHouse object identifier"))
    }

    fn read(id: &str) -> Option<Self> {
        let mut raw = id.split(':');
        if raw.next()? != PREFIX {
            return None;
        }
        let tag = raw.next()?;
        let parts = raw.map(unescape).collect::<Option<Vec<String>>>()?;
        Some(match (tag, parts.as_slice()) {
            ("schema", [database]) => Self::Schema(database.clone()),
            ("function", [name]) => Self::Function(name.clone()),
            ("group", [group, database]) => Self::Group(
                database.clone(),
                Group::ALL
                    .into_iter()
                    .find(|candidate| candidate.tag() == group)?,
            ),
            ("pk", [database, table]) => Self::PrimaryKey(TableRef::new(database, table)),
            (tag, [database, name]) => Self::Relation(
                TableRef::new(database, name),
                Relation::ALL
                    .into_iter()
                    .find(|candidate| candidate.tag() == tag)?,
            ),
            ("column", [database, table, name]) => {
                Self::Column(TableRef::new(database, table), name.clone())
            }
            ("index", [database, table, name]) => {
                Self::Index(TableRef::new(database, table), name.clone())
            }
            _ => return None,
        })
    }
}

pub(crate) fn relation(object: &ObjectId) -> Result<(TableRef, Relation)> {
    match ClickHouseObject::parse(object)? {
        ClickHouseObject::Relation(table, relation) => Ok((table, relation)),
        _ => Err(invalid("Data browsing requires a ClickHouse table or view")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_round_trip_and_reject_other_text() {
        let table = TableRef::new("a:b", "100%\"\\");
        let mut objects = vec![
            ClickHouseObject::Schema("a:b".into()),
            ClickHouseObject::Function("plus:one".into()),
            ClickHouseObject::Column(table.clone(), "c:d".into()),
            ClickHouseObject::Index(table.clone(), "i".into()),
            ClickHouseObject::PrimaryKey(table.clone()),
        ];
        objects.extend(Group::ALL.map(|group| ClickHouseObject::Group("a:b".into(), group)));
        objects.extend(
            Relation::ALL.map(|relation| ClickHouseObject::Relation(table.clone(), relation)),
        );
        for object in objects {
            assert_eq!(ClickHouseObject::parse(&object.id()).unwrap(), object);
        }
        for id in [
            "",
            "clickhouse",
            "mssql:schema:a",
            "clickhouse:table:a",
            "clickhouse:x:a:b",
        ] {
            assert!(
                ClickHouseObject::parse(&ObjectId(id.into())).is_err(),
                "{id}"
            );
        }
    }

    #[test]
    fn quoted_names_double_quotes_and_backslashes() {
        assert_eq!(
            qualified(&TableRef::new("a\"b", "c\\d")),
            "\"a\"\"b\".\"c\\\\d\""
        );
    }
}
