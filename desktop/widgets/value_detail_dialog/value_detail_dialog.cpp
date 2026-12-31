#include "widgets/value_detail_dialog/value_detail_dialog.h"
#include "bridge/engine_adapter.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/focus_indicator.h"
#include "design_system/status_line/status_line.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include "models/value_preview_model.h"
#include "widgets/value_preview_dialog/value_preview_dialog.h"
#include <QCloseEvent>
#include <QFutureWatcher>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLabel>
#include <QPushButton>
#include <QScrollBar>
#include <QTableView>
#include <QVBoxLayout>
#include <QtConcurrent>
#include <algorithm>
#include <utility>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
int initialValueColumnWidth() {
    return 3 * design::dimension(design::Dimension::TableColumn);
}
}
ValueDetailDialog::ValueDetailDialog(EngineAdapter* adapter, QWidget* parent)
    : DialogShell(parent), adapter_(adapter), model_(new ValuePreviewModel(this)),
      table_(new QTableView(this)) {
    setObjectName("valueDetail");
    setWindowTitle(tr("Value detail"));
    setModal(false);
    resize(design::dialogInitialSize(design::DialogSize::Detail));
    configureTable();
    auto* sections = createSections();
    auto* heading = new design::Text(tr("Value detail"), sections);
    heading->setTextStyle(design::TextStyle::Headline);
    sections->headerLayout()->addWidget(heading);
    auto* dismiss = sections->addDismissButton(tr("Close value detail"));
    dismiss->setObjectName("valueDismiss");
    connect(dismiss, &QPushButton::clicked, this, &ValueDetailDialog::reject);
    auto* body = sections->bodyLayout();
    body->addWidget(createDescription(
        tr("Inspect a bounded window of a large text or binary value."), sections));
    body->addWidget(table_, 1);
    statusLine_ = sections->addStatusLine();
    statusLine_->setObjectName("valueStatusLine");
    status_ = statusLine_->findChild<QLabel*>("statusMessage");
    status_->setObjectName("valueStatus");
    retry_ = sections->addAction(design::DialogActionRole::Utility, tr("Retry"));
    retry_->setObjectName("valueRetry");
    retry_->hide();
    previous_ = sections->addAction(design::DialogActionRole::Utility, tr("Previous"));
    previous_->setObjectName("valuePrevious");
    previous_->setDesignIcon(design::Icon::CaretLeft);
    next_ = sections->addAction(design::DialogActionRole::Utility, tr("Next"));
    next_->setObjectName("valueNext");
    next_->setDesignIcon(design::Icon::CaretRight);
    preview_ = sections->addAction(design::DialogActionRole::Utility, tr("Preview"));
    preview_->setObjectName("valuePreviewOpen");
    connect(preview_, &QPushButton::clicked, this, &ValueDetailDialog::startPreview);
    auto* close = sections->addAction(design::DialogActionRole::Dismiss, tr("Close"));
    close->setObjectName("valueClose");
    connect(close, &QPushButton::clicked, this, &ValueDetailDialog::reject);
    connect(previous_, &QPushButton::clicked, this, &ValueDetailDialog::previousChunk);
    connect(retry_, &QPushButton::clicked, this, [this] { load(window_.current()); });
    connect(table_->verticalScrollBar(), &QScrollBar::valueChanged, this,
            [this] { sizeVisibleColumns(); });
    connect(next_, &QPushButton::clicked, this, [this] { load(window_.following()); });
    connect(adapter, &EngineAdapter::eventReady, this, &ValueDetailDialog::handleEvent);
    connect(adapter, &EngineAdapter::valueChunkSubmissionFailed, this,
            [this](quint64 query, quint64 handle, quint64 offset, const QString& error) {
                if (previewing_ && query_ == query && handle_ == handle &&
                    collected_.offset() == offset) {
                    previewing_ = false;
                    fail(error);
                } else if (window_.view().loading && query_ == query && handle_ == handle &&
                           window_.view().offset == offset)
                    fail(error);
            });
    updateActions();
    design::returnLostFocus(this, table_);
}
void ValueDetailDialog::configureTable() {
    table_->setObjectName("valuePreview");
    table_->setAccessibleName(tr("Value content"));
    table_->setTabKeyNavigation(false);
    table_->setModel(model_);
    table_->setWordWrap(false);
    table_->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table_->horizontalHeader()->setStretchLastSection(false);
    table_->horizontalHeader()->setDefaultAlignment(Qt::AlignLeft | Qt::AlignVCenter);
    table_->verticalHeader()->setSectionResizeMode(QHeaderView::Fixed);
}
ValueDetailDialog::~ValueDetailDialog() {
    dropChunk();
}
void ValueDetailDialog::openValue(quint64 query, quint64 handle, const QString& type,
                                  std::optional<quint64> length) {
    if (query_ == query && handle_ == handle) {
        show();
        raise();
        activateWindow();
        return;
    }
    clearValue();
    query_ = query;
    handle_ = handle;
    type_ = type;
    window_ = ValueWindow(length.value_or(0));
    setWindowTitle(type.isEmpty() ? tr("Value detail")
                                  : tr("Value detail · %1").arg(type.left(128)));
    show();
    load(window_.current());
}
QString ValueDetailDialog::openInlineValue(QByteArray bytes, const QString& type, bool binary) {
    clearValue();
    if (auto error = EngineAdapter::valueDetailError(quint64(bytes.size())); !error.isEmpty())
        return error;
    inlineBytes_ = std::move(bytes);
    type_ = type;
    inlineMode_ = true;
    inlineBinary_ = binary;
    window_ = ValueWindow(static_cast<quint64>(inlineBytes_.size()));
    setWindowTitle(type.isEmpty() ? tr("Value detail")
                                  : tr("Value detail · %1").arg(type.left(128)));
    show();
    load(window_.current());
    return {};
}
void ValueDetailDialog::dropChunk() {
    model_->clear();
    if (lease_) {
        const auto lease = *lease_;
        lease_.reset();
        if (adapter_)
            adapter_->releasePageLease(lease);
    }
}
void ValueDetailDialog::clearValue() {
    query_.reset();
    inlineMode_ = false;
    inlineBinary_ = false;
    inlineBytes_.clear();
    previewing_ = false;
    previewBytes_.clear();
    type_.clear();
    dropChunk();
    window_ = ValueWindow();
    statusLine_->clearReport();
    retry_->hide();
    updateActions();
    hide();
}
void ValueDetailDialog::closeEvent(QCloseEvent* event) {
    clearValue();
    QDialog::closeEvent(event);
}
void ValueDetailDialog::reject() {
    clearValue();
    QDialog::reject();
}
void ValueDetailDialog::sizeVisibleColumns() {
    const int first = std::max(0, table_->rowAt(0));
    int width = table_->columnWidth(1);
    for (int row = first; row < std::min(first + 32, model_->rowCount()); ++row)
        width = std::max(width, table_->fontMetrics().horizontalAdvance(
                                    model_->data(model_->index(row, 1)).toString()) +
                                    2 * design::spacing(design::Spacing::Three));
    const int available = table_->viewport()->width() - table_->columnWidth(0);
    table_->setColumnWidth(1, std::max(width, available));
}
void ValueDetailDialog::previousChunk() {
    load(inlineMode_ ? window_.precedingWithin(inlineBytes_, !inlineBinary_) : window_.preceding());
}
void ValueDetailDialog::load(std::optional<ValueRequest> request) {
    if (!request || (!query_ && !inlineMode_))
        return;
    retry_->hide();
    dropChunk();
    if (inlineMode_) {
        const auto bytes = inlineBytes_.mid(static_cast<qsizetype>(request->offset),
                                            static_cast<qsizetype>(request->maxBytes));
        const auto total = static_cast<quint64>(inlineBytes_.size());
        const auto step = window_.received(request->offset, total, bridge_detail::byteView(bytes),
                                           !inlineBinary_);
        if (!step.error.isEmpty() ||
            !model_->setChunk(bytes, request->offset, total, inlineBinary_)) {
            fail(step.error);
            return;
        }
        showChunk(inlineBinary_);
        return;
    }
    statusLine_->showProgress(tr("Loading bytes at offset %1…").arg(request->offset));
    updateActions();
    if (adapter_)
        adapter_->loadValueChunk(*query_, handle_, request->offset, request->maxBytes);
    else
        fail(tr("The connection is no longer available."));
}
void ValueDetailDialog::showChunk(bool binary) {
    window_.show(model_->nextOffset());
    statusLine_->showInfo(
        tr("%1 · %2").arg(window_.range(), binary ? tr("Hexadecimal") : tr("Escaped UTF-8 text")));
    table_->scrollToTop();
    table_->setColumnWidth(1, initialValueColumnWidth());
    sizeVisibleColumns();
    updateActions();
}
void ValueDetailDialog::fail(const QString& error) {
    window_.failed();
    statusLine_->showError(
        EngineAdapter::failureMessage(tr("Could not load the value"), error, RecoveryHint::Retry));
    retry_->show();
    updateActions();
}
void ValueDetailDialog::startPreview() {
    if ((!query_ && !inlineMode_) || window_.view().loading || previewing_)
        return;
    if (inlineMode_) {
        finishPreview(inlineBytes_, inlineBinary_);
        return;
    }
    if (const auto error = EngineAdapter::valuePreviewError(window_.view().total);
        !error.isEmpty()) {
        statusLine_->showError(error);
        return;
    }
    previewing_ = true;
    previewBytes_.clear();
    collected_ = ValueCollection();
    updateActions();
    requestPreviewChunk();
}
void ValueDetailDialog::requestPreviewChunk() {
    statusLine_->showProgress(tr("Loading the value for the preview: %1 of %2 bytes…")
                                  .arg(collected_.offset())
                                  .arg(window_.view().total));
    if (adapter_ && query_)
        adapter_->loadValueChunk(*query_, handle_, collected_.offset());
    else {
        previewing_ = false;
        fail(tr("The connection is no longer available."));
    }
}
void ValueDetailDialog::handlePreviewChunk(const BridgeEvent& event) {
    const auto kind = fromRust(event.kind);
    if (kind == "value_chunk_failed") {
        previewing_ = false;
        fail(fromRust(event.error));
        return;
    }
    if (kind != "value_chunk")
        return;
    if (event.has_lease && adapter_)
        adapter_->releasePageLease(event.lease_id);
    if (const auto error = EngineAdapter::valuePreviewError(event.total_bytes); !error.isEmpty()) {
        previewing_ = false;
        previewBytes_.clear();
        statusLine_->showError(error);
        updateActions();
        return;
    }
    const auto step =
        collected_.received(event.chunk_offset, event.chunk_bytes.size(), event.total_bytes);
    if (!step.error.isEmpty()) {
        previewing_ = false;
        previewBytes_.clear();
        fail(step.error);
        return;
    }
    previewBytes_.append(reinterpret_cast<const char*>(event.chunk_bytes.data()),
                         static_cast<qsizetype>(event.chunk_bytes.size()));
    if (!step.complete) {
        requestPreviewChunk();
        return;
    }
    previewing_ = false;
    statusLine_->clearReport();
    finishPreview(std::exchange(previewBytes_, {}), fromRust(event.chunk_kind) == "binary");
}
void ValueDetailDialog::finishPreview(const QByteArray& bytes, bool binary) {
    previewing_ = true;
    updateActions();
    auto* watcher = new QFutureWatcher<ValuePreview>(this);
    connect(watcher, &QFutureWatcher<ValuePreview>::finished, this, [this, watcher, bytes] {
        watcher->deleteLater();
        previewing_ = false;
        auto* dialog = new ValuePreviewDialog(watcher->result(), bytes, this);
        dialog->open();
        updateActions();
    });
    watcher->setFuture(QtConcurrent::run([bytes, binary, type = type_] {
        return EngineAdapter::valuePreview(bytes, binary, type);
    }));
}
void ValueDetailDialog::handleEvent(const BridgeEvent& event) {
    if (previewing_ && query_ && event.id == *query_ && event.value_handle == handle_ &&
        event.chunk_offset == collected_.offset()) {
        handlePreviewChunk(event);
        return;
    }
    if (!window_.view().loading || !query_ || event.id != *query_ ||
        event.value_handle != handle_ || event.chunk_offset != window_.view().offset)
        return;
    const auto kind = fromRust(event.kind);
    if (kind == "value_chunk_failed") {
        fail(fromRust(event.error));
        return;
    }
    if (kind != "value_chunk")
        return;
    const bool binary = fromRust(event.chunk_kind) == "binary";
    const auto step =
        window_.received(event.chunk_offset, event.total_bytes,
                         {event.chunk_bytes.data(), event.chunk_bytes.size()}, !binary);
    if (step.error.isEmpty() && step.next) {
        load(step.next);
        return;
    }
    if (!step.error.isEmpty() ||
        !model_->setChunk(QByteArray(reinterpret_cast<const char*>(event.chunk_bytes.data()),
                                     static_cast<qsizetype>(event.chunk_bytes.size())),
                          event.chunk_offset, event.total_bytes, binary)) {
        fail(step.error);
        return;
    }
    if (!adapter_ || !adapter_->retainTransfer(event.lease_id, model_->residentBytes())) {
        model_->clear();
        fail(tr("The value preview exceeds the available memory budget."));
        return;
    }
    lease_ = event.lease_id;
    showChunk(binary);
}
void ValueDetailDialog::updateActions() {
    const bool available = query_.has_value() || inlineMode_;
    const auto window = window_.view();
    previous_->setEnabled(available && window.has_previous);
    preview_->setEnabled(available && !window.loading && !previewing_);
    next_->setEnabled(available && window.has_next);
}
}
