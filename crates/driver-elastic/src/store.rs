use crate::{
    answer::{
        affected, aggregation, column, document, failure, hit, parsed, partial_failure, table,
    },
    connect::Elastic,
    transfer::Reading,
};
use async_trait::async_trait;
use choscordb_driver_api::{DatabaseList, DriverError, Result, Value};
use choscordb_nosql::{
    Document, DocumentRows, Http, HttpReply, Method, Output, Store,
    error::{invalid, unreadable},
};
use choscordb_sql_language::{ElasticRequest, parse_elastic};
use serde_json::{Value as Json, json};
use std::sync::Arc;

pub struct ElasticStore {
    pub(crate) server: Arc<Elastic>,
    http: Http,
    pub(crate) cluster: String,
    pub(crate) reading: Option<Reading>,
}

fn method(request: &ElasticRequest) -> Result<Method> {
    Method::from_bytes(request.method.as_bytes())
        .map_err(|_| invalid("The request method is not valid."))
}

pub(crate) fn hits(answer: &mut Json, index: bool) -> Result<Option<Vec<Document>>> {
    let Some(Json::Array(found)) = answer.pointer_mut("/hits/hits").map(Json::take) else {
        return Ok(None);
    };
    found
        .into_iter()
        .map(|found| hit(found, index).ok_or_else(|| unreadable("Elasticsearch")))
        .collect::<Result<_>>()
        .map(Some)
}

fn several(request: &ElasticRequest) -> bool {
    let index = request.segments().next().unwrap_or_default();
    index.starts_with('_') || index.contains(['*', ','])
}

async fn show(documents: Vec<Document>, output: &mut Output) -> Result<()> {
    DocumentRows::new::<ElasticStore>()
        .push(documents, false, output)
        .await
}

impl ElasticStore {
    pub(crate) fn new(server: Arc<Elastic>, http: Http, cluster: String) -> Self {
        Self {
            server,
            http,
            cluster,
            reading: None,
        }
    }

    pub(crate) async fn send(
        &mut self,
        method: Method,
        path: &str,
        body: &[u8],
    ) -> Result<HttpReply> {
        let reply = self
            .server
            .exchange(&mut self.http, method, path, body)
            .await?;
        if reply.is_success() {
            Ok(reply)
        } else {
            Err(failure(&reply))
        }
    }

    pub(crate) async fn ask(&mut self, method: Method, path: &str, body: &Json) -> Result<Json> {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let reply = self.send(method, path, body.as_bytes()).await?;
        parsed(&self.server.endpoint, &reply)
    }

    async fn request(&mut self, request: &ElasticRequest) -> Result<HttpReply> {
        let mut body = request.body.clone();
        if !body.is_empty() {
            body.push('\n');
        }
        self.send(method(request)?, &request.path, body.as_bytes())
            .await
    }

    async fn scroll(&mut self, request: &ElasticRequest, output: &mut Output) -> Result<()> {
        let keep = request.parameter("scroll").unwrap_or_default().to_owned();
        let index = several(request);
        let reply = self.request(request).await?;
        let mut answer: Json = parsed(&self.server.endpoint, &reply)?;
        let mut rows = DocumentRows::new::<Self>();
        loop {
            let scroll = answer.get("_scroll_id").cloned().unwrap_or_default();
            let found = hits(&mut answer, index)?.unwrap_or_default();
            let more = !found.is_empty() && !scroll.is_null();
            rows.push(found, more, output).await?;
            if !more {
                if !scroll.is_null() {
                    let ended = json!({ "scroll_id": scroll });
                    self.ask(Method::DELETE, "/_search/scroll", &ended).await?;
                }
                return Ok(());
            }
            let next = json!({ "scroll": keep, "scroll_id": scroll });
            answer = self.ask(Method::POST, "/_search/scroll", &next).await?;
        }
    }

    async fn search(
        &mut self,
        mut answer: Json,
        index: bool,
        output: &mut Output,
    ) -> Result<Option<Json>> {
        let Some(found) = hits(&mut answer, index)? else {
            return Ok(Some(answer));
        };
        let groups = answer.get_mut("aggregations").map(Json::take);
        if !found.is_empty() || groups.is_none() {
            show(found, output).await?;
        }
        if let Some(Json::Object(groups)) = groups {
            for (name, group) in groups {
                show(aggregation(&name, group), output).await?;
            }
        }
        if answer.get("timed_out").and_then(Json::as_bool) == Some(true) {
            output.warn("The search timed out. The result has only the documents found so far.")?;
        }
        let failed = answer.pointer("/_shards/failed").and_then(Json::as_u64);
        if let Some(failed) = failed.filter(|failed| *failed > 0) {
            output.warn(format!(
                "{failed} shards failed. The result has only the documents of the other shards."
            ))?;
        }
        Ok(None)
    }

    async fn show(
        &mut self,
        request: &ElasticRequest,
        reply: HttpReply,
        output: &mut Output,
    ) -> Result<()> {
        let Ok(mut answer) = serde_json::from_slice::<Json>(&reply.body) else {
            let lines = String::from_utf8_lossy(&reply.body);
            let rows = lines
                .lines()
                .map(|line| vec![Value::Text(line.into())])
                .collect();
            return output.table(vec![column("response", "text")], rows).await;
        };
        if let Some(failed) = partial_failure(&answer) {
            return Err(failed);
        }
        let changed = affected(&answer);
        if let Some((columns, rows)) = table(&mut answer) {
            output.table(columns, rows).await?;
            if answer.get("cursor").is_some() {
                output.warn("The server has more rows. Set a larger fetch_size or add LIMIT.")?;
            }
            return Ok(());
        }
        match self.search(answer, several(request), output).await? {
            None => Ok(()),
            Some(Json::Array(items)) => {
                let documents = items.into_iter().map(|item| match item {
                    Json::Object(fields) => document(fields),
                    other => document([("value".to_owned(), other)].into_iter().collect()),
                });
                show(documents.collect(), output).await
            }
            Some(Json::Object(fields)) => {
                show(vec![document(fields)], output).await?;
                changed.map_or(Ok(()), |changed| output.affected(changed))
            }
            Some(other) => {
                show(
                    vec![document(
                        [("value".to_owned(), other)].into_iter().collect(),
                    )],
                    output,
                )
                .await
            }
        }
    }
}

pub(crate) fn request(statement: &str) -> Result<ElasticRequest> {
    parse_elastic(statement).map_err(invalid)
}

#[async_trait]
impl Store for ElasticStore {
    fn is_lost(&self) -> bool {
        self.http.is_lost()
    }

    async fn stop(&mut self) -> Result<()> {
        self.http.stop();
        self.ping().await
    }

    async fn ping(&mut self) -> Result<()> {
        self.server
            .exchange(&mut self.http, Method::HEAD, "/", b"")
            .await
            .map(drop)
    }

    async fn databases(&mut self) -> Result<DatabaseList> {
        choscordb_driver_api::named_database_list(vec![self.cluster.clone()], self.cluster.clone())
    }

    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()> {
        let request = request(statement)?;
        if request.endpoint() == "_search" && request.parameter("scroll").is_some() {
            return self.scroll(&request, output).await;
        }
        let reply = self.request(&request).await?;
        self.show(&request, reply, output).await
    }

    async fn write(&mut self, statement: &str) -> Result<u64> {
        let request = request(statement)?;
        let reply = match self.request(&request).await {
            Err(error) if error.vendor_code.as_deref() == Some("404") => return Ok(0),
            other => other?,
        };
        let answer: Json = parsed(&self.server.endpoint, &reply)?;
        affected(&answer).ok_or_else(|| -> DriverError { self.server.endpoint.unreadable() })
    }
}
