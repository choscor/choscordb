use crate::error::invalid;
use choscordb_driver_api::{
    ObjectId, Result, TableRef, escape_object_part as escape, unescape_object_part as unescape,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Tables,
    Views,
    Indexes,
    Sequences,
    Procedures,
    Functions,
}

impl Group {
    pub(crate) const ALL: [Self; 6] = [
        Self::Tables,
        Self::Views,
        Self::Indexes,
        Self::Sequences,
        Self::Procedures,
        Self::Functions,
    ];
    fn tag(self) -> &'static str {
        match self {
            Self::Tables => "tables",
            Self::Views => "views",
            Self::Indexes => "indexes",
            Self::Sequences => "sequences",
            Self::Procedures => "procedures",
            Self::Functions => "functions",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Tables => "Tables",
            Self::Views => "Views",
            Self::Indexes => "Indexes",
            Self::Sequences => "Sequences",
            Self::Procedures => "Procedures",
            Self::Functions => "Functions",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relation {
    Table,
    View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Module {
    Procedure,
    Function,
    Trigger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Primary,
    Foreign,
    Unique,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SqlServerObject {
    Schema(String),
    Group(String, Group),
    Relation(TableRef, Relation),
    Sequence(TableRef),
    Module(TableRef, Module),
    Key(TableRef, Key),
    Index(TableRef, String),
    Column(TableRef, String),
}

const PREFIX: &str = "mssql";

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(crate) fn qualified(table: &TableRef) -> String {
    format!("{}.{}", quote(&table.schema), quote(&table.name))
}

pub(crate) fn table_id(table: &TableRef) -> ObjectId {
    SqlServerObject::Relation(table.clone(), Relation::Table).id()
}

impl SqlServerObject {
    fn tag(&self) -> &'static str {
        match self {
            Self::Schema(_) => "schema",
            Self::Group(..) => "group",
            Self::Relation(_, Relation::Table) => "table",
            Self::Relation(_, Relation::View) => "view",
            Self::Sequence(_) => "sequence",
            Self::Module(_, Module::Procedure) => "procedure",
            Self::Module(_, Module::Function) => "function",
            Self::Module(_, Module::Trigger) => "trigger",
            Self::Key(_, Key::Primary) => "pk",
            Self::Key(_, Key::Foreign) => "fk",
            Self::Key(_, Key::Unique) => "uk",
            Self::Index(..) => "index",
            Self::Column(..) => "column",
        }
    }

    pub(crate) fn id(&self) -> ObjectId {
        let parts: Vec<&str> = match self {
            Self::Schema(schema) => vec![schema],
            Self::Group(schema, group) => vec![group.tag(), schema],
            Self::Relation(name, _)
            | Self::Sequence(name)
            | Self::Module(name, _)
            | Self::Key(name, _) => vec![&name.schema, &name.name],
            Self::Index(table, name) | Self::Column(table, name) => {
                vec![&table.schema, &table.name, name]
            }
        };
        let mut id = format!("{PREFIX}:{}", self.tag());
        for part in parts {
            id.push(':');
            id.push_str(&escape(part));
        }
        ObjectId(id)
    }

    pub(crate) fn parse(id: &ObjectId) -> Result<Self> {
        Self::read(&id.0).ok_or_else(|| invalid("Invalid SQL Server object identifier"))
    }

    fn read(id: &str) -> Option<Self> {
        let mut raw = id.split(':');
        if raw.next()? != PREFIX {
            return None;
        }
        let tag = raw.next()?;
        let parts = raw.map(unescape).collect::<Option<Vec<String>>>()?;
        Some(match (tag, parts.as_slice()) {
            ("schema", [schema]) => Self::Schema(schema.clone()),
            ("group", [group, schema]) => Self::Group(
                schema.clone(),
                Group::ALL
                    .into_iter()
                    .find(|candidate| candidate.tag() == group)?,
            ),
            ("index", [schema, table, name]) => {
                Self::Index(TableRef::new(schema, table), name.clone())
            }
            ("column", [schema, table, name]) => {
                Self::Column(TableRef::new(schema, table), name.clone())
            }
            (tag, [schema, name]) => {
                let name = TableRef::new(schema, name);
                match tag {
                    "table" => Self::Relation(name, Relation::Table),
                    "view" => Self::Relation(name, Relation::View),
                    "sequence" => Self::Sequence(name),
                    "procedure" => Self::Module(name, Module::Procedure),
                    "function" => Self::Module(name, Module::Function),
                    "trigger" => Self::Module(name, Module::Trigger),
                    "pk" => Self::Key(name, Key::Primary),
                    "fk" => Self::Key(name, Key::Foreign),
                    "uk" => Self::Key(name, Key::Unique),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }
}

pub(crate) fn relation(object: &ObjectId) -> Result<TableRef> {
    match SqlServerObject::parse(object)? {
        SqlServerObject::Relation(name, _) => Ok(name),
        _ => Err(invalid("Data browsing requires a SQL Server table or view")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_object_id_round_trips_and_is_distinct() {
        let name = || TableRef::new("app:%1", "Odd \"name\":%3A");
        let mut objects = vec![
            SqlServerObject::Schema("dbo".into()),
            SqlServerObject::Relation(name(), Relation::Table),
            SqlServerObject::Relation(name(), Relation::View),
            SqlServerObject::Sequence(name()),
            SqlServerObject::Module(name(), Module::Procedure),
            SqlServerObject::Module(name(), Module::Function),
            SqlServerObject::Module(name(), Module::Trigger),
            SqlServerObject::Key(name(), Key::Primary),
            SqlServerObject::Key(name(), Key::Foreign),
            SqlServerObject::Key(name(), Key::Unique),
            SqlServerObject::Index(name(), "a:b%".into()),
            SqlServerObject::Column(name(), "a:b%".into()),
        ];
        objects.extend(
            Group::ALL
                .into_iter()
                .map(|group| SqlServerObject::Group("a:b".into(), group)),
        );
        let ids: std::collections::HashSet<ObjectId> = objects
            .iter()
            .map(|object| {
                let id = object.id();
                assert_eq!(&SqlServerObject::parse(&id).unwrap(), object, "{}", id.0);
                id
            })
            .collect();
        assert_eq!(ids.len(), objects.len());
    }

    #[test]
    fn malformed_ids_are_rejected() {
        for id in [
            "",
            "mssql",
            "ora:schema:dbo",
            "mssql:schema",
            "mssql:schema:",
            "mssql:schema:a:b",
            "mssql:table:a",
            "mssql:table:a:b:c",
            "mssql:column:a:b",
            "mssql:group:other:a",
            "mssql:evil:a:b",
            "mssql:table:a:b%2",
        ] {
            assert!(
                SqlServerObject::parse(&ObjectId(id.into())).is_err(),
                "{id}"
            );
        }
    }
}
