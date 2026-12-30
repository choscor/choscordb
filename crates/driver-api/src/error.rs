use serde::{Deserialize, Serialize};
pub type Result<T> = std::result::Result<T, DriverError>;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorKind {
    InvalidInput,
    Connection,
    Authentication,
    Tls,
    Query,
    Cancelled,
    Timeout,
    Disconnected,
    Unsupported,
    StaleHandle,
    ResourceLimit,
    Io,
    Internal,
    OutcomeUnknown,
}
impl ErrorKind {
    pub const ALL: [Self; 14] = [
        Self::InvalidInput,
        Self::Connection,
        Self::Authentication,
        Self::Tls,
        Self::Query,
        Self::Cancelled,
        Self::Timeout,
        Self::Disconnected,
        Self::Unsupported,
        Self::StaleHandle,
        Self::ResourceLimit,
        Self::Io,
        Self::Internal,
        Self::OutcomeUnknown,
    ];
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| format!("{kind:?}") == name)
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct DriverError {
    pub kind: ErrorKind,
    pub message: String,
    pub vendor_code: Option<String>,
    #[serde(default)]
    pub failed_statement: Option<u64>,
    #[serde(default)]
    pub saved_statements: usize,
}
impl DriverError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            vendor_code: None,
            failed_statement: None,
            saved_statements: 0,
        }
    }
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.vendor_code = Some(code.into());
        self
    }
    pub fn after_saved(mut self, product: &str, saved: usize) -> Self {
        let rest = match saved {
            0 => return self,
            1 => "the first change is saved".to_owned(),
            _ => format!("the first {saved} changes are saved"),
        };
        let end = if self.message.ends_with('.') { "" } else { "." };
        self.message.push_str(&format!(
            "{end} {product} has no transactions here, so {rest}."
        ));
        self.saved_statements = saved;
        self
    }
    pub fn at_statement(mut self, index: usize) -> Self {
        self.failed_statement = u64::try_from(index).ok();
        self
    }
}
impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Database error ({:?})", self.kind)
    }
}
impl std::fmt::Debug for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for DriverError {}
