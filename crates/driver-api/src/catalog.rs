use crate::{
    Column, DriverError, ErrorKind, MetadataPage, MetadataProperty, ObjectId, ObjectKind, Result,
    SchemaObject,
};

pub const MAX_CATALOG_OBJECTS: usize = 10_000;
pub const MAX_CATALOG_TEXT_BYTES: usize = 1024 * 1024;

pub fn escape_object_part(part: &str) -> String {
    part.replace('%', "%25").replace(':', "%3A")
}

pub fn unescape_object_part(part: &str) -> Option<String> {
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

pub fn catalog_limit() -> DriverError {
    DriverError::new(
        ErrorKind::ResourceLimit,
        "The database metadata exceeds the display limit",
    )
}

pub fn labelled_properties(
    labels: &[&str],
    values: impl IntoIterator<Item = Option<String>>,
) -> Vec<MetadataProperty> {
    labels
        .iter()
        .zip(values)
        .filter_map(|(label, value)| value.map(|value| MetadataProperty::available(label, value)))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogWindow {
    offset: u64,
    limit: u32,
}

impl CatalogWindow {
    pub fn new(offset: u64, limit: u32) -> Result<Self> {
        let invalid = |message: &str| DriverError::new(ErrorKind::InvalidInput, message);
        if limit == 0 || limit as usize > MAX_CATALOG_OBJECTS {
            return Err(invalid("Invalid metadata page size"));
        }
        if i64::try_from(offset).is_err() {
            return Err(invalid("Invalid metadata offset"));
        }
        Ok(Self { offset, limit })
    }
    pub fn skip(self) -> u64 {
        self.offset
    }
    pub fn probe(self) -> u64 {
        u64::from(self.limit) + 1
    }
    pub fn split<T>(self, mut rows: Vec<T>) -> (Vec<T>, Option<u64>) {
        let more = rows.len() > self.limit as usize;
        rows.truncate(self.limit as usize);
        (
            rows,
            more.then(|| self.offset.saturating_add(u64::from(self.limit))),
        )
    }
    pub fn slice<T>(self, items: Vec<T>) -> (Vec<T>, Option<u64>) {
        let start = usize::try_from(self.offset).unwrap_or(usize::MAX);
        let probe = self.limit as usize + 1;
        self.split(items.into_iter().skip(start).take(probe).collect())
    }
}

pub fn catalog_page(objects: Vec<SchemaObject>, next_offset: Option<u64>) -> Result<MetadataPage> {
    let bytes: usize = objects
        .iter()
        .map(|object| {
            object.id.0.len()
                + object.name.len()
                + object.qualified_name.len()
                + object
                    .column
                    .as_ref()
                    .map_or(0, |column| column.database_type.len())
                + object
                    .properties
                    .iter()
                    .map(|property| {
                        property.name.len() + property.value.len() + property.reason.len()
                    })
                    .sum::<usize>()
        })
        .sum();
    if bytes > MAX_CATALOG_TEXT_BYTES {
        return Err(catalog_limit());
    }
    Ok(MetadataPage {
        objects,
        next_offset,
    })
}

impl SchemaObject {
    pub fn node(
        id: ObjectId,
        parent: Option<&ObjectId>,
        name: impl Into<String>,
        qualified_name: impl Into<String>,
        kind: ObjectKind,
        has_children: bool,
    ) -> Self {
        Self {
            id,
            parent: parent.cloned(),
            name: name.into(),
            qualified_name: qualified_name.into(),
            kind,
            has_children,
            column: None,
            properties: Vec::new(),
        }
    }
    pub fn with_column(mut self, column: Column) -> Self {
        self.column = Some(column);
        self
    }
    pub fn with_properties(mut self, properties: Vec<MetadataProperty>) -> Self {
        self.properties = properties;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_parts_round_trip_and_reject_unknown_escapes() {
        for part in ["plain", "a:b", "100%", "%3A", "é:%25"] {
            assert_eq!(
                unescape_object_part(&escape_object_part(part)).as_deref(),
                Some(part)
            );
        }
        for part in ["", "%2", "%41", "\0"] {
            assert_eq!(unescape_object_part(part), None, "{part:?}");
        }
    }

    #[test]
    fn windows_report_the_next_offset_only_when_rows_remain() {
        let window = CatalogWindow::new(2, 2).unwrap();
        assert_eq!(window.slice(vec![0, 1, 2, 3, 4]), (vec![2, 3], Some(4)));
        assert_eq!(window.slice(vec![0, 1, 2, 3]), (vec![2, 3], None));
        assert_eq!(window.split(vec![7, 8, 9]), (vec![7, 8], Some(4)));
        assert_eq!(window.slice(vec![0]), (vec![], None));
        assert!(CatalogWindow::new(0, 0).is_err());
        assert!(CatalogWindow::new(0, 10_001).is_err());
        assert!(CatalogWindow::new(u64::MAX, 1).is_err());
    }
}
