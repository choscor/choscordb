#include "app/workspace_recovery.h"
#include "app/object_explorer.h"
#include "app/object_kind_icon.h"
#include "app/object_tab_title.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "design_system/icons.h"
#include "design_system/theme.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QTabBar>
#include <QTabWidget>
#include <utility>
namespace choscordb {
using Event = WorkspaceRecoveryState::Event;
using Effect = WorkspaceRecoveryState::Effect;
WorkspaceRecoveryController::WorkspaceRecoveryController(QTabWidget* tabs,
                                                         std::function<SqlEditor*()> addEditor,
                                                         QObject* parent)
    : QObject(parent), tabs_(tabs), addEditor_(std::move(addEditor)) {
    qRegisterMetaType<QList<SavedWorkspaceTab>>();
    debounce_.setSingleShot(true);
    debounce_.setInterval(EngineAdapter::recoverySaveDelayMs());
    connect(&debounce_, &QTimer::timeout, this, &WorkspaceRecoveryController::flush);
    connect(tabs_->tabBar(), &QTabBar::tabMoved, this, &WorkspaceRecoveryController::changed);
    connect(tabs_, &QTabWidget::currentChanged, this, &WorkspaceRecoveryController::changed);
    for (int i = 0; i < tabs_->count(); ++i)
        watchEditor(qobject_cast<SqlEditor*>(tabs_->widget(i)));
}
void WorkspaceRecoveryController::setObjectFactory(
    std::function<QWidget*(const SavedWorkspaceTab&)> factory) {
    objectFactory_ = std::move(factory);
}
WorkspaceRecoveryState::Step
WorkspaceRecoveryController::step(WorkspaceRecoveryState::Event event) {
    return state_.step(event, isFileBusy());
}
void WorkspaceRecoveryController::fire(Event event) {
    const auto next = step(event);
    if (!next.allowed)
        return;
    syncEnabled();
    perform(next.effect);
}
void WorkspaceRecoveryController::perform(Effect effect) {
    if (effect == Effect::RequestRestore) {
        pending_ = nextRequestToken();
        emit restoreTabsRequested(pending_);
    } else if (effect == Effect::ScheduleSave) {
        debounce_.start();
    } else if (effect == Effect::SendSave) {
        sendSave();
    } else if (effect == Effect::ReportUnrestored) {
        emit errorOccurred(tr("Recovery has not completed. %1")
                               .arg(EngineAdapter::recoveryHint(RecoveryHint::RetryRecovery)),
                           isClosing());
    } else if (effect == Effect::Close) {
        QTimer::singleShot(0, this, [this] {
            if (state_.status().can_close)
                emit closeReady();
        });
    }
}
void WorkspaceRecoveryController::syncEnabled() {
    const bool enabled = state_.status().editable;
    tabs_->setEnabled(enabled);
    emit mutationEnabled(enabled);
}
bool WorkspaceRecoveryController::isFileBusy() const {
    for (int i = 0; i < tabs_->count(); ++i)
        if (const auto* editor = qobject_cast<SqlEditor*>(tabs_->widget(i));
            editor && editor->isIoBusy())
            return true;
    return false;
}
void WorkspaceRecoveryController::start() {
    fire(Event::Start);
}
void WorkspaceRecoveryController::watchEditor(SqlEditor* editor) {
    if (!editor || editor->property("recoveryWatched").toBool())
        return;
    editor->setProperty("recoveryWatched", true);
    if (editor->property("documentId").toString().isEmpty())
        editor->setProperty("documentId", EngineAdapter::newDocumentId());
    connect(editor, &SqlEditor::profileAssociationChanged, this,
            &WorkspaceRecoveryController::changed);
    connect(editor, &SqlEditor::textChanged, this, &WorkspaceRecoveryController::changed);
    connect(editor, &SqlEditor::cursorPositionChanged, this, &WorkspaceRecoveryController::changed);
    connect(editor, &SqlEditor::selectionChanged, this, &WorkspaceRecoveryController::changed);
    connect(editor, &SqlEditor::modificationChanged, this, &WorkspaceRecoveryController::changed);
    const auto fileFinished = [this](const QString&, const QString& error) {
        if (error.isEmpty())
            changed();
        fire(Event::FileFinished);
    };
    connect(editor, &SqlEditor::fileOpened, this, fileFinished);
    connect(editor, &SqlEditor::fileSaved, this, fileFinished);
}
QList<SavedWorkspaceTab> WorkspaceRecoveryController::snapshotTabs() const {
    return snapshot({});
}
WorkspaceRecoveryController::SqlRevisions WorkspaceRecoveryController::sqlRevisions() const {
    SqlRevisions revisions;
    for (int i = 0; i < tabs_->count(); ++i)
        if (const auto* editor = qobject_cast<SqlEditor*>(tabs_->widget(i)))
            revisions.insert(editor,
                             {editor->property("documentId").toString(), editor->revision()});
    return revisions;
}
QList<SavedWorkspaceTab> WorkspaceRecoveryController::snapshot(const SqlRevisions& stored) const {
    QList<SavedWorkspaceTab> tabs;
    for (int i = 0; i < tabs_->count(); ++i) {
        auto* widget = tabs_->widget(i);
        SavedWorkspaceTab tab;
        if (auto* editor = qobject_cast<SqlEditor*>(widget)) {
            tab.document.id = editor->property("documentId").toString();
            tab.document.title = tabs_->tabText(i);
            if (tab.document.title.endsWith(QStringLiteral(" •")))
                tab.document.title.chop(2);
            tab.document.sqlStored =
                stored.value(editor) == SqlRevision{tab.document.id, editor->revision()};
            if (!tab.document.sqlStored)
                tab.document.sql = editor->text();
            tab.document.filePath = editor->filePath();
            tab.document.profileId = editor->property("profileId").toString();
            tab.document.modified = editor->isModified();
            tab.document.cursorOffset =
                static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS));
            tab.document.selectionAnchor =
                static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETANCHOR));
        } else if (auto* object = qobject_cast<ObjectExplorer*>(widget)) {
            tab.isObject = true;
            tab.profileId = object->property("objectProfileId").toString();
            tab.objectType = object->property("objectType").toString();
            tab.objectId = object->property("objectId").toString();
            tab.label = object->property("objectLabel").toString();
            tab.pane = EngineAdapter::savedObjectPane(static_cast<quint32>(object->paneIndex()));
        } else
            continue;
        tabs.append(std::move(tab));
    }
    return tabs;
}
void WorkspaceRecoveryController::clearTabs() {
    while (tabs_->count()) {
        auto* old = tabs_->widget(0);
        tabs_->removeTab(0);
        old->deleteLater();
    }
}
void WorkspaceRecoveryController::applyTabs(const QList<SavedWorkspaceTab>& tabs,
                                            quint32 activeIndex) {
    applying_ = true;
    clearTabs();
    for (const auto& tab : tabs) {
        if (tab.isObject) {
            auto* widget = objectFactory_ ? objectFactory_(tab) : nullptr;
            if (widget && tabs_->indexOf(widget) < 0) {
                const auto icon =
                    design::themedIcon(objectKindIcon(tab.objectType),
                                       design::resolvedThemeForWidget(*tabs_).colors.textSubtle,
                                       design::dimension(design::Dimension::Icon));
                tabs_->addTab(widget, icon, objectTabTitle(tab.objectId, tab.label));
            }
        } else {
            const auto& document = tab.document;
            auto* editor = addEditor_();
            watchEditor(editor);
            editor->setProperty("documentId", document.id);
            editor->setProfileId(document.profileId);
            editor->setProperty("documentTitle", document.title);
            editor->restoreDocument(document.sql.toUtf8(), document.filePath, document.cursorOffset,
                                    document.selectionAnchor, document.modified);
            tabs_->setTabText(tabs_->indexOf(editor),
                              document.title +
                                  (document.modified ? QStringLiteral(" •") : QString()));
        }
    }
    if (!tabs.isEmpty())
        tabs_->setCurrentIndex(static_cast<int>(activeIndex));
    applying_ = false;
}
void WorkspaceRecoveryController::restoredTabs(quint64 token, const QList<SavedWorkspaceTab>& tabs,
                                               quint32 activeIndex) {
    if (!pending_ || token != pending_)
        return;
    const auto next = step(Event::Restored);
    if (!next.allowed)
        return;
    pending_ = 0;
    applyTabs(tabs, activeIndex);
    syncEnabled();
    emit restoreCompleted(!tabs.isEmpty());
    emit persistenceSucceeded();
    perform(next.effect);
}
void WorkspaceRecoveryController::changed() {
    if (applying_)
        return;
    const auto next = step(Event::Change);
    if (next.allowed)
        perform(next.effect);
}
void WorkspaceRecoveryController::flush() {
    debounce_.stop();
    const auto next = step(Event::SaveDue);
    if (next.allowed)
        perform(next.effect);
}
void WorkspaceRecoveryController::sendSave() {
    debounce_.stop();
    pending_ = nextRequestToken();
    sentSql_ = sqlRevisions();
    emit saveTabsRequested(snapshot(storedSql_),
                           static_cast<quint32>(qMax(0, tabs_->currentIndex())), pending_);
}
void WorkspaceRecoveryController::saved(quint64 token) {
    if (!pending_ || token != pending_)
        return;
    const auto next = step(Event::Saved);
    if (!next.allowed)
        return;
    pending_ = 0;
    storedSql_ = std::exchange(sentSql_, {});
    emit persistenceSucceeded();
    perform(next.effect);
}
void WorkspaceRecoveryController::failed(quint64 token, const QString& error) {
    if (!pending_ || token != pending_ || !step(Event::Failed).allowed)
        return;
    pending_ = 0;
    storedSql_.clear();
    debounce_.stop();
    emit errorOccurred(error, isClosing());
}
void WorkspaceRecoveryController::retry() {
    fire(Event::Retry);
}
void WorkspaceRecoveryController::startEmpty() {
    const auto next = step(Event::StartEmpty);
    if (!next.allowed)
        return;
    applying_ = true;
    clearTabs();
    watchEditor(addEditor_());
    tabs_->setCurrentIndex(0);
    applying_ = false;
    syncEnabled();
    perform(next.effect);
}
void WorkspaceRecoveryController::requestClose() {
    fire(Event::RequestClose);
}
void WorkspaceRecoveryController::cancelClose() {
    fire(Event::CancelClose);
}
void WorkspaceRecoveryController::closeWithoutRecovery() {
    if (!step(Event::CloseWithoutRecovery).allowed)
        return;
    debounce_.stop();
    emit closeReady();
}
}
