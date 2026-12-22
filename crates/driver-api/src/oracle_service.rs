use crate::{DriverError, ErrorKind, Result, TlsMode};
use serde::{Deserialize, Serialize};

pub const MAX_ORACLE_SERVICE_BYTES: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OracleService {
    ServiceName(String),
    Sid(String),
}

impl OracleService {
    pub fn from_parts(connect_by: &str, name: String) -> Result<Self> {
        let service = match connect_by {
            "service_name" => Self::ServiceName(name),
            "sid" => Self::Sid(name),
            _ => {
                return Err(DriverError::new(
                    ErrorKind::InvalidInput,
                    "Choose to connect by Oracle service name or by SID",
                ));
            }
        };
        service.validate()?;
        Ok(service)
    }
    pub fn validate_tls_route(mode: &TlsMode, forwarded: bool) -> Result<()> {
        if *mode == TlsMode::VerifyFull && forwarded {
            return Err(DriverError::new(
                ErrorKind::Unsupported,
                "Oracle Client cannot check the host name through an SSH tunnel or a proxy. Choose the Verify CA mode.",
            ));
        }
        Ok(())
    }
    pub fn connect_by(&self) -> &'static str {
        match self {
            Self::ServiceName(_) => "service_name",
            Self::Sid(_) => "sid",
        }
    }
    pub fn name(&self) -> &str {
        match self {
            Self::ServiceName(name) | Self::Sid(name) => name,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let name = self.name();
        let valid = !name.is_empty()
            && name.len() <= MAX_ORACLE_SERVICE_BYTES
            && !name.starts_with(['.', '-'])
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_.$#-".contains(c));
        if valid {
            Ok(())
        } else {
            Err(DriverError::new(
                ErrorKind::InvalidInput,
                match self {
                    Self::ServiceName(_) => {
                        "Enter an Oracle service name of letters, digits and _ . $ # -"
                    }
                    Self::Sid(_) => "Enter an Oracle SID of letters, digits and _ . $ # -",
                },
            ))
        }
    }
}
