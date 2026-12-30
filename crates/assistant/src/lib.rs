mod lines;
mod link;
mod rpc;
mod tools;

pub use link::{Link, RelayError, relay};
pub use rpc::{LEGACY_VERSIONS, MODERN_VERSION, serve};
pub use tools::{
    DEFAULT_ROWS, Databases, MAX_ROWS, ObjectsCall, StatementCall, ToolCall, ToolFailure,
};

pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
pub const MAX_RUNNING_CALLS: usize = 8;
