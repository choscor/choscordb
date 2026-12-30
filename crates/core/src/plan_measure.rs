use crate::{
    ConnectionId, Engine, ExecutionGate, MAX_SQL_BYTES, SafetyLevel, SubmitError, actor,
    explain::planned_statement, plan_machine,
};
use choscordb_driver_api::{GridEditDriver, MeasuredPlanFormat};
use choscordb_export::Cancellation;
use choscordb_sql_language::{SqlDialect, reads_only, statement_ranges};
use std::time::Duration;

const NO_TIMINGS: &str = "Step timings are not available for this database.";
const NEEDS_A_READ: &str =
    "Timings need a statement that only reads data, because measuring runs it.";
const NEEDS_CONSENT: &str = "This connection asks for confirmation before each statement.";

#[derive(Clone, Debug)]
pub struct MeasureRequest<'a> {
    pub statement: &'a str,
    pub dialect: SqlDialect,
    pub safety: SafetyLevel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasureOffer {
    pub gate: ExecutionGate,
    pub note: &'static str,
}

pub(crate) struct PlanStop {
    pub cancellation: Cancellation,
    pub timeout: Option<Duration>,
}

fn only_reads(statement: &str, dialect: SqlDialect) -> bool {
    statement_ranges(statement, dialect).len() == 1 && reads_only(statement, dialect)
}

fn offer(format: Option<MeasuredPlanFormat>, request: &MeasureRequest<'_>) -> MeasureOffer {
    if format.is_none() {
        return MeasureOffer {
            gate: ExecutionGate::Reject,
            note: NO_TIMINGS,
        };
    }
    let gate = plan_machine::gate(
        request.safety,
        only_reads(request.statement, request.dialect),
    );
    let note = match gate {
        ExecutionGate::Run => "",
        ExecutionGate::Confirm => NEEDS_CONSENT,
        ExecutionGate::Reject => NEEDS_A_READ,
    };
    MeasureOffer { gate, note }
}

impl Engine {
    pub fn measure_offer(
        &self,
        connection: ConnectionId,
        request: &MeasureRequest<'_>,
    ) -> MeasureOffer {
        let slot = self.connections.get(connection);
        offer(slot.and_then(|slot| slot.measured_plan), request)
    }

    pub fn measure_plan(
        &mut self,
        connection: ConnectionId,
        request: &MeasureRequest<'_>,
        confirmed: bool,
        timeout: Option<Duration>,
        request_token: u64,
    ) -> Result<(), String> {
        let slot = self
            .connections
            .get(connection)
            .ok_or_else(|| SubmitError::StaleHandle.to_string())?;
        let driver = GridEditDriver::from_id(slot.driver).ok_or(NO_TIMINGS)?;
        let format = slot.measured_plan.ok_or(NO_TIMINGS)?;
        let statement = planned_statement(driver, request.statement)?;
        if statement.len() > MAX_SQL_BYTES {
            return Err(SubmitError::InvalidInput.to_string());
        }
        let checked = MeasureRequest {
            statement,
            ..request.clone()
        };
        let offer = offer(Some(format), &checked);
        match offer.gate {
            ExecutionGate::Run => {}
            ExecutionGate::Confirm if confirmed => {}
            ExecutionGate::Confirm | ExecutionGate::Reject => return Err(offer.note.into()),
        }
        let cancellation = Cancellation::default();
        self.submit(
            connection,
            actor::Command::Explain {
                driver,
                request: crate::ExplainRequest::Measure(format.plan(statement)),
                request_token,
                stop: Some(PlanStop {
                    cancellation: cancellation.clone(),
                    timeout,
                }),
            },
        )
        .map_err(|error| error.to_string())?;
        self.plan_stops
            .insert(connection, (request_token, cancellation));
        Ok(())
    }

    pub fn stop_plan(&self, connection: ConnectionId, request_token: u64) -> bool {
        match self.plan_stops.get(&connection) {
            Some((token, stop)) if *token == request_token => {
                stop.cancel();
                true
            }
            _ => false,
        }
    }
}
