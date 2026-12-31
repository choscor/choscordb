use crate::store::ElasticStore;
use async_trait::async_trait;
use choscordb_driver_api::{ErrorKind, Result};
use choscordb_nosql::{
    DatasetRef, Method, PartName, Patience, Records, Stored, StoredPart, Transfer, damaged,
    error::{stale, unreadable},
};
use choscordb_sql_language::elastic_path;
use serde::Deserialize;
use serde_json::{Map, Value as Json, json, value::RawValue};

const INDEX: &str = "index";
const NAME: &str = "Elasticsearch";
const KEEP_ALIVE: &str = "10m";
const DOCUMENTS: usize = 500;
const REQUEST_BYTES: usize = 8 * 1024 * 1024;
const ASSIGNED: [&str; 8] = [
    "creation_date",
    "history",
    "provided_name",
    "resize",
    "routing",
    "uuid",
    "verified_before_close",
    "version",
];
const LATER: [&str; 4] = ["blocks", "default_pipeline", "final_pipeline", "lifecycle"];
const SYSTEM: &str = "system";
const SLOW_WRITES: &str = "Elasticsearch did not accept all documents in time.";

#[derive(Deserialize)]
struct Found<'a> {
    #[serde(borrow)]
    pit_id: Option<&'a RawValue>,
    hits: Hits<'a>,
}

#[derive(Deserialize)]
struct Hits<'a> {
    #[serde(borrow)]
    hits: Vec<Hit<'a>>,
}

#[derive(Deserialize)]
struct Hit<'a> {
    #[serde(borrow, rename = "_id")]
    id: &'a RawValue,
    #[serde(borrow, rename = "_routing")]
    routing: Option<&'a RawValue>,
    #[serde(borrow, rename = "_source")]
    source: Option<&'a RawValue>,
    #[serde(borrow)]
    sort: Option<&'a RawValue>,
}

const WITHOUT_VECTORS: &str = "exclude_vectors";

#[derive(Clone)]
pub(crate) struct Reading {
    view: String,
    size: usize,
    whole_vectors: bool,
}

struct Structure {
    create: Json,
    finish: Map<String, Json>,
    aliases: Map<String, Json>,
}

fn structure(mut body: Json) -> Structure {
    let mut finish = Map::new();
    if let Some(Json::Object(settings)) = body.pointer_mut("/settings/index") {
        for name in ASSIGNED {
            settings.shift_remove(name);
        }
        for name in LATER {
            if let Some(value) = settings.shift_remove(name) {
                finish.insert(name.to_owned(), value);
            }
        }
    }
    let mut take = |name: &str| body.get_mut(name).map(Json::take).unwrap_or_default();
    let aliases = match take("aliases") {
        Json::Object(aliases) => aliases,
        _ => Map::new(),
    };
    Structure {
        create: json!({ "settings": take("settings"), "mappings": take("mappings") }),
        finish,
        aliases,
    }
}

fn unreadable_source(body: &Json) -> Option<&'static str> {
    let source = body.pointer("/mappings/_source");
    let part = |name: &str| source.and_then(|source| source.get(name));
    let filtered = ["includes", "excludes"].iter().any(|name| {
        part(name)
            .and_then(Json::as_array)
            .is_some_and(|names| !names.is_empty())
    });
    let setting = |name: &str| {
        body.pointer("/settings/index")
            .and_then(|all| all.get(name))
    };
    let time_series = setting("mode").and_then(Json::as_str) == Some("time_series");
    if part("enabled") == Some(&Json::Bool(false)) || filtered {
        Some("it does not keep the whole source of its documents")
    } else if time_series {
        Some("it is a time series index")
    } else {
        None
    }
}

fn named<'a>(found: &'a Json, name: &str) -> impl Iterator<Item = &'a Json> {
    found
        .get(name)
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
}

fn has_attribute(index: &Json, attribute: &str) -> bool {
    named(index, "attributes").any(|found| found == attribute)
}

fn alias_actions(index: &str, aliases: Map<String, Json>) -> Json {
    let actions: Vec<_> = aliases
        .into_iter()
        .map(|(alias, mut rules)| {
            if let Some(rules) = rules.as_object_mut() {
                rules.insert("index".into(), index.into());
                rules.insert("alias".into(), alias.into());
            }
            json!({ "add": rules })
        })
        .collect();
    json!({ "actions": actions })
}

fn lines(hits: &[Hit<'_>]) -> Option<String> {
    let mut lines = String::new();
    for hit in hits {
        let routing = hit
            .routing
            .map_or(String::new(), |routing| format!(",\"routing\":{routing}"));
        lines.push_str(&format!(
            "{{\"create\":{{\"_id\":{}{routing}}}}}\n{}\n",
            hit.id,
            hit.source?.get().replace(['\n', '\r'], " ")
        ));
    }
    Some(lines)
}

fn refused(answer: &Json, sent: &[(&str, &str)]) -> Result<Vec<usize>> {
    let items = answer
        .get("items")
        .and_then(Json::as_array)
        .filter(|items| items.len() == sent.len())
        .ok_or_else(|| unreadable(NAME))?;
    let mut busy = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let item = item.get("create").ok_or_else(|| unreadable(NAME))?;
        match item.get("status").and_then(Json::as_u64) {
            Some(200..300) => {}
            Some(429) => busy.push(index),
            _ => {
                let id = item.get("_id").and_then(Json::as_str).unwrap_or_default();
                let reason = item
                    .pointer("/error/reason")
                    .and_then(Json::as_str)
                    .unwrap_or("The server gave no reason.");
                return Err(choscordb_driver_api::DriverError::new(
                    ErrorKind::Query,
                    format!("The document {id}: {reason}"),
                ));
            }
        }
    }
    Ok(busy)
}

impl ElasticStore {
    async fn whole(&mut self, index: &str) -> Result<Json> {
        let path = format!("/{}", elastic_path(index));
        let found = self.ask(Method::GET, &path, &Json::Null).await?;
        match found {
            Json::Object(found) => found
                .into_iter()
                .next_back()
                .map(|(_, body)| body)
                .ok_or_else(|| stale(index)),
            _ => Err(self.server.endpoint.unreadable()),
        }
    }

    async fn stored_indexes(&mut self, left_out: &mut Vec<String>) -> Result<Vec<DatasetRef>> {
        let path = format!(
            "/_resolve/index/{}?expand_wildcards=open,closed",
            self.server.pattern()
        );
        let found = self.ask(Method::GET, &path, &Json::Null).await?;
        let name = |found: &Json| {
            found
                .get("name")
                .and_then(Json::as_str)
                .map(str::to_owned)
                .ok_or_else(|| unreadable(NAME))
        };
        for stream in named(&found, "data_streams") {
            left_out.push(format!("the data stream {}", name(stream)?));
        }
        let mut indexes = Vec::new();
        for index in named(&found, "indices") {
            if has_attribute(index, SYSTEM) || index.get("data_stream").is_some() {
                continue;
            }
            if has_attribute(index, "closed") {
                left_out.push(format!("{} (it is closed)", name(index)?));
            } else {
                indexes.push(DatasetRef::new(&self.cluster, name(index)?));
            }
        }
        indexes.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(indexes)
    }

    async fn offers_whole_vectors(&mut self, index: &str) -> Result<bool> {
        let path = format!("/{}/_search", elastic_path(index));
        let probe = json!({ "size": 0, "_source": { WITHOUT_VECTORS: false } });
        match self.ask(Method::POST, &path, &probe).await {
            Ok(_) => Ok(true),
            Err(error) if error.message.contains(WITHOUT_VECTORS) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn start(&mut self, index: &str) -> Result<Reading> {
        let whole_vectors = self.offers_whole_vectors(index).await?;
        let path = format!("/{}/_pit?keep_alive={KEEP_ALIVE}", elastic_path(index));
        let opened = self.ask(Method::POST, &path, &Json::Null).await?;
        let view = opened
            .get("id")
            .and_then(Json::as_str)
            .ok_or_else(|| unreadable(NAME))?;
        Ok(Reading {
            view: view.to_owned(),
            size: DOCUMENTS,
            whole_vectors,
        })
    }

    async fn page(
        &mut self,
        reading: &mut Reading,
        after: Option<&str>,
    ) -> Result<(String, u64, Option<String>)> {
        let mut body = json!({
            "size": reading.size,
            "pit": { "id": reading.view, "keep_alive": KEEP_ALIVE },
            "sort": [{ "_shard_doc": "asc" }],
            "track_total_hits": false,
        });
        if let Some(body) = body.as_object_mut() {
            if let Some(after) = after {
                let after = serde_json::from_str(after).map_err(|_| unreadable(NAME))?;
                body.insert("search_after".into(), after);
            }
            if reading.whole_vectors {
                body.insert("_source".into(), json!({ WITHOUT_VECTORS: false }));
            }
        }
        let path = "/_search?allow_partial_search_results=false";
        let reply = self
            .send(Method::POST, path, body.to_string().as_bytes())
            .await?;
        let found: Found = serde_json::from_slice(&reply.body).map_err(|_| unreadable(NAME))?;
        if let Some(renewed) = found.pit_id {
            reading.view = serde_json::from_str(renewed.get()).map_err(|_| unreadable(NAME))?;
        }
        let hits = found.hits.hits;
        let next = hits
            .last()
            .filter(|_| hits.len() == reading.size)
            .map(|last| last.sort.map(|sort| sort.get().to_owned()));
        let next = match next {
            Some(None) => return Err(unreadable(NAME)),
            next => next.flatten(),
        };
        let content = lines(&hits).ok_or_else(|| unreadable(NAME))?;
        Ok((content, hits.len() as u64, next))
    }

    async fn write_documents(&mut self, index: &str, documents: &[(&str, &str)]) -> Result<()> {
        let path = format!("/{}/_bulk?pipeline=_none", elastic_path(index));
        let mut waiting = documents.to_vec();
        let mut patience = Patience::default();
        loop {
            let body: String = waiting
                .iter()
                .map(|(action, source)| format!("{action}\n{source}\n"))
                .collect();
            let busy = match self.send(Method::POST, &path, body.as_bytes()).await {
                Ok(reply) => {
                    let answer: Json =
                        serde_json::from_slice(&reply.body).map_err(|_| unreadable(NAME))?;
                    refused(&answer, &waiting)?
                }
                Err(error) if error.vendor_code.as_deref() == Some("429") => {
                    (0..waiting.len()).collect()
                }
                Err(error) => return Err(error),
            };
            if busy.is_empty() {
                return Ok(());
            }
            waiting = busy
                .into_iter()
                .filter_map(|index| waiting.get(index).copied())
                .collect();
            patience.wait(SLOW_WRITES).await?;
        }
    }
}

#[async_trait]
impl Transfer for ElasticStore {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored> {
        let mut stored = Stored {
            scope: self.cluster.clone(),
            ..Default::default()
        };
        let indexes = match chosen {
            Some(chosen) => chosen.to_vec(),
            None => self.stored_indexes(&mut stored.left_out).await?,
        };
        for index in indexes {
            let body = self.whole(&index.name).await?;
            if let Some(reason) = unreadable_source(&body) {
                stored.left_out.push(format!("{} ({reason})", index.name));
                continue;
            }
            let structure = structure(body);
            let mut part = StoredPart::new(INDEX, &index.name, structure.create.to_string());
            if !structure.finish.is_empty() || !structure.aliases.is_empty() {
                let label = format!("the aliases and settings of {}", index.name);
                let finish = json!({
                    "settings": structure.finish, "aliases": structure.aliases,
                });
                part.finish = Some((label, finish.to_string()));
            }
            stored.parts.push(part.with_records(index));
        }
        Ok(stored)
    }

    async fn taken(&mut self, part: &PartName) -> Result<bool> {
        let path = format!("/{}", elastic_path(&part.name));
        match self.send(Method::HEAD, &path, b"").await {
            Ok(_) => Ok(true),
            Err(error) if error.vendor_code.as_deref() == Some("404") => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn create(&mut self, part: &PartName, definition: &str) -> Result<()> {
        let path = format!("/{}", elastic_path(&part.name));
        self.send(Method::PUT, &path, definition.as_bytes())
            .await
            .map(drop)
    }

    async fn settle(&mut self, part: &PartName) -> Result<()> {
        let path = format!(
            "/_cluster/health/{}?wait_for_status=yellow&timeout=60s",
            elastic_path(&part.name)
        );
        self.send(Method::GET, &path, b"").await.map(drop)
    }

    async fn records(&mut self, index: &DatasetRef, after: Option<String>) -> Result<Records> {
        let mut reading = match (&after, self.reading.take()) {
            (Some(_), Some(reading)) => reading,
            _ => self.start(&index.name).await?,
        };
        let (content, count, next) = loop {
            match self.page(&mut reading, after.as_deref()).await {
                Err(error) if error.kind == ErrorKind::ResourceLimit && reading.size > 1 => {
                    reading.size /= 2;
                }
                read => break read?,
            }
        };
        if next.is_some() {
            self.reading = Some(reading);
        } else {
            self.ask(Method::DELETE, "/_pit", &json!({ "id": reading.view }))
                .await?;
        }
        Ok(Records {
            part: PartName {
                kind: INDEX.into(),
                name: index.name.clone(),
            },
            content,
            count,
            next,
        })
    }

    async fn add(&mut self, part: &PartName, content: &str) -> Result<()> {
        let mut lines = content.lines();
        let mut documents = Vec::new();
        let mut bytes = 0;
        while let Some(action) = lines.next() {
            let source = lines.next().ok_or_else(damaged)?;
            bytes += action.len() + source.len();
            documents.push((action, source));
            if bytes >= REQUEST_BYTES {
                self.write_documents(&part.name, &documents).await?;
                documents.clear();
                bytes = 0;
            }
        }
        if documents.is_empty() {
            Ok(())
        } else {
            self.write_documents(&part.name, &documents).await
        }
    }

    async fn count(&mut self, part: &PartName) -> Result<Option<u64>> {
        let index = elastic_path(&part.name);
        self.ask(Method::POST, &format!("/{index}/_refresh"), &Json::Null)
            .await?;
        let found = self
            .ask(Method::GET, &format!("/{index}/_count"), &Json::Null)
            .await?;
        found
            .get("count")
            .and_then(Json::as_u64)
            .map(Some)
            .ok_or_else(|| unreadable(NAME))
    }

    async fn finish(&mut self, part: &PartName, definition: &str) -> Result<()> {
        let mut definition: Json = serde_json::from_str(definition).map_err(|_| damaged())?;
        let mut take = |name: &str| match definition.get_mut(name).map(Json::take) {
            Some(Json::Object(found)) => Ok(found),
            _ => Err(damaged()),
        };
        let (settings, aliases) = (take("settings")?, take("aliases")?);
        if !aliases.is_empty() {
            self.ask(
                Method::POST,
                "/_aliases",
                &alias_actions(&part.name, aliases),
            )
            .await?;
        }
        if !settings.is_empty() {
            let path = format!("/{}/_settings", elastic_path(&part.name));
            self.ask(Method::PUT, &path, &json!({ "index": settings }))
                .await?;
        }
        Ok(())
    }

    async fn remove(&mut self, part: &PartName) -> Result<()> {
        if !self.taken(part).await? {
            return Ok(());
        }
        let path = format!("/{}", elastic_path(&part.name));
        self.send(Method::DELETE, &path, b"").await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_would_stop_or_change_the_documents_comes_after_them() {
        let found = structure(json!({
            "aliases": { "shop": { "is_write_index": true } },
            "mappings": { "properties": { "n": { "type": "long" } } },
            "settings": { "index": {
                "uuid": "x", "number_of_shards": "1", "final_pipeline": "p",
                "blocks": { "write": "true" },
            } },
        }));
        assert_eq!(
            found.create,
            json!({
                "settings": { "index": { "number_of_shards": "1" } },
                "mappings": { "properties": { "n": { "type": "long" } } },
            })
        );
        assert_eq!(found.finish.len(), 2);
        assert_eq!(
            alias_actions("orders", found.aliases),
            json!({ "actions": [
                { "add": { "is_write_index": true, "index": "orders", "alias": "shop" } }
            ] })
        );
    }

    #[test]
    fn a_document_keeps_each_digit_and_a_missing_source_is_an_error() {
        let read = |text: &str| {
            let found: Hits = serde_json::from_str(text).unwrap();
            lines(&found.hits)
        };
        assert_eq!(
            read(
                r#"{"hits":[{"_id":"a\"b","_routing":"r","_source":{"n":1.10,
                "big":123456789012345678901234567890},"sort":[1]}]}"#
            )
            .unwrap(),
            "{\"create\":{\"_id\":\"a\\\"b\",\"routing\":\"r\"}}\n{\"n\":1.10,                 \"big\":123456789012345678901234567890}\n"
        );
        assert_eq!(read(r#"{"hits":[{"_id":"a"}]}"#), None);
    }

    #[test]
    fn one_refused_document_is_an_error_and_a_busy_one_is_sent_again() {
        let sent = [("a", "{}"), ("b", "{}")];
        let answer = |status: u64| {
            json!({ "errors": true, "items": [
                { "create": { "_id": "a", "status": 201 } },
                { "create": { "_id": "b", "status": status, "error": { "reason": "no" } } },
            ] })
        };
        assert_eq!(refused(&answer(201), &sent).unwrap(), Vec::<usize>::new());
        assert_eq!(refused(&answer(429), &sent).unwrap(), [1]);
        assert_eq!(
            refused(&answer(400), &sent).unwrap_err().message,
            "The document b: no"
        );
        assert!(refused(&answer(201), &sent[..1]).is_err());
    }

    #[test]
    fn an_index_that_hides_a_part_of_its_documents_is_named() {
        for (body, readable) in [
            (
                json!({ "mappings": { "_source": { "enabled": false } } }),
                false,
            ),
            (
                json!({ "mappings": { "_source": { "excludes": ["a"] } } }),
                false,
            ),
            (
                json!({ "settings": { "index": { "mode": "time_series" } } }),
                false,
            ),
            (
                json!({ "mappings": { "_source": { "excludes": [] } } }),
                true,
            ),
            (json!({}), true),
        ] {
            assert_eq!(unreadable_source(&body).is_none(), readable, "{body}");
        }
    }
}
