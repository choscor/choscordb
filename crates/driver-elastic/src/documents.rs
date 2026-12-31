use crate::{
    answer::hit,
    store::{ElasticStore, hits, request},
};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, DriverError, ErrorKind, MetadataProperty, Result};
use choscordb_nosql::{
    Dataset, DatasetGroup, DatasetRef, Document, DocumentBatch, DocumentStore, Index,
    KeyedDocument, Method, PageLimit,
    error::{stale, unreadable},
};
use choscordb_sql_language::{ElasticRequest, elastic_path};
use serde_json::{Value as Json, json};
use std::sync::Arc;

const STREAMS: &str = "stream";
const KEEP_ALIVE: &str = "10m";
const RESHAPING: [&str; 6] = [
    "_source",
    "aggs",
    "aggregations",
    "collapse",
    "fields",
    "stored_fields",
];

#[derive(Clone, Debug)]
pub struct Place {
    view: Arc<str>,
    after: Json,
}

fn label(name: &str) -> &'static str {
    match name {
        "attributes" => "Attributes",
        "data_stream" => "Data stream",
        "timestamp_field" => "Time field",
        "backing_indices" => "Backing indices",
        _ => "Aliases",
    }
}

fn dataset(found: &Json) -> Option<Dataset> {
    let properties = [
        "aliases",
        "attributes",
        "data_stream",
        "timestamp_field",
        "backing_indices",
    ]
    .into_iter()
    .filter_map(|part| {
        let value = match found.get(part)? {
            Json::String(text) => text.clone(),
            Json::Array(items) if !items.is_empty() => items
                .iter()
                .filter_map(Json::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            _ => return None,
        };
        Some(MetadataProperty::available(label(part), value))
    })
    .collect();
    Some(Dataset {
        name: found.get("name")?.as_str()?.to_owned(),
        properties,
    })
}

fn gone(dataset: &DatasetRef, error: DriverError) -> DriverError {
    match error.vendor_code.as_deref() {
        Some("404") => stale(&dataset.name),
        _ => error,
    }
}

fn expired(error: DriverError) -> DriverError {
    if error.vendor_code.as_deref() == Some("404") {
        return DriverError::new(
            ErrorKind::StaleHandle,
            "The server closed this list of documents because it was open for too long. Refresh the data.",
        );
    }
    error
}

fn plain(request: &ElasticRequest) -> Option<String> {
    let mut segments = request.segments();
    let index = segments.next()?;
    let single = segments.next() == Some("_search")
        && segments.next().is_none()
        && !index.starts_with('_')
        && !index.contains(['*', ',', '%', '<', ':']);
    let body: Json = match request.body.trim() {
        "" => json!({}),
        body => serde_json::from_str(body).ok()?,
    };
    let reshaped = RESHAPING
        .iter()
        .any(|part| body.get(part).is_some() || request.parameter(part).is_some())
        || ["_source_includes", "_source_excludes", "scroll"]
            .iter()
            .any(|part| request.parameter(part).is_some());
    (single && !reshaped).then(|| index.to_owned())
}

impl ElasticStore {
    async fn view(&mut self, dataset: &DatasetRef) -> Result<Arc<str>> {
        let path = format!(
            "/{}/_pit?keep_alive={KEEP_ALIVE}",
            elastic_path(&dataset.name)
        );
        let opened = self
            .ask(Method::POST, &path, &Json::Null)
            .await
            .map_err(|error| gone(dataset, error))?;
        opened
            .get("id")
            .and_then(Json::as_str)
            .map(Into::into)
            .ok_or_else(|| self.server.endpoint.unreadable())
    }
}

#[async_trait]
impl DocumentStore for ElasticStore {
    const KEY: &'static str = "_id";
    const GROUPS: &'static [DatasetGroup] = &[
        DatasetGroup {
            tag: "index",
            label: "Indices",
            view: false,
        },
        DatasetGroup {
            tag: STREAMS,
            label: "Data streams",
            view: true,
        },
    ];
    const NUMBERS: &'static [&'static str] = &["long", "unsigned_long", "double"];
    type Key = Place;

    async fn collections(
        &mut self,
        _cluster: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        let path = format!(
            "/_resolve/index/{}?expand_wildcards=open,closed",
            self.server.pattern()
        );
        let found = self.ask(Method::GET, &path, &Json::Null).await?;
        let part = if group.view {
            "data_streams"
        } else {
            "indices"
        };
        let mut datasets = found
            .get(part)
            .and_then(Json::as_array)
            .ok_or_else(|| self.server.endpoint.unreadable())?
            .iter()
            .map(|found| dataset(found).ok_or_else(|| self.server.endpoint.unreadable()))
            .collect::<Result<Vec<_>>>()?;
        datasets.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(window.slice(datasets))
    }

    async fn indexes(&mut self, _collection: &DatasetRef) -> Result<Vec<Index>> {
        Ok(Vec::new())
    }

    async fn definition(&mut self, dataset: &DatasetRef) -> Result<String> {
        let path = elastic_path(&dataset.name);
        let found = self
            .ask(Method::GET, &format!("/{path}"), &Json::Null)
            .await
            .map_err(|error| gone(dataset, error))?;
        let Json::Object(found) = found else {
            return Err(self.server.endpoint.unreadable());
        };
        let mut body = found
            .into_iter()
            .next_back()
            .map(|(_, body)| body)
            .ok_or_else(|| stale(&dataset.name))?;
        if let Some(Json::Object(settings)) = body.pointer_mut("/settings/index") {
            for assigned in [
                "creation_date",
                "provided_name",
                "routing",
                "uuid",
                "version",
            ] {
                settings.shift_remove(assigned);
            }
        }
        if let Some(body) = body.as_object_mut() {
            body.shift_remove("data_stream");
        }
        Ok(format!("PUT /{path}\n{body:#}"))
    }

    async fn documents(
        &mut self,
        dataset: &DatasetRef,
        after: Option<Place>,
        limit: PageLimit,
    ) -> Result<DocumentBatch<Place>> {
        let (mut view, after) = match after {
            Some(place) => (place.view, Some(place.after)),
            None => (self.view(dataset).await?, None),
        };
        let mut body = json!({
            "size": limit.rows + 1,
            "pit": { "id": &*view, "keep_alive": KEEP_ALIVE },
            "sort": [{ "_shard_doc": "asc" }],
            "track_total_hits": false,
        });
        if let (Some(after), Some(body)) = (after, body.as_object_mut()) {
            body.insert("search_after".into(), after);
        }
        let mut answer = self
            .ask(Method::POST, "/_search", &body)
            .await
            .map_err(expired)?;
        if let Some(renewed) = answer.get("pit_id").and_then(Json::as_str) {
            view = renewed.into();
        }
        let Some(Json::Array(mut found)) = answer.pointer_mut("/hits/hits").map(Json::take) else {
            return Err(self.server.endpoint.unreadable());
        };
        let more = found.len() > limit.rows;
        found.truncate(limit.rows);
        let documents = found
            .into_iter()
            .map(|mut found| {
                let after = found.get_mut("sort").map(Json::take);
                let document = hit(found, false);
                match (after, document) {
                    (Some(after), Some(document)) => Ok(KeyedDocument {
                        key: Place {
                            view: view.clone(),
                            after,
                        },
                        document,
                    }),
                    _ => Err(unreadable("Elasticsearch")),
                }
            })
            .collect::<Result<_>>()?;
        Ok(DocumentBatch { documents, more })
    }

    async fn finished(&mut self, last: Place) -> Result<()> {
        self.ask(Method::DELETE, "/_pit", &json!({ "id": &*last.view }))
            .await
            .map(drop)
    }

    async fn query_source(
        &mut self,
        statement: &str,
        _limit: PageLimit,
    ) -> Result<Option<(DatasetRef, Vec<Document>)>> {
        let request = request(statement)?;
        let Some(index) = plain(&request) else {
            return Ok(None);
        };
        let body: Json = serde_json::from_str(&request.body).unwrap_or(json!({}));
        let method = if request.method == "GET" {
            Method::GET
        } else {
            Method::POST
        };
        let mut answer = self.ask(method, &request.path, &body).await?;
        let actual = answer
            .pointer("/hits/hits")
            .and_then(Json::as_array)
            .is_some_and(|hits| {
                hits.iter()
                    .all(|hit| hit.get("_index").and_then(Json::as_str) == Some(&index))
            });
        if !actual {
            return Ok(None);
        }
        let documents = hits(&mut answer, false)?.unwrap_or_default();
        Ok(Some((
            DatasetRef::new(self.cluster.clone(), index),
            documents,
        )))
    }
}
