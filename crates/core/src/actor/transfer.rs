use super::*;

pub(super) async fn run(
    connection: &mut dyn Connection,
    command: Command,
    backup_target: &crate::BackupTarget,
    shutdown: &watch::Receiver<bool>,
    grace: Duration,
    events: &EventSink,
) -> bool {
    let stops = |cancellation| Stops {
        cancellation,
        shutdown: shutdown.clone(),
        grace,
    };
    match command {
        Command::ExportTables {
            export,
            targets,
            cancellation,
        } => table_export::run(connection, export, targets, &stops(cancellation), events).await,
        Command::ImportTable {
            import,
            request,
            cancellation,
        } => table_import::run(connection, import, *request, &stops(cancellation), events).await,
        Command::RunSqlFile {
            run,
            request,
            cancellation,
        } => sql_file::run(connection, run, request, &stops(cancellation), events).await,
        Command::Backup {
            run,
            request,
            cancellation,
            profile,
        } => {
            let source = (backup_target, profile.as_deref());
            backup::run(
                connection,
                source,
                run,
                *request,
                &stops(cancellation),
                events,
            )
            .await
        }
        _ => false,
    }
}
