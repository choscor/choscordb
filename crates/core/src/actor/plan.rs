use crate::operation::{Stops, session_lost};
use crate::plan_measure::PlanStop;
use crate::{Event, ExplainRequest, PlanReport, PlanSource};
use choscordb_driver_api::*;
use std::{sync::Arc, time::Duration};
use tokio::{sync::watch, time::Instant};

const STOPPED: &str = "The statement was stopped.";

fn unreadable(message: String) -> DriverError {
    DriverError::new(ErrorKind::Query, message)
}

fn unsupported() -> DriverError {
    DriverError::new(ErrorKind::Unsupported, crate::PLAN_UNSUPPORTED)
}

async fn read_rows(connection: &mut dyn Connection, sql: &str) -> Result<Vec<Row>> {
    let mut cursor = connection.execute(sql, QueryOptions::default()).await?;
    let mut rows = Vec::new();
    let read = async {
        loop {
            let page = cursor.fetch_page(PageSize::new(MAX_PAGE_SIZE)?).await?;
            rows.extend(page.rows);
            if !page.has_more || rows.len() > crate::MAX_PLAN_NODES {
                return Ok(());
            }
        }
    }
    .await;
    let closed = cursor.close().await;
    read.and(closed)?;
    Ok(rows)
}

async fn measured<T>(
    cancel: Arc<dyn CancelHandle>,
    measure: impl Future<Output = Result<T>>,
    stop: PlanStop,
    (shutdown, grace): (watch::Receiver<bool>, Duration),
) -> Result<T> {
    let stops = Stops {
        cancellation: stop.cancellation,
        shutdown,
        grace,
    };
    stops.check(STOPPED)?;
    let mut timed_out = false;
    let result = {
        let work = stops.interruptible(cancel, measure);
        tokio::pin!(work);
        let limit = stop.timeout.map(|limit| Instant::now() + limit);
        let deadline = async {
            match limit {
                Some(limit) => tokio::time::sleep_until(limit).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            result = &mut work => result,
            () = deadline => {
                timed_out = true;
                stops.cancellation.cancel();
                work.await
            }
        }
    };
    match result {
        Err(error) if session_lost(&error) => Err(error),
        _ if timed_out => Err(DriverError::new(ErrorKind::Timeout, "Query timed out")),
        _ if stops.cancellation.is_cancelled() => {
            Err(DriverError::new(ErrorKind::Cancelled, STOPPED))
        }
        result => result,
    }
}

pub(super) struct Target {
    pub offered: bool,
    pub driver: PlanSource,
    pub connection: ConnectionId,
    pub request_token: u64,
}

pub(super) async fn answer(
    session: &mut dyn Connection,
    target: Target,
    request: &ExplainRequest,
    stop: Option<PlanStop>,
    limits: (watch::Receiver<bool>, Duration),
) -> (Event, bool) {
    let result = if target.offered {
        run(session, target.driver, request, stop, limits).await
    } else {
        Err(unsupported())
    };
    let lost = result.as_ref().is_err_and(session_lost);
    let event = match result {
        Ok(plan) => Event::ExplainReady {
            connection: target.connection,
            request_token: target.request_token,
            plan,
        },
        Err(error) => Event::ExplainFailed {
            connection: target.connection,
            request_token: target.request_token,
            error,
        },
    };
    (event, lost)
}

async fn run(
    connection: &mut dyn Connection,
    driver: PlanSource,
    request: &ExplainRequest,
    stop: Option<PlanStop>,
    limits: (watch::Receiver<bool>, Duration),
) -> Result<PlanReport> {
    let rows = match (request, stop) {
        (ExplainRequest::Measure(plan), Some(stop)) => {
            let cancel = connection.cancellation_handle();
            return if plan.format == MeasuredPlanFormat::DriverSteps {
                let steps = measured(cancel, connection.measure_plan(&plan.sql), stop, limits)
                    .await?
                    .ok_or_else(unsupported)?;
                crate::explain::measured_steps(steps).map_err(unreadable)
            } else {
                let rows = measured(cancel, read_rows(connection, &plan.sql), stop, limits).await?;
                crate::parse_measured(plan.format, &rows).map_err(unreadable)
            };
        }
        (ExplainRequest::Measure(_), None) => {
            return Err(DriverError::new(
                ErrorKind::Internal,
                "A measured plan needs a way to stop.",
            ));
        }
        (ExplainRequest::Query(sql), _) => read_rows(connection, sql).await?,
        (ExplainRequest::DriverPlan(statement), _) => connection
            .explain_plan_rows(statement)
            .await?
            .ok_or_else(unsupported)?,
    };
    crate::parse_explain(driver, &rows).map_err(unreadable)
}
