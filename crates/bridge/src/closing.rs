use crate::{BridgeEngine, ffi, recovery::history_flush, submit, unpack};
use choscordb_core::{ShutdownSignal, ShutdownStep, SubmitError};

pub fn begin_shutdown(engine: &mut BridgeEngine) -> String {
    for connection in engine.closing.close() {
        let Some(core) = engine.engine.as_mut() else {
            break;
        };
        match core.disconnect(connection) {
            Ok(()) | Err(SubmitError::StaleHandle) => {}
            Err(error) => return error.to_string(),
        }
    }
    let step = engine.closing.advance();
    match perform(engine, step) {
        ShutdownStep::Report { error, .. } => error,
        _ => String::new(),
    }
}

pub fn shutdown(engine: &mut BridgeEngine) -> ffi::Submit {
    engine.closing.discard();
    stop(engine)
}

fn stop(engine: &mut BridgeEngine) -> ffi::Submit {
    submit(engine, |e| {
        e.initiate_shutdown();
        Ok(0)
    })
}

fn perform(engine: &mut BridgeEngine, step: ShutdownStep) -> ShutdownStep {
    if step != ShutdownStep::FlushHistory {
        return step;
    }
    let token = engine.closing.flush_token();
    let reply = history_flush(engine, token);
    if reply.accepted {
        ShutdownStep::Wait
    } else {
        engine.closing.flush_refused(reply.error)
    }
}

fn signal(event: &ffi::BridgeEvent) -> Option<ShutdownSignal> {
    match event.kind.as_str() {
        "disconnected" | "connection_failed" => {
            Some(ShutdownSignal::ConnectionEnded(unpack(event.id)))
        }
        "history_write_failed" => Some(ShutdownSignal::HistoryWriteFailed(event.error.clone())),
        "history_flushed" => Some(ShutdownSignal::HistoryFlushed(event.request_token)),
        "recovery_failed" => Some(ShutdownSignal::RequestFailed(
            event.request_token,
            event.error.clone(),
        )),
        _ => None,
    }
}

fn outcome(engine: &mut BridgeEngine, step: ShutdownStep) -> Option<ffi::BridgeEvent> {
    match perform(engine, step) {
        ShutdownStep::Wait | ShutdownStep::FlushHistory => None,
        ShutdownStep::Stop => {
            let stopped = stop(engine);
            Some(ffi::BridgeEvent {
                kind: "shutdown_ready".into(),
                error: stopped.error,
                ..Default::default()
            })
        }
        ShutdownStep::Report { error, retryable } => Some(ffi::BridgeEvent {
            kind: "shutdown_failed".into(),
            error,
            retryable,
            ..Default::default()
        }),
    }
}

pub(crate) fn observe(
    engine: &mut BridgeEngine,
    events: Vec<ffi::BridgeEvent>,
) -> Vec<ffi::BridgeEvent> {
    let mut output = Vec::with_capacity(events.len());
    for event in events {
        let step = signal(&event).map(|signal| engine.closing.observe(signal));
        output.push(event);
        output.extend(step.and_then(|step| outcome(engine, step)));
    }
    output
}
