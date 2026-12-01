use choscordb_driver_api::{DriverError, ErrorKind, OracleService, Result, TlsMode, tcp_host};

pub(crate) fn connect_descriptor(
    host: &str,
    port: u16,
    service: &OracleService,
    tls: &TlsMode,
) -> Result<String> {
    let host = tcp_host(host)?;
    if host.contains(['(', ')', '=', '"', '\'']) {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Enter an Oracle host name without parentheses, equal signs or quotes",
        ));
    }
    if port == 0 {
        return Err(DriverError::new(
            ErrorKind::InvalidInput,
            "Enter an Oracle listener port",
        ));
    }
    service.validate()?;
    let (protocol, security) = match tls {
        TlsMode::Disable | TlsMode::Prefer => ("TCP", ""),
        TlsMode::Require | TlsMode::VerifyCa => ("TCPS", "(SECURITY=(SSL_SERVER_DN_MATCH=NO))"),
        TlsMode::VerifyFull => ("TCPS", "(SECURITY=(SSL_SERVER_DN_MATCH=YES))"),
    };
    let target = match service {
        OracleService::ServiceName(name) => format!("SERVICE_NAME={name}"),
        OracleService::Sid(name) => format!("SID={name}"),
    };
    Ok(format!(
        "(DESCRIPTION=(ADDRESS=(PROTOCOL={protocol})(HOST={host})(PORT={port}))(CONNECT_DATA=({target})){security})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_names_and_sids_build_distinct_descriptors() {
        assert_eq!(
            connect_descriptor(
                "db.example.com",
                1521,
                &OracleService::ServiceName("FREEPDB1".into()),
                &TlsMode::Prefer
            )
            .unwrap(),
            "(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST=db.example.com)(PORT=1521))(CONNECT_DATA=(SERVICE_NAME=FREEPDB1)))"
        );
        assert_eq!(
            connect_descriptor(
                "10.0.0.5",
                1522,
                &OracleService::Sid("ORCL".into()),
                &TlsMode::Disable
            )
            .unwrap(),
            "(DESCRIPTION=(ADDRESS=(PROTOCOL=TCP)(HOST=10.0.0.5)(PORT=1522))(CONNECT_DATA=(SID=ORCL)))"
        );
    }

    #[test]
    fn tls_modes_select_tcps_and_server_name_checks() {
        let service = OracleService::ServiceName("pdb.example".into());
        let required = connect_descriptor("h", 2484, &service, &TlsMode::Require).unwrap();
        assert!(required.contains("(PROTOCOL=TCPS)"));
        assert!(required.ends_with("(SECURITY=(SSL_SERVER_DN_MATCH=NO)))"));
        let full = connect_descriptor("h", 2484, &service, &TlsMode::VerifyFull).unwrap();
        assert!(full.ends_with("(SECURITY=(SSL_SERVER_DN_MATCH=YES)))"));
    }

    #[test]
    fn descriptor_syntax_cannot_be_injected() {
        let service = OracleService::ServiceName("FREEPDB1".into());
        for host in ["h)(PORT=1", "h=x", "", "host/path"] {
            assert_eq!(
                connect_descriptor(host, 1521, &service, &TlsMode::Disable)
                    .unwrap_err()
                    .kind,
                ErrorKind::InvalidInput,
                "{host}"
            );
        }
        for name in ["X)(SID=Y", "", "a b", ".x"] {
            assert_eq!(
                connect_descriptor(
                    "h",
                    1521,
                    &OracleService::ServiceName(name.into()),
                    &TlsMode::Disable
                )
                .unwrap_err()
                .kind,
                ErrorKind::InvalidInput,
                "{name}"
            );
        }
        assert_eq!(
            connect_descriptor("h", 0, &service, &TlsMode::Disable)
                .unwrap_err()
                .kind,
            ErrorKind::InvalidInput
        );
    }
}
