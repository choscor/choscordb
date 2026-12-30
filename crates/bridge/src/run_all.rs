use crate::ffi;
use choscordb_core::run_all_machine::{
    RunAll, RunAllEffect, RunAllEvent, RunAllStatement, RunAllStep, RunAllTransitionError,
};

#[derive(Default)]
pub struct RustRunAll(RunAll);

fn event(event: ffi::RunAllEventDto) -> Option<RunAllEvent> {
    use ffi::RunAllEventDto as D;
    Some(match event {
        D::MoreRows => RunAllEvent::MoreRows,
        D::NextResult => RunAllEvent::NextResult,
        D::Succeeded => RunAllEvent::Succeeded,
        D::Failed => RunAllEvent::Failed,
        D::StopRequested => RunAllEvent::StopRequested,
        D::Interrupted => RunAllEvent::Interrupted,
        _ => return None,
    })
}

fn effect(effect: RunAllEffect) -> ffi::RunAllEffectDto {
    use ffi::RunAllEffectDto as D;
    match effect {
        RunAllEffect::None => D::None,
        RunAllEffect::Submit => D::Submit,
        RunAllEffect::ReadRest => D::ReadRest,
        RunAllEffect::OpenNextResult => D::OpenNextResult,
        RunAllEffect::End => D::End,
        RunAllEffect::EndEarly => D::EndEarly,
    }
}

fn step(result: Result<RunAllStep, RunAllTransitionError>) -> ffi::RunAllStepDto {
    match result {
        Ok(step) => {
            let (sql, label) = step
                .statement
                .map(|statement| (statement.sql, statement.label))
                .unwrap_or_default();
            ffi::RunAllStepDto {
                effect: effect(step.effect),
                sql,
                label,
                message: step.message,
            }
        }
        Err(error) => refused(error.to_string()),
    }
}

pub(crate) fn refused(message: String) -> ffi::RunAllStepDto {
    ffi::RunAllStepDto {
        effect: ffi::RunAllEffectDto::Refused,
        sql: String::new(),
        label: String::new(),
        message,
    }
}

pub fn run_all_new() -> Box<RustRunAll> {
    Box::default()
}

pub fn run_all_active(run: &RustRunAll) -> bool {
    run.0.is_active()
}

pub fn run_all_can_stop(run: &RustRunAll) -> bool {
    run.0.can_stop()
}

pub fn run_all_start(
    run: &mut RustRunAll,
    statements: Vec<ffi::RunAllStatementDto>,
) -> ffi::RunAllStepDto {
    step(
        run.0.start(
            statements
                .into_iter()
                .map(|statement| RunAllStatement {
                    sql: statement.sql,
                    label: statement.label,
                })
                .collect(),
        ),
    )
}

pub fn run_all_report(
    run: &mut RustRunAll,
    reported: ffi::RunAllEventDto,
    stop_on_error: bool,
) -> ffi::RunAllStepDto {
    match event(reported) {
        Some(event) => step(run.0.report(event, stop_on_error)),
        None => refused("Unknown Run all event.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffi::{RunAllEffectDto as Effect, RunAllEventDto as Event};

    #[test]
    fn a_run_gives_its_statements_in_order_and_refuses_a_second_run() {
        let statement = |sql: &str| ffi::RunAllStatementDto {
            sql: sql.into(),
            label: sql.into(),
        };
        let mut run = run_all_new();
        let first = run_all_start(&mut run, vec![statement("one"), statement("two")]);
        assert!(first.effect == Effect::Submit && first.sql == "one");
        assert!(run_all_active(&run));
        assert!(run_all_start(&mut run, vec![statement("other")]).effect == Effect::Refused);
        let second = run_all_report(&mut run, Event::Succeeded, true);
        assert!(second.effect == Effect::Submit && second.sql == "two");
        assert!(run_all_report(&mut run, Event::Succeeded, true).effect == Effect::End);
        assert!(!run_all_active(&run));
    }
}
