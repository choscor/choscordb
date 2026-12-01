use crate::session::{Guard, call};
use choscordb_driver_api::{ObjectId, ObjectKind, Result, SchemaObject};
use std::sync::Arc;

pub(crate) async fn load(
    conn: &Arc<oracle::Connection>,
    parent: Option<&ObjectId>,
) -> Result<Vec<SchemaObject>> {
    if parent.is_some() {
        return Ok(Vec::new());
    }
    let names = call(conn, Guard::NONE, |conn| {
        conn.query_as::<String>("SELECT username FROM all_users ORDER BY username", &[])?
            .collect::<oracle::Result<Vec<String>>>()
    })
    .await?;
    Ok(names
        .into_iter()
        .map(|name| SchemaObject {
            id: ObjectId(format!("schema:{name}")),
            parent: None,
            qualified_name: format!("\"{}\"", name.replace('"', "\"\"")),
            name,
            kind: ObjectKind::Schema,
            has_children: true,
            column: None,
            properties: Vec::new(),
        })
        .collect())
}
