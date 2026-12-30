use crate::{connection::StoreConnection, endpoint::Target, store::Server};
use async_trait::async_trait;
use choscordb_driver_api::{
    Connection, ConnectionOptions, DatabaseDriver, DriverCapabilities, Result, ServerAddress,
};
use std::{marker::PhantomData, sync::Arc};

pub struct NosqlDriver<S>(PhantomData<fn() -> S>);

impl<S> Default for NosqlDriver<S> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

async fn connect<S: Server>(
    options: ConnectionOptions,
    fresh: bool,
) -> Result<Box<dyn Connection>> {
    let target = Target::read(options, S::ENGINE).await?;
    let address = target.server_address(S::ENGINE);
    let limit = target.connect_timeout();
    ServerAddress::answer_within(address, limit, async move {
        let (endpoint, login) = target.open(S::ENGINE, fresh).await?;
        let server = Arc::new(S::new(endpoint, login));
        let connection = StoreConnection::open(server).await?;
        Ok(Box::new(connection) as Box<dyn Connection>)
    })
    .await
}

#[async_trait]
impl<S: Server> DatabaseDriver for NosqlDriver<S> {
    fn id(&self) -> &'static str {
        S::ENGINE.traits().id
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities {
            schemas: true,
            native_cancellation: true,
            multiple_result_sets: true,
            editable_results: true,
            database_specific_objects: true,
            ddl: true,
            transactions: false,
            server_cursors: false,
            explain_plans: S::EXPLAINS,
            stored_procedures: false,
        }
    }
    async fn connect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        connect::<S>(options, false).await
    }
    async fn reconnect(&self, options: ConnectionOptions) -> Result<Box<dyn Connection>> {
        connect::<S>(options, true).await
    }
}
