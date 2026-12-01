use choscordb_driver_api::{DriverError, ErrorKind, ObjectId, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Tables,
    Views,
    MaterializedViews,
    Indexes,
    Sequences,
    Procedures,
    Functions,
    Packages,
}

impl Group {
    pub(crate) const ALL: [Self; 8] = [
        Self::Tables,
        Self::Views,
        Self::MaterializedViews,
        Self::Indexes,
        Self::Sequences,
        Self::Procedures,
        Self::Functions,
        Self::Packages,
    ];
    fn tag(self) -> &'static str {
        match self {
            Self::Tables => "tables",
            Self::Views => "views",
            Self::MaterializedViews => "mviews",
            Self::Indexes => "indexes",
            Self::Sequences => "sequences",
            Self::Procedures => "procedures",
            Self::Functions => "functions",
            Self::Packages => "packages",
        }
    }
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Tables => "Tables",
            Self::Views => "Views",
            Self::MaterializedViews => "Materialized views",
            Self::Indexes => "Indexes",
            Self::Sequences => "Sequences",
            Self::Procedures => "Procedures",
            Self::Functions => "Functions",
            Self::Packages => "Packages",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Relation {
    Table,
    View,
    MaterializedView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Routine {
    Procedure,
    Function,
    Package,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Primary,
    Foreign,
    Unique,
}

impl Key {
    pub(crate) fn from_constraint_type(code: &str) -> Option<Self> {
        match code {
            "P" => Some(Self::Primary),
            "R" => Some(Self::Foreign),
            "U" => Some(Self::Unique),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) owner: String,
    pub(crate) name: String,
}

impl Name {
    pub(crate) fn new(owner: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            owner: owner.into(),
            name: name.into(),
        }
    }
    pub(crate) fn qualified(&self) -> String {
        format!("{}.{}", quote(&self.owner), quote(&self.name))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OracleObject {
    Schema(String),
    Group(String, Group),
    Relation(Name, Relation),
    Sequence(Name),
    Routine(Name, Routine),
    Index(Name),
    Trigger(Name),
    Key(Name, Key),
    Column(Name, String),
}

const PREFIX: &str = "ora";

fn tag(object: &OracleObject) -> &'static str {
    match object {
        OracleObject::Schema(_) => "schema",
        OracleObject::Group(..) => "group",
        OracleObject::Relation(_, Relation::Table) => "table",
        OracleObject::Relation(_, Relation::View) => "view",
        OracleObject::Relation(_, Relation::MaterializedView) => "mview",
        OracleObject::Sequence(_) => "sequence",
        OracleObject::Routine(_, Routine::Procedure) => "procedure",
        OracleObject::Routine(_, Routine::Function) => "function",
        OracleObject::Routine(_, Routine::Package) => "package",
        OracleObject::Index(_) => "index",
        OracleObject::Trigger(_) => "trigger",
        OracleObject::Key(_, Key::Primary) => "pk",
        OracleObject::Key(_, Key::Foreign) => "fk",
        OracleObject::Key(_, Key::Unique) => "uk",
        OracleObject::Column(..) => "column",
    }
}

fn escape(part: &str) -> String {
    part.replace('%', "%25").replace(':', "%3A")
}

fn unescape(part: &str) -> Option<String> {
    let mut output = String::with_capacity(part.len());
    let mut rest = part;
    while let Some(position) = rest.find('%') {
        output.push_str(&rest[..position]);
        let tail = &rest[position..];
        let (character, after) =
            [("%25", '%'), ("%3A", ':')]
                .into_iter()
                .find_map(|(code, character)| {
                    tail.strip_prefix(code).map(|after| (character, after))
                })?;
        output.push(character);
        rest = after;
    }
    output.push_str(rest);
    (!output.is_empty() && !output.contains('\0')).then_some(output)
}

pub(crate) fn invalid() -> DriverError {
    DriverError::new(ErrorKind::InvalidInput, "Invalid Oracle object identifier")
}

impl OracleObject {
    pub(crate) fn named(&self) -> Option<&Name> {
        match self {
            Self::Relation(name, _)
            | Self::Sequence(name)
            | Self::Routine(name, _)
            | Self::Index(name)
            | Self::Trigger(name)
            | Self::Key(name, _) => Some(name),
            Self::Schema(_) | Self::Group(..) | Self::Column(..) => None,
        }
    }

    pub(crate) fn id(&self) -> ObjectId {
        let parts: Vec<&str> = match self {
            Self::Schema(owner) => vec![owner],
            Self::Group(owner, group) => vec![group.tag(), owner],
            Self::Relation(name, _)
            | Self::Sequence(name)
            | Self::Routine(name, _)
            | Self::Index(name)
            | Self::Trigger(name)
            | Self::Key(name, _) => vec![&name.owner, &name.name],
            Self::Column(table, column) => vec![&table.owner, &table.name, column],
        };
        let mut id = format!("{PREFIX}:{}", tag(self));
        for part in parts {
            id.push(':');
            id.push_str(&escape(part));
        }
        ObjectId(id)
    }

    pub(crate) fn parse(id: &ObjectId) -> Result<Self> {
        let mut raw = id.0.split(':');
        if raw.next() != Some(PREFIX) {
            return Err(invalid());
        }
        let kind = raw.next().ok_or_else(invalid)?;
        let raw: Vec<&str> = raw.collect();
        if kind == "group" {
            let [group, owner] = raw[..] else {
                return Err(invalid());
            };
            let group = Group::ALL
                .into_iter()
                .find(|candidate| candidate.tag() == group)
                .ok_or_else(invalid)?;
            return Ok(Self::Group(unescape(owner).ok_or_else(invalid)?, group));
        }
        let parts = raw
            .into_iter()
            .map(unescape)
            .collect::<Option<Vec<String>>>()
            .ok_or_else(invalid)?;
        let name = |parts: Vec<String>| {
            <[String; 2]>::try_from(parts)
                .map(|[owner, name]| Name::new(owner, name))
                .map_err(|_| invalid())
        };
        Ok(match kind {
            "schema" => {
                let [owner] = <[String; 1]>::try_from(parts).map_err(|_| invalid())?;
                Self::Schema(owner)
            }
            "column" => {
                let [owner, table, column] =
                    <[String; 3]>::try_from(parts).map_err(|_| invalid())?;
                Self::Column(Name::new(owner, table), column)
            }
            "table" => Self::Relation(name(parts)?, Relation::Table),
            "view" => Self::Relation(name(parts)?, Relation::View),
            "mview" => Self::Relation(name(parts)?, Relation::MaterializedView),
            "sequence" => Self::Sequence(name(parts)?),
            "procedure" => Self::Routine(name(parts)?, Routine::Procedure),
            "function" => Self::Routine(name(parts)?, Routine::Function),
            "package" => Self::Routine(name(parts)?, Routine::Package),
            "index" => Self::Index(name(parts)?),
            "trigger" => Self::Trigger(name(parts)?),
            "pk" => Self::Key(name(parts)?, Key::Primary),
            "fk" => Self::Key(name(parts)?, Key::Foreign),
            "uk" => Self::Key(name(parts)?, Key::Unique),
            _ => return Err(invalid()),
        })
    }
}

pub(crate) fn browse_sql(object: &ObjectId) -> Result<String> {
    match OracleObject::parse(object)? {
        OracleObject::Relation(name, _) => Ok(format!("SELECT * FROM {}", name.qualified())),
        _ => Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Data browsing requires an Oracle table or view",
        )),
    }
}

pub(crate) fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> Vec<OracleObject> {
        let name = || Name::new("APP:%1", "Odd \"name\":%3A");
        let mut objects = vec![
            OracleObject::Schema("CHOSCOR".into()),
            OracleObject::Relation(name(), Relation::Table),
            OracleObject::Relation(name(), Relation::View),
            OracleObject::Relation(name(), Relation::MaterializedView),
            OracleObject::Sequence(name()),
            OracleObject::Routine(name(), Routine::Procedure),
            OracleObject::Routine(name(), Routine::Function),
            OracleObject::Routine(name(), Routine::Package),
            OracleObject::Index(name()),
            OracleObject::Trigger(name()),
            OracleObject::Key(name(), Key::Primary),
            OracleObject::Key(name(), Key::Foreign),
            OracleObject::Key(name(), Key::Unique),
            OracleObject::Column(name(), "a:b%".into()),
        ];
        objects.extend(
            Group::ALL
                .into_iter()
                .map(|group| OracleObject::Group("A:B".into(), group)),
        );
        objects
    }

    #[test]
    fn every_object_id_round_trips_and_is_distinct() {
        let objects = samples();
        let ids: Vec<ObjectId> = objects.iter().map(OracleObject::id).collect();
        for (object, id) in objects.iter().zip(&ids) {
            assert_eq!(&OracleObject::parse(id).unwrap(), object, "{}", id.0);
        }
        let distinct: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(distinct.len(), ids.len());
        assert_eq!(
            OracleObject::Column(Name::new("S", "T"), "C:1".into())
                .id()
                .0,
            "ora:column:S:T:C%3A1"
        );
    }

    #[test]
    fn malformed_ids_are_rejected() {
        for id in [
            "",
            "ora",
            "pg:schema:1",
            "ora:schema",
            "ora:schema:",
            "ora:schema:A:B",
            "ora:table:A",
            "ora:table:A:B:C",
            "ora:column:A:B",
            "ora:group:tables",
            "ora:group:other:A",
            "ora:evil:A:B",
            "ora:table:A:B%2",
            "ora:table:A:B%41",
            "ora:table:A:\0",
        ] {
            assert!(OracleObject::parse(&ObjectId(id.into())).is_err(), "{id}");
        }
    }

    #[test]
    fn only_relations_browse_with_a_quoted_select() {
        let table = OracleObject::Relation(Name::new("APP", "a\"b"), Relation::View).id();
        assert_eq!(
            browse_sql(&table).unwrap(),
            "SELECT * FROM \"APP\".\"a\"\"b\""
        );
        let sequence = OracleObject::Sequence(Name::new("APP", "S")).id();
        assert_eq!(
            browse_sql(&sequence).unwrap_err().kind,
            ErrorKind::InvalidInput
        );
    }

    #[test]
    fn quoted_names_double_embedded_quotes() {
        assert_eq!(quote("a\"b"), "\"a\"\"b\"");
        assert_eq!(Name::new("S", "T x").qualified(), "\"S\".\"T x\"");
    }
}
