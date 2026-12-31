use crate::{
    resp::{Reply, Request, request},
    show::{json, text},
    store::{Flavor, RedisStore, checked},
};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, MetadataProperty, Result, Value};
use choscordb_nosql::{
    Dataset, DatasetGroup, DatasetRef, Entry, KeyBatch, KeyValueStore, text_or_binary,
};
use std::collections::BTreeMap;

pub(crate) const ALL_KEYS: &str = "*";
const SAMPLED_KEYS: usize = 10_000;
pub(crate) const SCAN_COUNT: usize = 1000;
const SHOWN_ITEMS: usize = 1000;
const SHOWN_BYTES: usize = 1024 * 1024;
pub(crate) const NO_EXPIRY: i64 = -1;
pub(crate) const NO_KEY: i64 = -2;

fn escaped(prefix: &str) -> String {
    let mut pattern = String::new();
    for character in prefix.chars() {
        if matches!(character, '*' | '?' | '[' | ']' | '\\') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

fn group_of(key: &[u8]) -> Option<String> {
    let (prefix, _) = std::str::from_utf8(key).ok()?.split_once(':')?;
    Some(format!("{}:*", escaped(prefix)))
}

fn size_request(kind: &str, key: &[u8]) -> Option<Request> {
    let command = match kind {
        "string" => "STRLEN",
        "list" => "LLEN",
        "set" => "SCARD",
        "zset" => "ZCARD",
        "hash" => "HLEN",
        "stream" => "XLEN",
        _ => return None,
    };
    Some(request([command.as_bytes(), key]))
}

fn value_request(kind: &str, key: &[u8]) -> Option<Request> {
    let words: Vec<&[u8]> = match kind {
        "string" => vec![b"GET", key],
        "list" => vec![b"LRANGE", key, b"0", b"-1"],
        "set" => vec![b"SMEMBERS", key],
        "zset" => vec![b"ZRANGE", key, b"0", b"-1", b"WITHSCORES"],
        "hash" => vec![b"HGETALL", key],
        "stream" => vec![b"XRANGE", key, b"-", b"+"],
        _ => return None,
    };
    Some(request(words))
}

fn too_large(kind: &str, size: i64) -> Option<String> {
    let limit = if kind == "string" {
        SHOWN_BYTES
    } else {
        SHOWN_ITEMS
    };
    if usize::try_from(size).is_ok_and(|size| size <= limit) {
        return None;
    }
    Some(match kind {
        "string" => format!("{size} bytes. Read a part with GETRANGE."),
        "list" => format!("{size} items. Read a part with LRANGE."),
        "set" => format!("{size} members. Read them with SSCAN."),
        "zset" => format!("{size} members. Read a part with ZRANGE."),
        "hash" => format!("{size} fields. Read them with HSCAN."),
        "stream" => format!("{size} entries. Read a part with XRANGE."),
        _ => format!("ChoscorDB cannot show a {kind} value. Read it with its own commands."),
    })
}

fn pairs(items: &[Reply]) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    for pair in items.chunks(2) {
        if let [name, value] = pair {
            object.insert(text(name), json(value));
        }
    }
    serde_json::Value::Object(object)
}

fn scores(items: Vec<Reply>) -> serde_json::Value {
    let nested = items.iter().all(|item| matches!(item, Reply::List(_)));
    if nested {
        return json(&Reply::List(items));
    }
    items
        .chunks(2)
        .map(|pair| json(&Reply::List(pair.to_vec())))
        .collect()
}

fn composite(kind: &str, reply: Reply) -> Value {
    let shown = match (kind, reply) {
        ("hash", Reply::List(items)) => pairs(&items),
        ("zset", Reply::List(items)) => scores(items),
        (_, reply) => json(&reply),
    };
    Value::FallbackText {
        text: shown.to_string(),
        database_type: kind.into(),
    }
}

struct Found {
    kind: String,
    seconds: Option<i64>,
    size: i64,
}

impl<F: Flavor> RedisStore<F> {
    pub(crate) async fn scan(
        &mut self,
        pattern: &str,
        cursor: Option<Vec<u8>>,
        count: usize,
    ) -> Result<KeyBatch<Vec<u8>>> {
        let count = count.to_string();
        let start = cursor.unwrap_or_else(|| b"0".to_vec());
        let reply = self
            .ask(request([
                b"SCAN".as_slice(),
                &start,
                b"MATCH",
                pattern.as_bytes(),
                b"COUNT",
                count.as_bytes(),
            ]))
            .await?;
        let Reply::List(mut parts) = reply else {
            return Err(self.unreadable());
        };
        let (Some(Reply::List(keys)), Some(Reply::Text(next))) = (parts.pop(), parts.pop()) else {
            return Err(self.unreadable());
        };
        Ok(KeyBatch {
            keys: keys
                .into_iter()
                .map(|key| match key {
                    Reply::Text(key) => Ok(key),
                    _ => Err(self.unreadable()),
                })
                .collect::<Result<_>>()?,
            next: (next != b"0").then_some(next),
        })
    }

    async fn describe(&mut self, keys: &[Vec<u8>]) -> Result<Vec<Option<Found>>> {
        let requests: Vec<_> = keys
            .iter()
            .flat_map(|key| {
                [
                    request([b"TYPE".as_slice(), key]),
                    request([b"TTL".as_slice(), key]),
                ]
            })
            .collect();
        let replies = self.all(&requests).await?;
        let mut found = Vec::with_capacity(keys.len());
        for pair in replies.chunks(2) {
            let [kind, Reply::Integer(seconds)] = pair else {
                return Err(self.unreadable());
            };
            found.push((*seconds != NO_KEY).then(|| Found {
                kind: text(kind),
                seconds: (*seconds != NO_EXPIRY).then_some(*seconds),
                size: -1,
            }));
        }
        Ok(found)
    }

    async fn each(
        &mut self,
        keys: &[Vec<u8>],
        found: &[Option<Found>],
        wanted: impl Fn(&Found, &[u8]) -> Option<Request>,
    ) -> Result<Vec<Option<Reply>>> {
        let requests: Vec<_> = keys
            .iter()
            .zip(found)
            .map(|(key, found)| wanted(found.as_ref()?, key))
            .collect();
        let sent: Vec<_> = requests.iter().flatten().cloned().collect();
        let mut replies = self.send(&sent).await?.into_iter();
        requests
            .into_iter()
            .map(|request| match request.and_then(|_| replies.next()) {
                Some(reply) => match checked(reply) {
                    Err(error) if error.vendor_code.as_deref() == Some("WRONGTYPE") => Ok(None),
                    reply => reply.map(Some),
                },
                None => Ok(None),
            })
            .collect()
    }

    async fn read_entries(&mut self, keys: &[Vec<u8>]) -> Result<Vec<Option<Entry>>> {
        let mut found = self.describe(keys).await?;
        let sizes = self
            .each(keys, &found, |found, key| size_request(&found.kind, key))
            .await?;
        for (found, size) in found.iter_mut().zip(sizes) {
            if let (Some(found), Some(Reply::Integer(size))) = (found, size) {
                found.size = size;
            }
        }
        let values = self
            .each(keys, &found, |found, key| {
                too_large(&found.kind, found.size)
                    .is_none()
                    .then(|| value_request(&found.kind, key))
                    .flatten()
            })
            .await?;
        Ok(found
            .into_iter()
            .zip(values)
            .map(|(found, value)| {
                let found = found?;
                let value = match value {
                    Some(Reply::Text(bytes)) => text_or_binary(bytes),
                    Some(Reply::Null) => return None,
                    Some(reply) => composite(&found.kind, reply),
                    None => Value::Unavailable {
                        reason: too_large(&found.kind, found.size)?,
                        database_type: found.kind.clone(),
                    },
                };
                Some(Entry {
                    kind: found.kind,
                    seconds: found.seconds,
                    value,
                })
            })
            .collect())
    }

    async fn groups(&mut self) -> Result<Vec<Dataset>> {
        let mut groups: BTreeMap<String, u64> = BTreeMap::new();
        let mut cursor = None;
        let mut sampled = 0;
        let whole = loop {
            let batch = self.scan(ALL_KEYS, cursor, SCAN_COUNT).await?;
            sampled += batch.keys.len();
            for group in batch.keys.iter().filter_map(|key| group_of(key)) {
                *groups.entry(group).or_default() += 1;
            }
            cursor = batch.next;
            if cursor.is_none() || sampled >= SAMPLED_KEYS {
                break cursor.is_none();
            }
        };
        let total = match self.ask(request(["DBSIZE"])).await? {
            Reply::Integer(total) => total,
            _ => return Err(self.unreadable()),
        };
        let mut datasets = vec![Dataset {
            name: ALL_KEYS.into(),
            properties: vec![MetadataProperty::available("Keys", total)],
        }];
        datasets.extend(groups.into_iter().map(|(name, count)| Dataset {
            name,
            properties: vec![
                MetadataProperty::available(
                    "Keys",
                    if whole {
                        count.to_string()
                    } else {
                        format!("{count} of the first {sampled} keys")
                    },
                ),
                MetadataProperty::available("Relation subtype", "key_prefix"),
            ],
        }));
        Ok(datasets)
    }
}

#[async_trait]
impl<F: Flavor> KeyValueStore for RedisStore<F> {
    const GROUPS: &'static [DatasetGroup] = &[DatasetGroup {
        tag: "table",
        label: "Keys",
        view: false,
    }];
    type Cursor = Vec<u8>;

    async fn key_groups(
        &mut self,
        database: &str,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        let before = self.enter(database).await?;
        let groups = self.groups().await;
        self.leave(database, before).await?;
        Ok(window.slice(groups?))
    }

    async fn definition(&mut self, group: &DatasetRef) -> Result<String> {
        let target = [group.namespace.clone(), group.name.clone()];
        choscordb_sql_language::nosql_action(
            F::ENGINE,
            choscordb_sql_language::NosqlAction::Read { limit: None },
            false,
            &target,
        )
        .map_err(choscordb_nosql::error::invalid)
    }

    async fn keys(
        &mut self,
        group: &DatasetRef,
        after: Option<Vec<u8>>,
        count: usize,
    ) -> Result<KeyBatch<Vec<u8>>> {
        let before = self.enter(&group.namespace).await?;
        let batch = self
            .scan(&group.name, after, count.clamp(10, SCAN_COUNT))
            .await;
        self.leave(&group.namespace, before).await?;
        batch
    }

    async fn entries(
        &mut self,
        group: &DatasetRef,
        keys: &[Vec<u8>],
    ) -> Result<Vec<Option<Entry>>> {
        let before = self.enter(&group.namespace).await?;
        let entries = self.read_entries(keys).await;
        self.leave(&group.namespace, before).await?;
        entries
    }
}
