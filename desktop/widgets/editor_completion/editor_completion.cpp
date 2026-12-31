#include "editor_completion.h"
#include "bridge/engine_adapter.h"
#include "design_system/menu/embedded_popup.h"
#include "design_system/metrics/metrics.h"
#include "design_system/select/select_popup.h"
#include "design_system/theme.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QAbstractItemView>
#include <QCompleter>
#include <QCoreApplication>
#include <QEvent>
#include <QFutureWatcher>
#include <QHash>
#include <QKeyEvent>
#include <QStandardItemModel>
#include <QTimer>
#include <QtConcurrent>
#include <cstdint>
namespace choscordb {
namespace {
void fitWholeRows(QAbstractItemView& popup, int rows) {
    const int missing = popup.sizeHintForRow(0) * rows - popup.viewport()->height();
    if (missing > 0)
        popup.resize(popup.width(), popup.height() + missing);
}
}
EditorCompletionController::EditorCompletionController(KindIcon kindIcon, QObject* parent)
    : QObject(parent), kindIcon_(std::move(kindIcon)), completer_(new QCompleter(this)),
      model_(new QStandardItemModel(this)), timer_(new QTimer(this)) {
    completer_->setModel(model_);
    completer_->setCompletionMode(QCompleter::UnfilteredPopupCompletion);
    completer_->setMaxVisibleItems(10);
    completer_->popup()->setObjectName("sqlCompletionPopup");
    completer_->popup()->setAccessibleName(tr("SQL suggestions"));
    timer_->setSingleShot(true);
    timer_->setInterval(EngineAdapter::completionDelayMs());
    connect(timer_, &QTimer::timeout, this, &EditorCompletionController::launch);
    connect(completer_, qOverload<const QModelIndex&>(&QCompleter::activated), this,
            &EditorCompletionController::accept);
}
void EditorCompletionController::dismiss() {
    ++generation_;
    completer_->popup()->hide();
}
void EditorCompletionController::cancel() {
    dismiss();
    timer_->stop();
    pending_ = false;
}
void EditorCompletionController::setEditor(SqlEditor* editor) {
    cancel();
    requested_ = false;
    for (const auto& connection : editorConnections_)
        disconnect(connection);
    editorConnections_.clear();
    if (editor_)
        editor_->removeEventFilter(this);
    editor_ = editor;
    completer_->setWidget(editor);
    design::detail::embedPopup(completer_->popup(), editor, false, false);
    if (!editor)
        return;
    editor->setAutoCompletionSource(QsciScintilla::AcsNone);
    editor->installEventFilter(this);
    editorConnections_.append(connect(editor, &SqlEditor::textChanged, this, [this] {
        if (!inserting_)
            requestCompletion(false);
    }));
    editorConnections_.append(connect(editor, &SqlEditor::cursorPositionChanged, this, [this] {
        if (!inserting_ &&
            quint64(editor_->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS)) != launchedCursor_)
            dismiss();
    }));
    editorConnections_.append(connect(editor, &QObject::destroyed, this, [this] {
        dismiss();
        design::detail::embedPopup(completer_->popup(), nullptr, false, false);
        timer_->stop();
        pending_ = false;
    }));
}
void EditorCompletionController::setCatalog(CompletionService service) {
    const bool awaiting = awaitedGeneration_ == generation_;
    if (awaiting && completer_->popup()->isVisible()) {
        awaitedGeneration_ = shownGeneration_ = ++generation_;
        service_ = std::move(service);
        pending_ = true;
        timer_->start(0);
        return;
    }
    const bool active = pending_ || awaiting || completer_->popup()->isVisible() ||
                        (busy_ && launchedGeneration_ == generation_);
    cancel();
    service_ = std::move(service);
    emit partialCatalog(false);
    if (active)
        requestCompletion(requested_);
}
void EditorCompletionController::requestCompletion(bool requested) {
    dismiss();
    requested_ = requested;
    pending_ = true;
    timer_->start(requested ? 0 : 60);
}
bool EditorCompletionController::eventFilter(QObject* watched, QEvent* event) {
    if (event->type() == QEvent::KeyPress && completer_->popup()->isVisible()) {
        const auto* keyEvent = static_cast<QKeyEvent*>(event);
        const auto key = keyEvent->key();
        if (watched == editor_ && keyEvent->modifiers() == Qt::NoModifier &&
            (key == Qt::Key_Up || key == Qt::Key_Down || key == Qt::Key_PageUp ||
             key == Qt::Key_PageDown)) {
            QKeyEvent navigation(QEvent::KeyPress, key, Qt::NoModifier);
            QCoreApplication::sendEvent(completer_->popup(), &navigation);
            event->accept();
            return true;
        }
        if ((key == Qt::Key_Return || key == Qt::Key_Enter || key == Qt::Key_Tab ||
             key == Qt::Key_Backtab) &&
            (key == Qt::Key_Backtab ||
             (keyEvent->modifiers() & ~Qt::KeypadModifier) != Qt::NoModifier)) {
            cancel();
            if (editor_)
                QCoreApplication::postEvent(editor_, keyEvent->clone());
            event->accept();
            return true;
        }
        if (key == Qt::Key_Return || key == Qt::Key_Enter || key == Qt::Key_Tab) {
            accept(completer_->popup()->currentIndex());
            event->accept();
            return true;
        }
        if (key == Qt::Key_Escape) {
            cancel();
            event->accept();
            return true;
        }
    }
    if (watched == editor_ &&
        (event->type() == QEvent::Hide || event->type() == QEvent::EnabledChange ||
         (event->type() == QEvent::KeyPress &&
          static_cast<QKeyEvent*>(event)->key() == Qt::Key_Escape))) {
        cancel();
    }
    return QObject::eventFilter(watched, event);
}
void EditorCompletionController::launch() {
    if (busy_)
        return;
    pending_ = false;
    if (!editor_ || !editor_->isVisible() || !editor_->isEnabled() || editor_->isReadOnly() ||
        editor_->isIoBusy() || !editor_->hasFocus() || editor_->hasSeveralCursors())
        return;
    const auto cursor = quint64(editor_->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS));
    launchedCursor_ = cursor;
    if (cursor != quint64(editor_->SendScintilla(QsciScintilla::SCI_GETANCHOR)) ||
        !CompletionService::sourceSupported(
            quint64(editor_->SendScintilla(QsciScintilla::SCI_GETLENGTH))))
        return;
    const auto source = editor_->text();
    launchedGeneration_ = generation_;
    const auto generation = generation_, revision = editor_->revision();
    const QPointer<SqlEditor> target = editor_;
    const auto service = service_;
    const bool requested = requested_;
    busy_ = true;
    auto* watcher = new QFutureWatcher<CompletionPage>(this);
    connect(watcher, &QFutureWatcher<CompletionPage>::finished, this,
            [this, watcher, target, generation, revision, cursor] {
                const auto page = watcher->result();
                watcher->deleteLater();
                busy_ = false;
                if (target && target == editor_ && generation == generation_ &&
                    revision == target->revision() && target->isEnabled() && target->isVisible() &&
                    target->hasFocus() && !target->isReadOnly() &&
                    cursor == quint64(target->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS)) &&
                    cursor == quint64(target->SendScintilla(QsciScintilla::SCI_GETANCHOR)) &&
                    (page.valid || !page.loads.isEmpty())) {
                    shownGeneration_ = generation;
                    shownRevision_ = revision;
                    present(page, cursor);
                }
                if (pending_)
                    timer_->start(0);
            });
    watcher->setFuture(QtConcurrent::run([service, source, cursor, requested] {
        return service.complete(source, cursor, requested);
    }));
}
void EditorCompletionController::present(const CompletionPage& page, quint64 cursor) {
    const bool awaiting = !page.loads.isEmpty();
    awaitedGeneration_ = awaiting ? generation_ : std::numeric_limits<quint64>::max();
    if (page.valid)
        showItems(page, cursor);
    else
        completer_->popup()->hide();
    if (awaiting)
        emit loadsNeeded(page.loads);
}
void EditorCompletionController::showItems(const CompletionPage& page, quint64 cursor) {
    emit partialCatalog(page.partial);
    const auto current =
        completer_->popup()->isVisible() ? completer_->popup()->currentIndex() : QModelIndex();
    const auto chosen = current.row() > 0 ? current.data(Qt::UserRole).toString() : QString();
    int selected = 0;
    model_->clear();
    QHash<QString, int> names;
    for (const auto& candidate : page.items)
        ++names[candidate.label];
    QHash<QString, QIcon> icons;
    const auto muted = design::resolvedThemeForWidget(*editor_).colors.textSubtle;
    for (const auto& candidate : page.items) {
        const auto& display =
            names.value(candidate.label) > 1 ? candidate.insertText : candidate.label;
        auto label = display.left(160);
        if (!label.isEmpty() && label.back().isHighSurrogate())
            label.chop(1);
        if (label.size() < display.size())
            label += "…";
        auto* item = new QStandardItem(label + "  ·  " + candidate.kind);
        item->setData(candidate.insertText, Qt::UserRole);
        auto icon = icons.constFind(candidate.kind);
        if (icon == icons.cend())
            icon =
                icons.insert(candidate.kind,
                             design::themedIcon(kindIcon_(candidate.kind), muted,
                                                design::dimension(design::Dimension::IconSmall)));
        item->setIcon(*icon);
        item->setToolTip(candidate.insertText.left(1024));
        if (!chosen.isEmpty() && candidate.insertText == chosen)
            selected = model_->rowCount();
        model_->appendRow(item);
    }
    shownStart_ = page.start;
    shownEnd_ = page.end;
    if (!model_->rowCount())
        completer_->popup()->hide();
    else {
        completer_->setCompletionPrefix({});
        const auto measure = [this](int message, unsigned long value, long at = 0) {
            return int(editor_->SendScintilla(message, value, at));
        };
        const int x = measure(QsciScintilla::SCI_POINTXFROMPOSITION, 0, long(cursor));
        const int y = measure(QsciScintilla::SCI_POINTYFROMPOSITION, 0, long(cursor));
        const int line = measure(QsciScintilla::SCI_LINEFROMPOSITION, cursor);
        const int height = measure(QsciScintilla::SCI_TEXTHEIGHT, line);
        design::detail::preparePopoverList(*completer_->popup());
        design::detail::prepareEmbeddedPopup(completer_->popup());
        completer_->complete(
            QRect(x, y, design::dimension(design::Dimension::CompletionPopupWidth), height));
        fitWholeRows(*completer_->popup(), qMin(model_->rowCount(), completer_->maxVisibleItems()));
        completer_->popup()->installEventFilter(this);
        completer_->popup()->setCurrentIndex(completer_->completionModel()->index(selected, 0));
    }
}
void EditorCompletionController::accept(const QModelIndex& index) {
    if (!editor_ || shownGeneration_ != generation_ || shownRevision_ != editor_->revision() ||
        !editor_->isEnabled() || editor_->isReadOnly() || editor_->isIoBusy() ||
        shownEnd_ != quint64(editor_->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS)) ||
        shownEnd_ != quint64(editor_->SendScintilla(QsciScintilla::SCI_GETANCHOR)))
        return;
    const auto insertion = index.data(Qt::UserRole).toString().toUtf8();
    const auto length = quint64(editor_->SendScintilla(QsciScintilla::SCI_GETLENGTH));
    if (shownStart_ > shownEnd_ || shownEnd_ > length ||
        !CompletionService::sourceSupported(length - (shownEnd_ - shownStart_) +
                                            quint64(insertion.size())))
        return;
    inserting_ = true;
    editor_->beginUndoAction();
    editor_->SendScintilla(QsciScintilla::SCI_SETTARGETSTART, long(shownStart_));
    editor_->SendScintilla(QsciScintilla::SCI_SETTARGETEND, long(shownEnd_));
    editor_->SendScintilla(QsciScintilla::SCI_REPLACETARGET,
                           static_cast<std::uintptr_t>(insertion.size()), insertion.constData());
    editor_->SendScintilla(QsciScintilla::SCI_GOTOPOS, long(shownStart_ + insertion.size()));
    editor_->endUndoAction();
    inserting_ = false;
    dismiss();
}
}
