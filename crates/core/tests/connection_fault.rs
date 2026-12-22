use async_trait::async_trait;
use choscordb_core::{Engine, EngineConfig, Event};
use choscordb_driver_api::*;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

struct FaultyDriver;
struct Session;
struct Cancel;

#[async_trait]
impl CancelHandle for Cancel {
    async fn cancel(&self) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl DatabaseDriver for FaultyDriver {
    fn id(&self) -> &'static str {
        "faulty"
    }
    fn capabilities(&self) -> DriverCapabilities {
        DriverCapabilities::default()
    }
    async fn connect(&self, _: ConnectionOptions) -> Result<Box<dyn Connection>> {
        Ok(Box::new(Session))
    }
}

#[async_trait]
impl Connection for Session {
    fn cancellation_handle(&self) -> Arc<dyn CancelHandle> {
        Arc::new(Cancel)
    }
    async fn execute_bounded(
        &mut self,
        _: &str,
        _: QueryOptions,
        _: usize,
    ) -> Result<Box<dyn ResultCursor>> {
        std::panic::resume_unwind(Box::new("fixture"))
    }
    async fn load_metadata(&mut self, _: Option<ObjectId>) -> Result<Vec<SchemaObject>> {
        Ok(Vec::new())
    }
    async fn commit(&mut self) -> Result<()> {
        Ok(())
    }
    async fn rollback(&mut self) -> Result<()> {
        Ok(())
    }
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

fn until(engine: &mut Engine, wanted: impl Fn(&Event) -> bool) -> Event {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(event) = engine.try_event()
            && wanted(&event)
        {
            return event;
        }
        assert!(Instant::now() < deadline, "the engine sent no event");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_fault_in_a_connection_ends_the_query_with_one_error() {
    let mut engine = Engine::new(EngineConfig::default(), vec![Arc::new(FaultyDriver)]).unwrap();
    let options = || ConnectionOptions::Sqlite {
        path: "faulty".into(),
        read_only: false,
    };
    let connection = engine.connect("faulty", options()).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
    engine
        .execute(connection, "SELECT 1".into(), QueryOptions::default())
        .unwrap();
    let failure = until(&mut engine, |event| {
        matches!(event, Event::OperationFailed { .. })
    });
    let Event::OperationFailed { error, .. } = failure else {
        unreachable!()
    };
    assert!(error.message.contains("internal fault"), "{error:?}");
    until(
        &mut engine,
        |event| matches!(event, Event::Disconnected { connection: id } if *id == connection),
    );
    engine.connect("faulty", options()).unwrap();
    until(&mut engine, |event| {
        matches!(event, Event::Connected { .. })
    });
}
