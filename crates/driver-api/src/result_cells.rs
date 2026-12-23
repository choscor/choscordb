use crate::{ResultCellMetadata, TableRef};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct ResultCellColumn {
    pub name: String,
    pub nullable: bool,
    pub boolean: bool,
    pub enum_choices: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResultCellForeignKey {
    pub constraint: String,
    pub column: String,
    pub target: TableRef,
    pub target_column: String,
    pub available: bool,
}

pub struct ResultCellTable<'a> {
    pub table: TableRef,
    pub columns: Vec<ResultCellColumn>,
    pub foreign_keys: Vec<ResultCellForeignKey>,
    pub object: &'a dyn Fn(&TableRef) -> String,
    pub qualified: &'a dyn Fn(&TableRef) -> String,
}

impl ResultCellTable<'_> {
    pub fn cells(&self, sources: &[String]) -> Vec<ResultCellMetadata> {
        let columns: HashMap<&str, &ResultCellColumn> = self
            .columns
            .iter()
            .map(|column| (column.name.as_str(), column))
            .collect();
        let mut widths = HashMap::<&str, usize>::new();
        let mut keys = HashMap::<&str, Vec<&ResultCellForeignKey>>::new();
        for key in &self.foreign_keys {
            *widths.entry(key.constraint.as_str()).or_default() += 1;
            keys.entry(key.column.as_str()).or_default().push(key);
        }
        let mut uses = HashMap::<&str, usize>::new();
        for source in sources {
            *uses.entry(source.as_str()).or_default() += 1;
        }
        let object = (self.object)(&self.table);
        let qualified = (self.qualified)(&self.table);
        sources
            .iter()
            .map(|source| {
                let mut cell = ResultCellMetadata::default();
                let Some(column) = columns
                    .get(source.as_str())
                    .filter(|_| uses.get(source.as_str()) == Some(&1))
                else {
                    return cell;
                };
                cell.source_column = source.clone();
                cell.source_object = object.clone();
                cell.source_qualified_name = qualified.clone();
                cell.nullable = Some(column.nullable);
                cell.boolean = column.boolean;
                cell.enum_choices = column.enum_choices.clone();
                if let Some([key]) = keys.get(source.as_str()).map(Vec::as_slice)
                    && key.available
                    && widths.get(key.constraint.as_str()) == Some(&1)
                {
                    cell.fk_target_object = (self.object)(&key.target);
                    cell.fk_target_qualified_name = (self.qualified)(&key.target);
                    cell.fk_target_column = key.target_column.clone();
                }
                cell
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(constraint: &str, column: &str, target: &str) -> ResultCellForeignKey {
        ResultCellForeignKey {
            constraint: constraint.into(),
            column: column.into(),
            target: TableRef::new("s", target),
            target_column: "id".into(),
            available: true,
        }
    }

    #[test]
    fn only_a_sole_single_column_key_becomes_a_link() {
        let column = |name: &str| ResultCellColumn {
            name: name.into(),
            nullable: name != "id",
            boolean: false,
            enum_choices: Vec::new(),
        };
        let table = ResultCellTable {
            table: TableRef::new("s", "t"),
            columns: ["id", "single", "pair_a", "pair_b", "twice"]
                .map(column)
                .to_vec(),
            foreign_keys: vec![
                key("fk_single", "single", "a"),
                key("fk_pair", "pair_a", "b"),
                key("fk_pair", "pair_b", "b"),
                key("fk_one", "twice", "c"),
                key("fk_two", "twice", "d"),
            ],
            object: &|table| format!("id:{}", table.name),
            qualified: &|table| format!("{}.{}", table.schema, table.name),
        };
        let sources = ["id", "single", "pair_a", "twice", "", "missing"].map(String::from);
        let cells = table.cells(&sources);
        assert_eq!(cells[0].nullable, Some(false));
        assert_eq!(cells[0].source_qualified_name, "s.t");
        assert_eq!(cells[1].fk_target_object, "id:a");
        assert_eq!(cells[1].fk_target_column, "id");
        for index in [0, 2, 3] {
            assert!(cells[index].fk_target_object.is_empty(), "{index}");
        }
        for index in [4, 5] {
            assert_eq!(cells[index], ResultCellMetadata::default(), "{index}");
        }
        let duplicated = table.cells(&["id".into(), "id".into()]);
        assert_eq!(duplicated[0], ResultCellMetadata::default());
    }
}
