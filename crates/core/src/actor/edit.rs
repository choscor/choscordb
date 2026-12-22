use super::*;

pub(super) struct Edit {
    pub batch: EditBatch,
    pub history: Option<crate::query_history::Ticket>,
    pub request_token: u64,
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    id: ConnectionId,
    work: Edit,
    shutdown: &mut watch::Receiver<bool>,
    events: &EventSink,
) -> bool {
    let Edit {
        batch,
        mut history,
        request_token,
    } = work;
    let outcome = crate::edit_outcome::apply(connection, batch, shutdown).await;
    if let Some(history) = &mut history {
        history.bind_events(events.clone());
        match &outcome {
            Ok(summary) => {
                let rows = summary.affected_rows.iter().sum();
                history
                    .finish(crate::HistoryStatus::Completed, Some(rows))
                    .await;
            }
            Err(error) => history.fail(error.kind).await,
        }
    }
    let lost = outcome.as_ref().is_err_and(crate::operation::session_lost);
    let event = match outcome {
        Ok(summary) => Event::EditApplied {
            connection: id,
            request_token,
            summary,
        },
        Err(error) => Event::EditFailed {
            connection: id,
            request_token,
            error,
        },
    };
    send(events, event).await;
    lost
}
