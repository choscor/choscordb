use crate::error::invalid;
use choscordb_driver_api::{
    ObjectId, ObjectKind, Result, TableRef, escape_object_part as escape,
    unescape_object_part as unescape,
};

const PREFIX: &str = "duckdb";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entity {
    Table,
    View,
    Index,
    Sequence,
    Type,
    Macro,
}

impl Entity {
    pub(crate) const ALL: [Self; 6] = [
        Self::Table,
        Self::View,
        Self::Index,
        Self::Sequence,
        Self::Type,
        Self::Macro,
    ];
    fn tag(self) -> &'static str {
        match self {
            Self::Table => "table",
            Self::View => "view",
            Self::Index => "index",
            Self::Sequence => "sequence",
            Self::Type => "type",
            Self::Macro => "macro",
        }
    }
    fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|entity| entity.tag() == tag)
    }
    pub(crate) fn group_label(self) -> &'static str {
        match self {
            Self::Table => "Tables",
            Self::View => "Views",
            Self::Index => "Indexes",
            Self::Sequence => "Sequences",
            Self::Type => "Types",
            Self::Macro => "Macros",
        }
    }
    pub(crate) fn kind(self) -> ObjectKind {
        match self {
            Self::Table => ObjectKind::Table,
            Self::View => ObjectKind::View,
            Self::Index => ObjectKind::Index,
            Self::Sequence => ObjectKind::Sequence,
            Self::Type => ObjectKind::Other,
            Self::Macro => ObjectKind::Function,
        }
    }
    pub(crate) fn is_relation(self) -> bool {
        matches!(self, Self::Table | Self::View)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Member {
    Column,
    PrimaryKey,
    ForeignKey,
    UniqueKey,
    Check,
    Trigger,
}

impl Member {
    const ALL: [Self; 6] = [
        Self::Column,
        Self::PrimaryKey,
        Self::ForeignKey,
        Self::UniqueKey,
        Self::Check,
        Self::Trigger,
    ];
    fn tag(self) -> &'static str {
        match self {
            Self::Column => "column",
            Self::PrimaryKey => "pk",
            Self::ForeignKey => "fk",
            Self::UniqueKey => "uk",
            Self::Check => "check",
            Self::Trigger => "trigger",
        }
    }
    pub(crate) fn kind(self) -> ObjectKind {
        match self {
            Self::Column => ObjectKind::Column,
            Self::PrimaryKey => ObjectKind::PrimaryKey,
            Self::ForeignKey => ObjectKind::ForeignKey,
            Self::UniqueKey => ObjectKind::UniqueKey,
            Self::Check => ObjectKind::Other,
            Self::Trigger => ObjectKind::Trigger,
        }
    }
    pub(crate) fn from_constraint(constraint_type: &str) -> Option<Self> {
        match constraint_type {
            "PRIMARY KEY" => Some(Self::PrimaryKey),
            "FOREIGN KEY" => Some(Self::ForeignKey),
            "UNIQUE" => Some(Self::UniqueKey),
            "CHECK" => Some(Self::Check),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DuckDbObject {
    Schema(String),
    Group(String, Entity),
    Entity(Entity, TableRef),
    Member(Member, TableRef, String),
}

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

pub(crate) fn qualified(name: &TableRef) -> String {
    format!("{}.{}", quote(&name.schema), quote(&name.name))
}

pub(crate) fn table_id(table: &TableRef) -> ObjectId {
    DuckDbObject::Entity(Entity::Table, table.clone()).id()
}

impl DuckDbObject {
    pub(crate) fn id(&self) -> ObjectId {
        let (tag, parts): (String, Vec<&str>) = match self {
            Self::Schema(schema) => ("schema".into(), vec![schema]),
            Self::Group(schema, entity) => (format!("group-{}", entity.tag()), vec![schema]),
            Self::Entity(entity, name) => (entity.tag().into(), vec![&name.schema, &name.name]),
            Self::Member(member, table, name) => {
                (member.tag().into(), vec![&table.schema, &table.name, name])
            }
        };
        let mut id = format!("{PREFIX}:{tag}");
        for part in parts {
            id.push(':');
            id.push_str(&escape(part));
        }
        ObjectId(id)
    }

    pub(crate) fn parse(id: &ObjectId) -> Result<Self> {
        Self::read(&id.0).ok_or_else(|| invalid("Invalid DuckDB object identifier"))
    }

    fn read(id: &str) -> Option<Self> {
        let mut raw = id.split(':');
        if raw.next()? != PREFIX {
            return None;
        }
        let tag = raw.next()?;
        let parts = raw.map(unescape).collect::<Option<Vec<String>>>()?;
        match parts.as_slice() {
            [schema] => match tag.strip_prefix("group-") {
                Some(entity) => Some(Self::Group(schema.clone(), Entity::from_tag(entity)?)),
                None => (tag == "schema").then(|| Self::Schema(schema.clone())),
            },
            [schema, name] => Some(Self::Entity(
                Entity::from_tag(tag)?,
                TableRef::new(schema, name),
            )),
            [schema, table, name] => Some(Self::Member(
                Member::ALL.into_iter().find(|member| member.tag() == tag)?,
                TableRef::new(schema, table),
                name.clone(),
            )),
            _ => None,
        }
    }
}

pub(crate) fn relation(object: &ObjectId) -> Result<TableRef> {
    match DuckDbObject::parse(object)? {
        DuckDbObject::Entity(entity, name) if entity.is_relation() => Ok(name),
        _ => Err(invalid("Data browsing requires a DuckDB table or view")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_survive_a_round_trip() {
        let name = TableRef::new("a:b", "we\"ird%name");
        let mut objects = vec![DuckDbObject::Schema("a:b".into())];
        for entity in Entity::ALL {
            objects.push(DuckDbObject::Group("s".into(), entity));
            objects.push(DuckDbObject::Entity(entity, name.clone()));
        }
        for member in Member::ALL {
            objects.push(DuckDbObject::Member(member, name.clone(), "x:y".into()));
        }
        for object in objects {
            assert_eq!(DuckDbObject::parse(&object.id()).unwrap(), object);
        }
        for text in [
            "",
            "duckdb",
            "duckdb:table:a",
            "mssql:schema:a",
            "duckdb:x:a:b",
        ] {
            assert!(
                DuckDbObject::parse(&ObjectId(text.into())).is_err(),
                "{text}"
            );
        }
    }
}
