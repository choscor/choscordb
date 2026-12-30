use choscordb_driver_api::CancelSignal;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

pub const DEFAULT_ROWS: u32 = 100;
pub const MAX_ROWS: u32 = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ToolFailure(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectsCall {
    pub connection: String,
    pub parent: Option<String>,
    pub cursor: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatementCall {
    pub connection: String,
    pub sql: String,
    #[serde(default = "default_rows")]
    pub max_rows: u32,
}

fn default_rows() -> u32 {
    DEFAULT_ROWS
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolCall {
    ListConnections,
    ListObjects(ObjectsCall),
    RunQuery(StatementCall),
    RunChange(StatementCall),
}

#[async_trait::async_trait]
pub trait Databases: Send + Sync + 'static {
    async fn call(&self, call: ToolCall, stop: Arc<CancelSignal>) -> Result<Value, ToolFailure>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArguments {}

pub(crate) enum CallProblem {
    UnknownTool,
    Arguments(String),
}

fn parsed<T: serde::de::DeserializeOwned>(arguments: Value) -> Result<T, CallProblem> {
    serde_json::from_value(arguments)
        .map_err(|error| CallProblem::Arguments(format!("The arguments are not valid: {error}.")))
}

fn statement(arguments: Value) -> Result<StatementCall, CallProblem> {
    let call: StatementCall = parsed(arguments)?;
    if !(1..=MAX_ROWS).contains(&call.max_rows) {
        return Err(CallProblem::Arguments(format!(
            "max_rows must be between 1 and {MAX_ROWS}."
        )));
    }
    Ok(call)
}

pub(crate) fn parse(name: &str, arguments: Value) -> Result<ToolCall, CallProblem> {
    match name {
        "list_connections" => parsed::<NoArguments>(arguments).map(|_| ToolCall::ListConnections),
        "list_objects" => parsed(arguments).map(ToolCall::ListObjects),
        "run_query" => statement(arguments).map(ToolCall::RunQuery),
        "run_change" => statement(arguments).map(ToolCall::RunChange),
        _ => Err(CallProblem::UnknownTool),
    }
}

fn tool(name: &str, title: &str, description: &str, reads: bool, input: Value) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": input,
        "annotations": {
            "readOnlyHint": reads,
            "destructiveHint": !reads,
            "idempotentHint": reads,
            "openWorldHint": false,
        },
    })
}

fn statement_schema(sql: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "connection": {"type": "string", "description": "The id from list_connections."},
            "sql": {"type": "string", "description": sql},
            "max_rows": {
                "type": "integer", "minimum": 1, "maximum": MAX_ROWS, "default": DEFAULT_ROWS,
                "description": "The most rows to return.",
            },
        },
        "required": ["connection", "sql"],
        "additionalProperties": false,
    })
}

pub(crate) fn definitions() -> Value {
    json!([
        tool(
            "list_connections",
            "List database connections",
            "Lists the database connections that the person shares with assistants, with the database type and what is allowed on each one.",
            true,
            json!({"type": "object", "properties": {}, "additionalProperties": false}),
        ),
        tool(
            "list_objects",
            "List database objects",
            "Lists schemas, tables, views and columns. Leave out parent for the top level. To open an object, pass its id as parent. To read more, pass next_cursor as cursor.",
            true,
            json!({
                "type": "object",
                "properties": {
                    "connection": {"type": "string", "description": "The id from list_connections."},
                    "parent": {"type": "string", "description": "The id of an object from an earlier list_objects result."},
                    "cursor": {"type": "integer", "minimum": 0, "description": "The next_cursor from the previous page."},
                },
                "required": ["connection"],
                "additionalProperties": false,
            }),
        ),
        tool(
            "run_query",
            "Read data",
            "Runs one SQL statement that only reads. It runs on its own read-only connection. The person can be asked first.",
            true,
            statement_schema("One SQL statement that only reads data."),
        ),
        tool(
            "run_change",
            "Change data",
            "Runs one SQL statement that changes data or the schema. The person sees the full statement in ChoscorDB and must approve it. It is saved when it completes and cannot be rolled back.",
            false,
            statement_schema("One SQL statement. The person must approve it."),
        ),
    ])
}
