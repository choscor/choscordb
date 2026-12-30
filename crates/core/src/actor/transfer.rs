use super::*;
use crate::migration::{SourceMessage, plan::Product};

pub(crate) enum Transfer {
    ExportTables {
        export: crate::ExportId,
        targets: Vec<crate::TableExportTarget>,
        cancellation: choscordb_export::Cancellation,
    },
    ImportTable {
        import: crate::ExportId,
        request: Box<crate::TableImportRequest>,
        cancellation: choscordb_export::Cancellation,
    },
    RunSqlFile {
        run: crate::ExportId,
        request: crate::SqlFileRun,
        cancellation: choscordb_export::Cancellation,
    },
    Backup {
        run: crate::ExportId,
        request: Box<crate::BackupRequest>,
        cancellation: choscordb_export::Cancellation,
        profile: Option<Arc<crate::profiles::ProfileBackup>>,
    },
    Migration(Migration),
}

pub(crate) enum Migration {
    Out {
        product: Product,
        request: crate::MigrationRequest,
        cancellation: choscordb_export::Cancellation,
        sender: mpsc::Sender<Result<SourceMessage>>,
    },
    In {
        run: crate::ExportId,
        products: (Product, Product),
        messages: mpsc::Receiver<Result<SourceMessage>>,
        cancellation: choscordb_export::Cancellation,
    },
}

async fn migrate(
    connection: &mut dyn Connection,
    side: Migration,
    stops: impl Fn(choscordb_export::Cancellation) -> Stops,
    events: &EventSink,
) -> bool {
    match side {
        Migration::Out {
            product,
            request,
            cancellation,
            sender,
        } => {
            migration_source::run(connection, product, &request, &stops(cancellation), sender).await
        }
        Migration::In {
            run,
            products,
            messages,
            cancellation,
        } => {
            let stops = stops(cancellation);
            migration_target::run(connection, run, products, messages, &stops, events).await
        }
    }
}

pub(super) async fn run(
    connection: &mut dyn Connection,
    transfer: Transfer,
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
    match transfer {
        Transfer::ExportTables {
            export,
            targets,
            cancellation,
        } => table_export::run(connection, export, targets, &stops(cancellation), events).await,
        Transfer::ImportTable {
            import,
            request,
            cancellation,
        } => table_import::run(connection, import, *request, &stops(cancellation), events).await,
        Transfer::RunSqlFile {
            run,
            request,
            cancellation,
        } => sql_file::run(connection, run, request, &stops(cancellation), events).await,
        Transfer::Backup {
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
        Transfer::Migration(side) => migrate(connection, side, stops, events).await,
    }
}
