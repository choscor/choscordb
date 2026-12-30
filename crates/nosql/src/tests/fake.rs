use crate::{
    DatasetGroup, DatasetRef, Document, DocumentBatch, DocumentStore, Documents, Endpoint,
    FieldValue, Index, KeyedDocument, Login, Output, PageLimit, Server, Store, error,
    object::Dataset,
};
use async_trait::async_trait;
use choscordb_driver_api::{CatalogWindow, DatabaseList, NosqlEngine, Result, Value};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

#[derive(Default)]
pub(crate) struct FakeServer {
    pub(crate) connects: AtomicUsize,
    pub(crate) refuses: AtomicBool,
    pub(crate) hangs: AtomicBool,
    pub(crate) stops: AtomicBool,
    pub(crate) fails: AtomicBool,
    pub(crate) rows: Mutex<BTreeMap<i64, String>>,
}

pub(crate) struct FakeStore {
    server: Arc<FakeServer>,
    pub(crate) lost: bool,
    pub(crate) answers_stop: bool,
    pub(crate) statements: Vec<String>,
}

#[async_trait]
impl Server for FakeServer {
    const ENGINE: NosqlEngine = NosqlEngine::MongoDb;
    type Store = FakeStore;
    type Family = Documents;

    fn new(_: Endpoint, _: Login) -> Self {
        Self::default()
    }
    async fn connect(self: &Arc<Self>) -> Result<FakeStore> {
        if self.hangs.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if self.refuses.load(Ordering::SeqCst) {
            return Err(error::invalid("refused"));
        }
        self.connects.fetch_add(1, Ordering::SeqCst);
        Ok(FakeStore {
            server: self.clone(),
            lost: false,
            answers_stop: self.stops.load(Ordering::SeqCst),
            statements: Vec::new(),
        })
    }
}

#[async_trait]
impl Store for FakeStore {
    fn is_lost(&self) -> bool {
        self.lost
    }
    async fn stop(&mut self) -> Result<()> {
        if !self.answers_stop {
            std::future::pending::<()>().await;
        }
        Ok(())
    }
    async fn ping(&mut self) -> Result<()> {
        Ok(())
    }
    async fn databases(&mut self) -> Result<DatabaseList> {
        Ok(DatabaseList::default())
    }
    async fn run(&mut self, statement: &str, _: &mut Output) -> Result<()> {
        self.statements.push(statement.into());
        Ok(())
    }
    async fn write(&mut self, statement: &str) -> Result<u64> {
        self.statements.push(statement.into());
        Ok(1)
    }
}

#[async_trait]
impl DocumentStore for FakeStore {
    const KEY: &'static str = "_id";
    const GROUPS: &'static [DatasetGroup] = &[DatasetGroup {
        tag: "collection",
        label: "Collections",
        view: false,
    }];
    const NUMBERS: &'static [&'static str] = &["int", "long", "double"];
    type Key = i64;

    async fn collections(
        &mut self,
        _: &str,
        _: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)> {
        Ok(window.slice(vec![Dataset {
            name: "rows".into(),
            properties: Vec::new(),
        }]))
    }
    async fn indexes(&mut self, _: &DatasetRef) -> Result<Vec<Index>> {
        Ok(Vec::new())
    }
    async fn definition(&mut self, _: &DatasetRef) -> Result<String> {
        Ok("definition".into())
    }
    async fn documents(
        &mut self,
        _: &DatasetRef,
        after: Option<i64>,
        limit: PageLimit,
    ) -> Result<DocumentBatch<i64>> {
        if self.server.fails.swap(false, Ordering::SeqCst) {
            return Err(error::invalid("read failed"));
        }
        let rows = self.server.rows.lock().unwrap();
        let mut following = rows.iter().filter(|(id, _)| Some(**id) > after);
        let documents = following
            .by_ref()
            .take(limit.rows)
            .map(|(id, text)| KeyedDocument {
                key: *id,
                document: vec![
                    (
                        "_id".into(),
                        FieldValue {
                            kind: "long",
                            value: Value::Integer(*id),
                        },
                    ),
                    (
                        "text".into(),
                        FieldValue {
                            kind: "string",
                            value: Value::Text(text.clone()),
                        },
                    ),
                ],
            })
            .collect();
        Ok(DocumentBatch {
            documents,
            more: following.next().is_some(),
        })
    }
    async fn query_source(
        &mut self,
        _: &str,
        _: PageLimit,
    ) -> Result<Option<(DatasetRef, Vec<Document>)>> {
        Ok(None)
    }
}
