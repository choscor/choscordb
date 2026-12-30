use crate::{error::invalid, store::DatasetGroup};
use choscordb_driver_api::{
    MetadataProperty, ObjectId, Result, escape_object_part as escape,
    unescape_object_part as unescape,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatasetRef {
    pub namespace: String,
    pub name: String,
}

impl DatasetRef {
    pub fn new(namespace: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            namespace: namespace.into(),
            name: name.into(),
        }
    }
    pub fn qualified(&self) -> String {
        format!("{}.{}", quote(&self.namespace), quote(&self.name))
    }
}

#[derive(Clone, Debug)]
pub struct Dataset {
    pub name: String,
    pub properties: Vec<MetadataProperty>,
}

pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StoreObject {
    Namespace(String),
    Group(String, DatasetGroup),
    Dataset(DatasetRef, DatasetGroup),
    Field(DatasetRef, String),
    Index(DatasetRef, String),
}

impl StoreObject {
    pub(crate) fn id(&self, engine: &str) -> ObjectId {
        let (tag, parts): (&str, Vec<&str>) = match self {
            Self::Namespace(name) => ("schema", vec![name]),
            Self::Group(name, group) => ("group", vec![group.tag, name]),
            Self::Dataset(dataset, group) => (group.tag, vec![&dataset.namespace, &dataset.name]),
            Self::Field(dataset, name) => ("field", vec![&dataset.namespace, &dataset.name, name]),
            Self::Index(dataset, name) => ("index", vec![&dataset.namespace, &dataset.name, name]),
        };
        let mut id = format!("{engine}:{tag}");
        for part in parts {
            id.push(':');
            id.push_str(&escape(part));
        }
        ObjectId(id)
    }

    pub(crate) fn parse(id: &ObjectId, engine: &str, groups: &[DatasetGroup]) -> Result<Self> {
        Self::read(&id.0, engine, groups)
            .ok_or_else(|| invalid("The object identifier is not valid."))
    }

    fn read(id: &str, engine: &str, groups: &[DatasetGroup]) -> Option<Self> {
        let mut raw = id.split(':');
        if raw.next()? != engine {
            return None;
        }
        let tag = raw.next()?;
        let parts = raw.map(unescape).collect::<Option<Vec<String>>>()?;
        let group = |tag: &str| groups.iter().find(|group| group.tag == tag).copied();
        Some(match (tag, parts.as_slice()) {
            ("schema", [name]) => Self::Namespace(name.clone()),
            ("group", [tag, name]) => Self::Group(name.clone(), group(tag)?),
            ("field", [namespace, dataset, name]) => {
                Self::Field(DatasetRef::new(namespace, dataset), name.clone())
            }
            ("index", [namespace, dataset, name]) => {
                Self::Index(DatasetRef::new(namespace, dataset), name.clone())
            }
            (tag, [namespace, name]) => {
                Self::Dataset(DatasetRef::new(namespace, name), group(tag)?)
            }
            _ => return None,
        })
    }

    pub(crate) fn dataset(
        id: &ObjectId,
        engine: &str,
        groups: &[DatasetGroup],
    ) -> Result<(DatasetRef, DatasetGroup)> {
        match Self::parse(id, engine, groups)? {
            Self::Dataset(dataset, group) => Ok((dataset, group)),
            _ => Err(invalid("This object has no data to show.")),
        }
    }
}
