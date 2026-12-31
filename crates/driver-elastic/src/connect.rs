use crate::{
    answer::{failure, parsed},
    store::ElasticStore,
};
use async_trait::async_trait;
use choscordb_driver_api::{NosqlEngine, Result};
use choscordb_nosql::{
    Documents, Endpoint, HTTP_GREETING, Http, HttpReply, HttpRequest, Login, Method, Server,
    authorization, error::invalid, header,
};
use choscordb_sql_language::elastic_path;
use serde_json::Value as Json;
use std::sync::Arc;

const PRODUCT: &str = "x-elastic-product";
const UNNAMED: &str = "elasticsearch";
const NOT_ALLOWED: u16 = 403;

pub struct Elastic {
    pub(crate) endpoint: Endpoint,
    login: Login,
}

impl Elastic {
    pub(crate) async fn exchange(
        &self,
        http: &mut Http,
        method: Method,
        path: &str,
        body: &[u8],
    ) -> Result<HttpReply> {
        let mut headers = vec![(header::CONTENT_TYPE, "application/json".to_owned())];
        if let Some(authorization) = authorization(&self.login, "ApiKey") {
            headers.push((header::AUTHORIZATION, authorization));
        }
        let sent = HttpRequest {
            method,
            path,
            headers: &headers,
            body,
        };
        http.send(&self.endpoint, &sent).await
    }

    pub(crate) fn pattern(&self) -> String {
        match self.login.database.trim() {
            "" => "*".into(),
            pattern => pattern
                .split(',')
                .map(|part| {
                    part.split('*')
                        .map(elastic_path)
                        .collect::<Vec<_>>()
                        .join("*")
                })
                .collect::<Vec<_>>()
                .join(","),
        }
    }
}

#[async_trait]
impl Server for Elastic {
    const ENGINE: NosqlEngine = NosqlEngine::Elasticsearch;
    const PLAIN_GREETING: &'static [u8] = HTTP_GREETING;
    type Store = ElasticStore;
    type Family = Documents;

    fn new(endpoint: Endpoint, login: Login) -> Self {
        Self { endpoint, login }
    }

    async fn connect(self: &Arc<Self>) -> Result<ElasticStore> {
        let mut http = Http::default();
        let reply = self.exchange(&mut http, Method::GET, "/", b"").await?;
        let hidden = reply.status == NOT_ALLOWED;
        if reply.denies_a_request() && reply.header(PRODUCT).is_none() {
            return Err(self.endpoint.stranger());
        }
        if !hidden && !reply.is_success() {
            return Err(failure(&reply));
        }
        if reply.header(PRODUCT) != Some("Elasticsearch") {
            return Err(invalid(
                "A server answered at this address, but it is not Elasticsearch 7.14 or later.",
            ));
        }
        let cluster = if hidden {
            UNNAMED.to_owned()
        } else {
            let about: Json = parsed(&self.endpoint, &reply)?;
            about
                .get("cluster_name")
                .and_then(Json::as_str)
                .unwrap_or(UNNAMED)
                .to_owned()
        };
        Ok(ElasticStore::new(self.clone(), http, cluster))
    }
}
