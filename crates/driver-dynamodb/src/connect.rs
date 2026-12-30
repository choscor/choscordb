use crate::{
    signing::{Credentials, Request, sign},
    store::DynamoStore,
};
use async_trait::async_trait;
use choscordb_driver_api::{DriverError, ErrorKind, NosqlEngine, Result};
use choscordb_nosql::{
    Documents, Endpoint, HTTP_GREETING, Http, HttpReply, HttpRequest, Login, Method, Server,
    error::invalid, header,
};
use serde_json::{Value as Json, json};
use std::sync::Arc;
use time::OffsetDateTime;

const CONTENT_TYPE: &str = "application/x-amz-json-1.0";
const VERSION: &str = "DynamoDB_20120810";
pub(crate) const CONDITION: &str = "ConditionalCheckFailedException";
pub(crate) const MISSING: &str = "ResourceNotFoundException";

pub struct Dynamo {
    pub(crate) endpoint: Endpoint,
    login: Login,
}

fn hosted_region(host: &str) -> Option<&str> {
    let mut parts = host.split('.');
    let service = parts.next()?;
    let region = parts.next()?;
    let amazon = parts.next()? == "amazonaws";
    (amazon && service.starts_with("dynamodb")).then_some(region)
}

fn failure(reply: &HttpReply) -> DriverError {
    let body: Json = serde_json::from_slice(&reply.body).unwrap_or_default();
    let text = |name: &str| body.get(name).and_then(Json::as_str);
    let code = text("__type")
        .and_then(|code| code.rsplit('#').next())
        .unwrap_or_default();
    let kind = match code {
        "AccessDeniedException"
        | "ExpiredTokenException"
        | "IncompleteSignatureException"
        | "InvalidSignatureException"
        | "MissingAuthenticationTokenException"
        | "UnrecognizedClientException" => ErrorKind::Authentication,
        "ItemCollectionSizeLimitExceededException"
        | "LimitExceededException"
        | "ProvisionedThroughputExceededException"
        | "RequestLimitExceeded"
        | "ThrottlingException" => ErrorKind::ResourceLimit,
        _ => ErrorKind::Query,
    };
    let message = text("message").or_else(|| text("Message")).map_or_else(
        || format!("The server answered with HTTP status {}.", reply.status),
        str::to_owned,
    );
    DriverError::new(kind, message).with_code(code)
}

impl Dynamo {
    pub(crate) fn region(&self) -> Result<&str> {
        match self.login.database.trim() {
            "" => hosted_region(self.endpoint.host())
                .ok_or_else(|| invalid("Enter the AWS region, for example us-east-1.")),
            region => Ok(region),
        }
    }

    pub(crate) async fn call(&self, http: &mut Http, operation: &str, body: &Json) -> Result<Json> {
        let password = self
            .login
            .password
            .as_ref()
            .map(|secret| secret.expose())
            .unwrap_or_default();
        let (secret, session) = match password.split_once(':') {
            Some((secret, session)) => (secret, Some(session)),
            None => (password, None),
        };
        let body = body.to_string();
        let target = format!("{VERSION}.{operation}");
        let host = self.endpoint.authority();
        let request = Request {
            host: &host,
            region: self.region()?,
            target: &target,
            content_type: CONTENT_TYPE,
            body: body.as_bytes(),
        };
        let credentials = Credentials {
            id: self.login.user.trim(),
            secret: secret.trim(),
            session: session.map(str::trim),
        };
        let signed = sign(&request, &credentials, OffsetDateTime::now_utc())?;
        let mut headers = vec![
            (header::CONTENT_TYPE, CONTENT_TYPE.to_owned()),
            (header::HeaderName::from_static("x-amz-date"), signed.date),
            (header::HeaderName::from_static("x-amz-target"), target),
            (header::AUTHORIZATION, signed.authorization),
        ];
        if let Some(session) = credentials.session {
            headers.push((
                header::HeaderName::from_static("x-amz-security-token"),
                session.to_owned(),
            ));
        }
        let sent = HttpRequest {
            method: Method::POST,
            path: "/",
            headers: &headers,
            body: body.as_bytes(),
        };
        let reply = http.send(&self.endpoint, &sent).await?;
        if !reply.is_success() {
            let error = failure(&reply);
            let stranger = reply.denies_a_request() && error.vendor_code.as_deref() == Some("");
            return Err(if stranger {
                self.endpoint.stranger()
            } else {
                error
            });
        }
        serde_json::from_slice(&reply.body).map_err(|_| self.endpoint.unreadable())
    }
}

#[async_trait]
impl Server for Dynamo {
    const ENGINE: NosqlEngine = NosqlEngine::DynamoDb;
    const PLAIN_GREETING: &'static [u8] = HTTP_GREETING;
    type Store = DynamoStore;
    type Family = Documents;

    fn new(endpoint: Endpoint, login: Login) -> Self {
        Self { endpoint, login }
    }

    async fn connect(self: &Arc<Self>) -> Result<DynamoStore> {
        let region = self.region()?.to_owned();
        let mut http = Http::default();
        self.call(&mut http, "ListTables", &json!({ "Limit": 1 }))
            .await?;
        Ok(DynamoStore::new(self.clone(), http, region))
    }
}

#[cfg(test)]
mod tests {
    use super::hosted_region;

    #[test]
    fn the_region_comes_from_an_amazon_host_only() {
        assert_eq!(
            hosted_region("dynamodb.eu-west-1.amazonaws.com"),
            Some("eu-west-1")
        );
        assert_eq!(hosted_region("dynamodb.internal.example.com"), None);
        assert_eq!(hosted_region("127.0.0.1"), None);
    }
}
