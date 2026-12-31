use crate::{
    key_restore_machine::{KeyEvent, NewKey},
    keys::{ALL_KEYS, NO_EXPIRY, NO_KEY, SCAN_COUNT},
    payload::for_older_servers,
    resp::{Reply, Request, request},
    show::text,
    store::{BAD_PAYLOAD, Flavor, RedisStore, checked},
};
use async_trait::async_trait;
use choscordb_driver_api::{DriverError, Result};
use choscordb_nosql::{
    DatasetRef, PartName, Records, Stored, StoredPart, Transfer, damaged, error::invalid, packed,
    unpacked,
};
use std::collections::{HashSet, VecDeque};

const KEYS: &str = "keys";
const KEYS_AT_A_TIME: usize = 50;
const CHUNK_BYTES: usize = 4 * 1024 * 1024;
const LONGEST_NAME: usize = 200;
const NO_END: u64 = 0;

#[derive(Default)]
pub(crate) struct Reading {
    waiting: VecDeque<Vec<u8>>,
    seen: HashSet<Vec<u8>>,
    cursor: Option<Vec<u8>>,
    scanned: bool,
}

struct Dumped {
    key: Vec<u8>,
    milliseconds: u64,
    payload: Vec<u8>,
}

impl Dumped {
    fn new_key(&self) -> NewKey {
        NewKey {
            name: self.key.clone(),
            expires: self.milliseconds != NO_END,
        }
    }
}

fn shown(key: &[u8]) -> String {
    String::from_utf8_lossy(key)
        .chars()
        .take(LONGEST_NAME)
        .collect()
}

fn line(dumped: &Dumped) -> String {
    format!(
        "{} {} {}\n",
        packed(&dumped.key),
        dumped.milliseconds,
        packed(&dumped.payload)
    )
}

fn parsed(line: &str) -> Result<Dumped> {
    let mut words = line.split(' ');
    let (Some(key), Some(milliseconds), Some(payload), None) =
        (words.next(), words.next(), words.next(), words.next())
    else {
        return Err(damaged());
    };
    Ok(Dumped {
        key: unpacked(key)?,
        milliseconds: milliseconds.parse().map_err(|_| damaged())?,
        payload: unpacked(payload)?,
    })
}

fn taken(key: &[u8]) -> DriverError {
    invalid(format!(
        "The database already has the key {}. Rename or delete it, or use an empty database.",
        shown(key)
    ))
}

fn refused(key: &[u8], error: DriverError) -> DriverError {
    if error.vendor_code.as_deref() == Some("BUSYKEY") {
        return taken(key);
    }
    let key = shown(key);
    let message = if error.message.contains(BAD_PAYLOAD) {
        format!(
            "This server cannot read the value of the key {key}. Its type needs a newer version of the server or the same product."
        )
    } else {
        format!("The key {key}: {}", error.message)
    };
    DriverError { message, ..error }
}

fn dump_requests(keys: &[Vec<u8>]) -> Vec<Request> {
    let reads = keys.iter().flat_map(|key| {
        [
            request([b"DUMP".as_slice(), key]),
            request([b"PTTL".as_slice(), key]),
        ]
    });
    std::iter::once(request(["MULTI"]))
        .chain(reads)
        .chain([request(["EXEC"])])
        .collect()
}

fn dumped(key: Vec<u8>, payload: Reply, life: Reply) -> Option<Result<Option<Dumped>>> {
    let (payload, life) = match (checked(payload), checked(life)) {
        (Ok(payload), Ok(life)) => (payload, life),
        (Err(error), _) | (_, Err(error)) => return Some(Err(refused(&key, error))),
    };
    Some(Ok(match (payload, life) {
        (Reply::Null, _) | (_, Reply::Integer(NO_KEY)) => None,
        (Reply::Text(payload), Reply::Integer(life)) => Some(Dumped {
            key,
            milliseconds: match life {
                NO_EXPIRY => NO_END,
                life => u64::try_from(life).unwrap_or_default().max(1),
            },
            payload: for_older_servers(payload),
        }),
        _ => return None,
    }))
}

impl<F: Flavor> RedisStore<F> {
    async fn in_cluster(&mut self) -> Result<bool> {
        let about = self.ask(request(["INFO", "cluster"])).await?;
        Ok(text(&about)
            .lines()
            .any(|line| line.trim() == "cluster_enabled:1"))
    }

    async fn sizes(&mut self, keys: &[Vec<u8>]) -> Result<Vec<usize>> {
        let asks: Vec<_> = keys
            .iter()
            .map(|key| request([b"MEMORY".as_slice(), b"USAGE", key]))
            .collect();
        let answers = self.send(&asks).await?;
        Ok(answers
            .into_iter()
            .map(|answer| match answer {
                Reply::Integer(bytes) => usize::try_from(bytes).unwrap_or_default(),
                Reply::Null => 0,
                _ => CHUNK_BYTES,
            })
            .collect())
    }

    async fn dump_in_parts(&mut self, keys: Vec<Vec<u8>>) -> Result<Vec<Dumped>> {
        let sizes = self.sizes(&keys).await?;
        let mut found = Vec::with_capacity(keys.len());
        let mut part = Vec::new();
        let mut bytes = 0;
        for (key, size) in keys.into_iter().zip(sizes) {
            if !part.is_empty() && bytes + size > CHUNK_BYTES {
                found.extend(self.dump(std::mem::take(&mut part)).await?);
                bytes = 0;
            }
            part.push(key);
            bytes += size;
        }
        found.extend(self.dump(part).await?);
        Ok(found)
    }

    async fn dump(&mut self, keys: Vec<Vec<u8>>) -> Result<Vec<Dumped>> {
        let mut replies = self.send(&dump_requests(&keys)).await?;
        let Some(Reply::List(values)) = replies.pop().map(checked).transpose()? else {
            return Err(self.unreadable());
        };
        if values.len() != keys.len() * 2 {
            return Err(self.unreadable());
        }
        let mut values = values.into_iter();
        let mut found = Vec::with_capacity(keys.len());
        for key in keys {
            let pair = values.next().zip(values.next());
            let read = pair.and_then(|(payload, life)| dumped(key, payload, life));
            found.extend(read.ok_or_else(|| self.unreadable())??);
        }
        Ok(found)
    }

    async fn next_keys(&mut self, pattern: &str) -> Result<Vec<Vec<u8>>> {
        while self.reading.waiting.is_empty() && !self.reading.scanned {
            let cursor = self.reading.cursor.take();
            let batch = self.scan(pattern, cursor, SCAN_COUNT).await?;
            let reading = &mut self.reading;
            reading.scanned = batch.next.is_none();
            reading.cursor = batch.next;
            for key in batch.keys {
                if reading.seen.insert(key.clone()) {
                    reading.waiting.push_back(key);
                }
            }
        }
        let waiting = &mut self.reading.waiting;
        let count = waiting.len().min(KEYS_AT_A_TIME);
        Ok(waiting.drain(..count).collect())
    }

    async fn chunk(&mut self, pattern: &str) -> Result<(String, u64)> {
        let mut content = String::new();
        let mut count = 0;
        while content.len() < CHUNK_BYTES {
            let keys = self.next_keys(pattern).await?;
            if keys.is_empty() {
                break;
            }
            for dumped in self.dump_in_parts(keys).await? {
                content.push_str(&line(&dumped));
                count += 1;
            }
        }
        Ok((content, count))
    }

    async fn check_free(&mut self, dumped: &[Dumped]) -> Result<()> {
        let asks: Vec<_> = dumped
            .iter()
            .map(|dumped| request([b"EXISTS".as_slice(), &dumped.key]))
            .collect();
        let answers = self.all(&asks).await?;
        for (dumped, answer) in dumped.iter().zip(answers) {
            if answer != Reply::Integer(0) {
                return Err(taken(&dumped.key));
            }
        }
        Ok(())
    }

    async fn restore(&mut self, group: &str, dumped: Vec<Dumped>) -> Result<()> {
        let requests: Vec<_> = dumped
            .iter()
            .map(|dumped| {
                let life = dumped.milliseconds.to_string();
                request([
                    b"RESTORE".as_slice(),
                    &dumped.key,
                    life.as_bytes(),
                    &dumped.payload,
                ])
            })
            .collect();
        self.check_free(&dumped).await?;
        for dumped in &dumped {
            if !self.ledger.record(group, dumped.new_key(), KeyEvent::Send) {
                return Err(damaged());
            }
        }
        let replies = self.send(&requests).await?;
        let mut outcome = Ok(());
        for (dumped, reply) in dumped.into_iter().zip(replies) {
            if let Err(error) = checked(reply) {
                self.ledger
                    .record(group, dumped.new_key(), KeyEvent::Refuse);
                outcome = outcome.and(Err(refused(&dumped.key, error)));
            }
        }
        outcome
    }

    async fn present(&mut self, group: &str) -> Result<u64> {
        let (expiring, lasting): (Vec<_>, Vec<_>) = self
            .ledger
            .keys(group, usize::MAX)
            .into_iter()
            .partition(|key| key.expires);
        let mut present = expiring.len() as u64;
        for keys in lasting.chunks(SCAN_COUNT) {
            let asks: Vec<_> = keys
                .iter()
                .map(|key| request([b"EXISTS".as_slice(), &key.name]))
                .collect();
            let answers = self.all(&asks).await?;
            present += answers
                .iter()
                .filter(|answer| **answer == Reply::Integer(1))
                .count() as u64;
        }
        Ok(present)
    }

    fn check_place(part: &PartName) -> Result<()> {
        if part.kind == KEYS {
            Ok(())
        } else {
            Err(damaged())
        }
    }
}

fn groups(database: &str, chosen: Option<&[DatasetRef]>) -> Vec<DatasetRef> {
    let whole = |database: &str| vec![DatasetRef::new(database, ALL_KEYS)];
    match chosen {
        None => whole(database),
        Some(chosen) => match chosen.iter().find(|group| group.name == ALL_KEYS) {
            Some(all) => whole(&all.namespace),
            None => chosen.to_vec(),
        },
    }
}

#[async_trait]
impl<F: Flavor> Transfer for RedisStore<F> {
    async fn contents(&mut self, chosen: Option<&[DatasetRef]>) -> Result<Stored> {
        let scope = self.current();
        self.enter(&scope).await?;
        let groups = groups(&scope, chosen);
        let mut left_out = Vec::new();
        if self.in_cluster().await? {
            left_out.push("the keys on the other servers of the cluster".to_owned());
        }
        let parts = groups
            .into_iter()
            .map(|group| {
                let label = if group.name == ALL_KEYS {
                    format!("the keys of {}", group.namespace)
                } else {
                    format!("the keys {}", group.name)
                };
                StoredPart {
                    label,
                    adds_to_existing: true,
                    ..StoredPart::new(KEYS, &group.name, String::new()).with_records(group.clone())
                }
            })
            .collect();
        Ok(Stored {
            scope,
            parts,
            left_out,
        })
    }

    async fn taken(&mut self, _part: &PartName) -> Result<bool> {
        Ok(false)
    }

    async fn create(&mut self, part: &PartName, _definition: &str) -> Result<()> {
        Self::check_place(part)?;
        self.enter(&self.current()).await.map(drop)
    }

    async fn records(&mut self, group: &DatasetRef, after: Option<String>) -> Result<Records> {
        if after.is_none() {
            self.reading = Reading::default();
        }
        let before = self.enter(&group.namespace).await?;
        let chunk = self.chunk(&group.name).await;
        self.leave(&group.namespace, before).await?;
        let (content, count) = chunk?;
        let more = !self.reading.scanned || !self.reading.waiting.is_empty();
        if !more {
            self.reading = Reading::default();
        }
        Ok(Records {
            part: PartName {
                kind: KEYS.into(),
                name: group.name.clone(),
            },
            content,
            count,
            next: more.then(String::new),
        })
    }

    async fn add(&mut self, part: &PartName, content: &str) -> Result<()> {
        Self::check_place(part)?;
        let mut dumped = Vec::with_capacity(KEYS_AT_A_TIME);
        for line in content.lines() {
            dumped.push(parsed(line)?);
            if dumped.len() == KEYS_AT_A_TIME {
                self.restore(&part.name, std::mem::take(&mut dumped))
                    .await?;
            }
        }
        if dumped.is_empty() {
            Ok(())
        } else {
            self.restore(&part.name, dumped).await
        }
    }

    async fn count(&mut self, part: &PartName) -> Result<Option<u64>> {
        self.present(&part.name).await.map(Some)
    }

    async fn remove(&mut self, part: &PartName) -> Result<()> {
        loop {
            let keys = self.ledger.keys(&part.name, SCAN_COUNT);
            if keys.is_empty() {
                return Ok(());
            }
            let deletes: Vec<_> = keys
                .iter()
                .map(|key| request([b"DEL".as_slice(), &key.name]))
                .collect();
            self.all(&deletes).await?;
            for key in keys {
                self.ledger.record(&part.name, key, KeyEvent::Delete);
            }
        }
    }

    async fn keep(&mut self) -> Result<()> {
        self.ledger.forget();
        Ok(())
    }
}
