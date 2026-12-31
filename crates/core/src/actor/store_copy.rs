use super::migration_target::{PROGRESS_INTERVAL, SourceReceiver};
use super::new_objects::{copy_failure, perform};
use super::script_restore::{Origin, Report, Restore, Target};
use super::*;
use crate::ExportId;
use crate::backup::ScriptProduct;

struct CopyReport<'a> {
    events: &'a EventSink,
    run: ExportId,
    records: u64,
    reported: Option<Instant>,
}

#[async_trait::async_trait]
impl Report for CopyReport<'_> {
    async fn records(&mut self, label: &str, (completed, total): (u64, u64), records: u64) {
        self.records += records;
        let recent = |at: Instant| at.elapsed() < PROGRESS_INTERVAL;
        if self.reported.is_some_and(recent) {
            return;
        }
        self.reported = Some(Instant::now());
        let event = Event::MigrationProgress {
            run: self.run,
            table: label.to_owned(),
            completed,
            total,
            rows: self.records,
        };
        send(self.events, event).await;
    }
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    run: ExportId,
    product: ScriptProduct,
    messages: SourceReceiver,
    stops: &Stops,
    events: &EventSink,
) -> bool {
    let mut report = CopyReport {
        events,
        run,
        records: 0,
        reported: None,
    };
    let mut target = Target::new(Restore {
        connection,
        product,
        origin: Origin::Copy(Some(messages)),
        stops,
        report: &mut report,
    });
    let mut ended = perform(target.objects.safety(), &mut target).await;
    let lost = ended.lost();
    let event = match ended.failure.take() {
        None => Event::MigrationFinished {
            run,
            tables: target.counts.len() as u64,
            rows: target.counts.iter().sum(),
            notes: Vec::new(),
        },
        Some(error) => Event::MigrationFailed {
            run,
            error: copy_failure(&ended, error, (&target.objects, "objects")),
        },
    };
    send(events, event).await;
    lost
}
