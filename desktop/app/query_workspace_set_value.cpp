#include "app/query_workspace.h"
#include "app/query_workspace_p.h"
#include "bridge/document_io.h"
#include "bridge/engine_adapter.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/save_file_dialog/save_file_dialog.h"
#include "models/result_table_model.h"

#include <QAction>
#include <QClipboard>
#include <QFileDialog>
#include <QFutureWatcher>
#include <QGuiApplication>
#include <QLocale>
#include <QMenu>
#include <QPointer>
#include <QTableView>

namespace choscordb {
void QueryWorkspace::appendSetValueMenu(QMenu& menu, const QPersistentModelIndex& clicked,
                                        bool current) {
    const bool writable = current && clicked.isValid() && queryConnection_ &&
                          model_->cellWritable(clicked.row(), clicked.column());
    auto* setValue = menu.addMenu(tr("Set value"));
    setValue->setObjectName("setValueMenu");
    setValue->setToolTipsVisible(true);
    auto* setNull = gridAction(GridCommand::SetNull);
    setValue->menuAction()->setEnabled(writable || setNull->isEnabled());
    if (!setValue->menuAction()->isEnabled())
        setValue->menuAction()->setToolTip(tr("This cell cannot take a new value."));
    setValue->addAction(setNull);
    for (const auto& kind :
         EngineAdapter::setValueKinds(driverForConnection(queryConnection_.value_or(0)))) {
        if (kind.code == QLatin1String("null"))
            continue;
        auto* action = setValue->addAction(kind.label);
        action->setObjectName(QStringLiteral("setValue_") + kind.code);
        action->setEnabled(writable);
        connect(action, &QAction::triggered, this,
                [this, clicked, code = kind.code] { setCellValue(clicked, code); });
    }
    const auto type = clicked.isValid() && clicked.column() < model_->columnCount()
                          ? model_->columns()[clicked.column()].databaseType
                          : QString();
    setValue->addSeparator();
    auto* load = setValue->addAction(tr("Load from file…"));
    load->setObjectName("loadCellFile");
    load->setEnabled(writable && EngineAdapter::gridBinaryColumn(type));
    if (!load->isEnabled())
        load->setToolTip(tr("Only an editable binary column can take a file."));
    connect(load, &QAction::triggered, this, [this, clicked] { loadCellFile(clicked); });
}
void QueryWorkspace::appendSaveValueAction(QMenu& menu, const QPersistentModelIndex& clicked,
                                           bool current) {
    const auto value = current && clicked.isValid() ? model_->cellValue(clicked) : std::nullopt;
    auto* save = menu.addAction(tr("Save value to file…"));
    save->setObjectName("saveCellFile");
    const auto* deferred = value ? std::get_if<DeferredValue>(&*value) : nullptr;
    save->setEnabled(
        value && (std::holds_alternative<QByteArray>(*value) || (deferred && !deferred->fallback)));
    if (!save->isEnabled())
        save->setToolTip(tr("Only a binary value can be saved to a file."));
    connect(save, &QAction::triggered, this, [this, clicked] { saveCellFile(clicked); });
}
void QueryWorkspace::setCellValue(const QPersistentModelIndex& index, const QString& kind) {
    if (!index.isValid() || index.model() != model_ || !queryConnection_)
        return;
    const auto type = model_->columns()[index.column()].databaseType;
    const auto choice = EngineAdapter::gridSetValue(kind, driverForConnection(*queryConnection_),
                                                    type, model_->inserted()[index.row()],
                                                    model_->columnNullable(index.column()));
    if (!choice.error.isEmpty()) {
        reportBlocked(choice.error);
        return;
    }
    bool staged = false;
    if (choice.outcome == QLatin1String("omit")) {
        staged = model_->omitInsertedCell(index);
    } else if (choice.outcome == QLatin1String("expression")) {
        staged = model_->stageCell(index, Cell{}, choice.expression, choice.text);
    } else if (choice.outcome == QLatin1String("null")) {
        staged = model_->stageCell(index, Cell{});
    } else {
        QString error;
        auto parsed = EngineAdapter::parseGridEditValue(driverForConnection(*queryConnection_),
                                                        type, choice.text, &error);
        if (!parsed) {
            reportFailure(tr("Could not change the cell"), error, RecoveryHint::CheckValue);
            return;
        }
        staged = model_->stageCell(index, std::move(*parsed));
    }
    if (!staged)
        reportBlocked(
            tr("The cell cannot take this value. Discard other staged edits and try again."));
}
void QueryWorkspace::pasteCells(const QModelIndex& target) {
    if (!cellEditEligible(target))
        return;
    int top = target.row(), left = target.column(), rows = 1, columns = 1;
    if (const auto selection = widgets_.grid->selectionModel()->selection();
        selection.size() == 1 && selection.first().contains(target)) {
        const auto& range = selection.first();
        top = range.top();
        left = range.left();
        rows = range.height();
        columns = range.width();
    }
    const auto plan =
        EngineAdapter::gridPastePlan(QGuiApplication::clipboard()->text(), top, left, rows, columns,
                                     model_->rowCount(), model_->columnCount());
    if (!plan.error.isEmpty()) {
        reportFailure(tr("Could not paste"), plan.error, RecoveryHint::CheckValue);
        return;
    }
    std::vector<ResultTableModel::StagedCell> cells;
    cells.reserve(static_cast<std::size_t>(plan.cells.size()));
    for (const auto& cell : plan.cells) {
        QString error;
        auto value = EngineAdapter::parseGridEditValue(
            driverForConnection(queryConnection_.value_or(0)),
            model_->columns()[static_cast<std::size_t>(cell.column)].databaseType, cell.text,
            &error);
        if (!value) {
            const auto name =
                model_->headerData(cell.column, Qt::Horizontal, ResultTableModel::HeaderNameRole);
            reportFailure(
                tr("Could not paste into row %1, column %2").arg(cell.row + 1).arg(name.toString()),
                error, RecoveryHint::CheckValue);
            return;
        }
        cells.push_back({cell.row, cell.column, std::move(*value)});
    }
    if (const auto error = model_->stageCells(std::move(cells), GridHistoryAction::Paste);
        !error.isEmpty())
        reportBlocked(error);
}
void QueryWorkspace::loadCellFile(const QPersistentModelIndex& index) {
    const auto path =
        QFileDialog::getOpenFileName(widgets_.dialogParent, tr("Load value from file"));
    if (path.isEmpty())
        return;
    auto* watcher = new QFutureWatcher<DocumentIoResult>(this);
    connect(watcher, &QFutureWatcher<DocumentIoResult>::finished, this, [this, watcher, index] {
        watcher->deleteLater();
        auto result = watcher->result();
        if (!result.error.isEmpty()) {
            reportFailure(tr("Could not load the value"), result.error, RecoveryHint::CheckFile);
            return;
        }
        if (!index.isValid() || !model_->stageCell(index, std::move(result.bytes)))
            reportBlocked(
                tr("The cell cannot take this value. Discard other staged edits and try again."));
    });
    watcher->setFuture(DocumentIo().readCell(path));
}
void QueryWorkspace::saveCellFile(const QPersistentModelIndex& index) {
    const auto value = index.isValid() ? model_->cellValue(index) : std::nullopt;
    const auto* bytes = value ? std::get_if<QByteArray>(&*value) : nullptr;
    const auto* deferred = value ? std::get_if<DeferredValue>(&*value) : nullptr;
    if (!bytes && (!deferred || deferred->fallback))
        return;
    if (deferred && query_ && valueSaves_.contains({*query_, deferred->handle})) {
        reportBlocked(tr("This value is still saving. Wait until it is saved."));
        return;
    }
    const auto path = design::chooseSaveFile(widgets_.dialogParent, tr("Save value to file"), {},
                                             {}, design::ReplaceQuestion::InPicker);
    if (path.isEmpty())
        return;
    if (deferred) {
        if (!query_) {
            reportFailure(tr("Could not save the value"), tr("The result is no longer available."),
                          RecoveryHint::RetryQuery);
            return;
        }
        if (const auto error = adapter_->saveValueToFile(*query_, deferred->handle, path);
            !error.isEmpty()) {
            reportFailure(tr("Could not save the value"), error, RecoveryHint::CheckFile);
            return;
        }
        valueSaves_.insert({*query_, deferred->handle}, path);
        return;
    }
    auto* watcher = new QFutureWatcher<DocumentIoResult>(this);
    connect(watcher, &QFutureWatcher<DocumentIoResult>::finished, this,
            [this, watcher, path, size = bytes->size()] {
                watcher->deleteLater();
                const auto result = watcher->result();
                reportValueSaved(size, path, result.error);
            });
    watcher->setFuture(DocumentIo().writeCell(path, *bytes));
}
void QueryWorkspace::reportValueSaved(qint64 bytes, const QString& path, const QString& error) {
    if (error.isEmpty())
        reportDone(tr("Value saved"),
                   tr("Saved %1 bytes to %2.").arg(QLocale().toString(bytes), path));
    else
        reportFailure(tr("Could not save the value"), error, RecoveryHint::CheckFile);
}
void QueryWorkspace::handleValueSaveEvent(const BridgeEvent& event) {
    const auto kind = query_workspace_detail::text(event.kind);
    if (kind != QLatin1String("value_saved") && kind != QLatin1String("value_save_failed"))
        return;
    const auto path = valueSaves_.take({event.id, event.value_handle});
    if (path.isEmpty())
        return;
    reportValueSaved(qint64(event.total_bytes), path,
                     kind == QLatin1String("value_saved")
                         ? QString{}
                         : query_workspace_detail::text(event.error));
}
}
