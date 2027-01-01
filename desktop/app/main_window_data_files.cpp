#include "app/main_window.h"
#include "app/query_workspace.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/toast_region/toast_region.h"
#include "widgets/document_io/local_files.h"
#include "widgets/driver_engine/driver_engine_dialog.h"
#include <QDragEnterEvent>
#include <QFileDialog>
#include <utility>

namespace choscordb {
namespace {
QString openingText(const DataFile& file) {
    return MainWindow::tr("Opening %1").arg(file.profile.name);
}
void finishOpening(QWidget* window, const DataFile& file) {
    if (auto* toast = windowToast(window))
        toast->clearProgress(openingText(file));
}
}
void MainWindow::connectDataFiles() {
    setAcceptDrops(true);
    connect(workspace_, &QueryWorkspace::connectionReady, this,
            [this](quint64) { showOpenedDataFiles(); });
    connect(workspace_->adapter(), &EngineAdapter::eventReady, this,
            [this](const BridgeEvent& event) {
                if (event.kind == "connection_failed")
                    showOpenedDataFiles();
            });
    connect(workspace_, &QueryWorkspace::activityChanged, this, [this](bool busy) {
        if (!busy)
            showOpenedDataFiles();
    });
}

void MainWindow::chooseDataFiles() {
    openDataFiles(QFileDialog::getOpenFileNames(
        this, tr("Open data file"), {},
        tr("Data files (%1);;All files (*)").arg(EngineAdapter::dataFilePatterns())));
}

void MainWindow::openDataFiles(const QStringList& paths) {
    QList<DataFile> files;
    for (const auto& failure : std::exchange(dataFileFailures_, {}))
        clearNotice(failure);
    for (const auto& path : paths) {
        auto file = EngineAdapter::dataFile(path);
        if (file.error.isEmpty())
            files.append(std::move(file));
        else
            reportDataFileFailure(path, file.error);
    }
    browseDataFiles(files, true);
}

bool MainWindow::browseDataFiles(const QList<DataFile>& files, bool show) {
    if (files.isEmpty())
        return false;
    const auto driver = files.first().profile.driver;
    if (!workspace_->adapter()->driverEngine(driver).action.isEmpty()) {
        auto* dialog =
            new DriverEngineDialog(workspace_->adapter(), driver, tr("Get the DuckDB engine"),
                                   tr("ChoscorDB reads CSV and Parquet files with DuckDB."), this);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        connect(dialog, &QDialog::accepted, this,
                [this, files, show] { browseDataFiles(files, show); });
        dialog->open();
        return false;
    }
    for (const auto& file : files) {
        const auto& id = file.profile.id;
        dataFiles_.insert(id, file);
        if (show && !openingDataFiles_.contains(id)) {
            openingDataFiles_.append(id);
            if (auto* toast = windowToast(this))
                toast->showProgress(openingText(file), tr("Reading the rows…"));
        }
        if (!selectedProfileIds_.contains(id))
            browseProfile(file.profile);
    }
    showOpenedDataFiles();
    return true;
}

bool MainWindow::reopenDataFile(const QString& path) {
    const auto file = EngineAdapter::dataFile(path);
    if (file.error.isEmpty())
        return browseDataFiles({file}, false) && selectedProfileIds_.contains(file.profile.id);
    reportDataFileFailure(path, file.error);
    return false;
}

void MainWindow::reportDataFileFailure(const QString& path, const QString& error) {
    dataFileFailures_.append(EngineAdapter::failureMessage(tr("Could not open %1").arg(path), error,
                                                           RecoveryHint::CheckFile));
    reportError(dataFileFailures_.constLast());
}

void MainWindow::showOpenedDataFiles() {
    for (const auto& id : QStringList(openingDataFiles_)) {
        const auto live = workspace_->liveConnectionForProfile(id);
        if (!live && !pendingBrowseProfiles_.contains(id)) {
            openingDataFiles_.removeOne(id);
            finishOpening(this, dataFiles_.value(id));
            continue;
        }
        if (!live || !workspace_->navigationAllowed())
            return;
        openingDataFiles_.removeOne(id);
        const auto file = dataFiles_.value(id);
        finishOpening(this, file);
        openObjectTab(live->id, file.object, file.label, "view", {},
                      EngineAdapter::objectKindTraits("data").detailPane);
    }
}

void MainWindow::dragEnterEvent(QDragEnterEvent* event) {
    if (documentsEditable_ && !dataFiles(*event->mimeData()).isEmpty())
        event->acceptProposedAction();
}

void MainWindow::dropEvent(QDropEvent* event) {
    const auto files = dataFiles(*event->mimeData());
    if (files.isEmpty())
        return;
    event->acceptProposedAction();
    activateWindow();
    openDataFiles(files);
}
}
