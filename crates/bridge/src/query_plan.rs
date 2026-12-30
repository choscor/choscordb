use crate::{BridgeEngine, ffi, profile_tags::parsed, sql_edit::sql_dialect, submit, unpack};
use choscordb_core::{ExecutionGate, MeasureRequest, PlanNode, SafetyLevel};
use std::time::Duration;

pub(crate) fn node(node: PlanNode) -> ffi::PlanNodeDto {
    let measured = node.timing.is_some();
    let timing = node.timing.unwrap_or_default();
    ffi::PlanNodeDto {
        depth: node.depth,
        operation: node.operation,
        target: node.target,
        cost: node.cost,
        rows: node.rows,
        detail: node.detail,
        measured,
        time: timing.time,
        share: timing.share,
        slowest: timing.slowest,
        measured_rows: timing.rows,
        timing: timing.description,
    }
}

fn request(dto: &ffi::PlanMeasureDto) -> Result<MeasureRequest<'_>, String> {
    Ok(MeasureRequest {
        statement: &dto.statement,
        dialect: sql_dialect(&dto.driver, &dto.sql_mode),
        safety: parsed(&dto.safety, SafetyLevel::from_code, "safety level")?,
    })
}

fn rejected(message: String) -> ffi::SqlGateDto {
    ffi::SqlGateDto {
        decision: "reject".into(),
        message,
        ..Default::default()
    }
}

pub fn plan_measure_offer(
    engine: &BridgeEngine,
    connection: u64,
    dto: &ffi::PlanMeasureDto,
) -> ffi::SqlGateDto {
    let Some(engine) = engine.engine.as_ref() else {
        return rejected(engine.error.clone());
    };
    let offer = match request(dto) {
        Ok(request) => engine.measure_offer(unpack(connection), &request),
        Err(message) => return rejected(message),
    };
    let decision = match offer.gate {
        ExecutionGate::Run => "run",
        ExecutionGate::Confirm => "confirm",
        ExecutionGate::Reject => return rejected(offer.note.into()),
    };
    ffi::SqlGateDto {
        decision: decision.into(),
        title: "Run and measure?".into(),
        message: offer.note.into(),
        accept: "Run and measure".into(),
    }
}

pub fn measure_plan(
    engine: &mut BridgeEngine,
    connection: u64,
    dto: &ffi::PlanMeasureDto,
    confirmed: bool,
    timeout_ms: u64,
    request_token: u64,
) -> ffi::Submit {
    let timeout = (timeout_ms > 0).then(|| Duration::from_millis(timeout_ms));
    submit(engine, |engine| {
        engine
            .measure_plan(
                unpack(connection),
                &request(dto)?,
                confirmed,
                timeout,
                request_token,
            )
            .map(|()| connection)
    })
}

pub fn stop_plan(engine: &BridgeEngine, connection: u64, request_token: u64) -> bool {
    engine
        .engine
        .as_ref()
        .is_some_and(|engine| engine.stop_plan(unpack(connection), request_token))
}
