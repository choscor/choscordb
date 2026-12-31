use crate::{DatasetRef, Endpoint, Login, Output, Transfer, object::Dataset};
use async_trait::async_trait;
use choscordb_driver_api::{
    CatalogWindow, Column, DatabaseList, EditQueryTarget, EditTarget, MetadataProperty,
    NosqlEngine, ObjectKind, Result, Row,
};
use std::sync::Arc;

#[async_trait]
pub trait Server: Send + Sync + Sized + 'static {
    const ENGINE: NosqlEngine;
    type Store: Transfer;
    type Family: Family<Self::Store>;
    const EXPLAINS: bool = false;
    const PLAIN_GREETING: &'static [u8] = b"";

    fn new(endpoint: Endpoint, login: Login) -> Self;
    async fn connect(self: &Arc<Self>) -> Result<Self::Store>;
}

#[async_trait]
pub trait Store: Send + 'static {
    fn is_lost(&self) -> bool;
    async fn stop(&mut self) -> Result<()>;
    async fn ping(&mut self) -> Result<()>;
    async fn databases(&mut self) -> Result<DatabaseList>;
    async fn run(&mut self, statement: &str, output: &mut Output) -> Result<()>;
    async fn write(&mut self, statement: &str) -> Result<u64>;
    async fn plan(&mut self, _statement: &str) -> Result<Option<Vec<Row>>> {
        Ok(None)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DatasetGroup {
    pub tag: &'static str,
    pub label: &'static str,
    pub view: bool,
}

impl DatasetGroup {
    pub(crate) fn kind(self) -> ObjectKind {
        if self.view {
            ObjectKind::View
        } else {
            ObjectKind::Table
        }
    }
}

#[derive(Clone, Debug)]
pub struct Field {
    pub column: Column,
    pub key: bool,
    pub properties: Vec<MetadataProperty>,
}

#[derive(Clone, Debug)]
pub struct Index {
    pub name: String,
    pub properties: Vec<MetadataProperty>,
}

#[derive(Clone, Debug, Default)]
pub struct Structure {
    pub fields: Vec<Field>,
    pub indexes: Vec<Index>,
}

#[derive(Clone, Copy, Debug)]
pub struct PageLimit {
    pub rows: usize,
    pub bytes: usize,
}

pub struct Browse<P> {
    pub columns: Vec<Column>,
    pub start: P,
}

pub struct BrowsePage<P> {
    pub rows: Vec<Row>,
    pub next: Option<P>,
}

#[async_trait]
pub trait Family<S: Store>: Send + Sync + 'static {
    const GROUPS: &'static [DatasetGroup];
    type Position: Clone + Send + Sync + 'static;

    async fn datasets(
        store: &mut S,
        namespace: &str,
        group: &DatasetGroup,
        window: CatalogWindow,
    ) -> Result<(Vec<Dataset>, Option<u64>)>;
    async fn structure(store: &mut S, dataset: &DatasetRef) -> Result<Structure>;
    async fn definition(store: &mut S, dataset: &DatasetRef) -> Result<String>;
    async fn browse(store: &mut S, dataset: &DatasetRef) -> Result<Browse<Self::Position>>;
    async fn page(
        store: &mut S,
        dataset: &DatasetRef,
        columns: &[Column],
        position: Self::Position,
        limit: PageLimit,
    ) -> Result<BrowsePage<Self::Position>>;
    async fn edit_target(store: &mut S, dataset: &DatasetRef) -> Result<EditTarget>;
    async fn edit_query(
        store: &mut S,
        statement: &str,
        columns: Vec<String>,
    ) -> Result<EditQueryTarget>;
}
