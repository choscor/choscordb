#include "widgets/structure_editor/structure_editor.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/switch/switch.h"
#include "design_system/text/text.h"
#include "design_system/text_area/text_area_style.h"
#include "widgets/screen_state/screen_state.h"
#include <QCheckBox>
#include <QComboBox>
#include <QEvent>
#include <QGridLayout>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QSignalBlocker>
#include <QVBoxLayout>
#include <algorithm>
#include <utility>

namespace choscordb {
namespace {
using bridge_detail::fromRust;
constexpr int kFieldsPerRow = 5;
}
StructureEditor::StructureEditor(EngineAdapter* adapter, quint64 connection, StructureTable table,
                                 const QString& objectId, QWidget* parent)
    : QWidget(parent), adapter_(adapter), connection_(connection), base_(std::move(table)),
      objectId_(objectId),
      kinds_(EngineAdapter::structureChangeKinds(base_.driver, !base_.existing)),
      types_(EngineAdapter::structureTypes(base_.driver)) {
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::Two));
    auto* top = new QHBoxLayout();
    top->setSpacing(design::spacing(design::Spacing::Four));
    top->addWidget(design::createDescription(
                       tr("Add changes, then review the SQL before you apply it."), this),
                   1);
    add_ = new design::Button(tr("Add change"), this);
    add_->setObjectName("structureEditorAdd");
    add_->setVariant(design::ButtonVariant::Outline);
    add_->setDesignIcon(design::Icon::Add);
    add_->setMenu(createAddMenu());
    top->addWidget(add_, 0, Qt::AlignTop);
    layout->addLayout(top);

    changeList_ = new QWidget(this);
    changeList_->setObjectName("structureEditorChanges");
    changeLayout_ = new QVBoxLayout(changeList_);
    changeLayout_->setContentsMargins(0, 0, 0, 0);
    changeLayout_->setSpacing(design::spacing(design::Spacing::Three));
    empty_ = design::createDescription(tr("Add a change to see the SQL."), changeList_);
    empty_->setObjectName("structureEditorEmpty");
    changeLayout_->addWidget(empty_);
    changeLayout_->addStretch(1);
    auto* scroll = design::DialogSections::createFormScroll(changeList_, this);
    scroll->setObjectName("structureEditorScroll");
    scroll->viewport()->setAutoFillBackground(false);
    changeList_->setAutoFillBackground(false);
    scroll->viewport()->installEventFilter(this);
    auto* split = new QHBoxLayout();
    split->setSpacing(design::spacing(design::Spacing::Four));
    split->addWidget(scroll, 3);
    auto* sqlColumn = new QVBoxLayout();
    sqlColumn->setSpacing(design::spacing(design::Spacing::Two));
    split->addLayout(sqlColumn, 2);
    layout->addLayout(split, 1);

    error_ = design::createFieldError(this);
    error_->setObjectName("structureEditorError");
    layout->addWidget(error_);
    sqlColumn->addWidget(design::createDescription(tr("SQL to execute"), this));
    sqlPreview_ = new QPlainTextEdit(this);
    sqlPreview_->setObjectName("structureEditorSql");
    sqlPreview_->setAccessibleName(tr("SQL preview"));
    design::configureCodePreview(*sqlPreview_);
    sqlColumn->addWidget(sqlPreview_, 1);

    reviewTimer_.setSingleShot(true);
    reviewTimer_.setInterval(EngineAdapter::filterDelayMs());
    connect(&reviewTimer_, &QTimer::timeout, this, &StructureEditor::updateReview);
    connect(adapter, &EngineAdapter::eventReady, this, &StructureEditor::handleEvent);
    connect(adapter, &EngineAdapter::objectInspectionReady, this,
            [this](quint64 connection, const QString&, quint64 token,
                   const ObjectInspection& inspection) {
                handleInspection(connection, token, inspection);
            });
    connect(adapter, &EngineAdapter::objectInspectionFailed, this,
            [this](quint64 connection, const QString&, quint64 token, const QString& error) {
                if (connection == connection_ && token != 0 &&
                    (token == indexesToken_ || token == keysToken_))
                    failLoad(error);
            });
    updateReview();
}
QMenu* StructureEditor::createAddMenu() {
    auto* menu = new QMenu(add_);
    menu->setToolTipsVisible(true);
    for (const auto& kind : kinds_) {
        auto* action = menu->addAction(kind.label);
        action->setObjectName(QStringLiteral("structureEditorAdd_") + kind.code);
        action->setEnabled(kind.unavailable.isEmpty());
        action->setToolTip(kind.unavailable);
        connect(action, &QAction::triggered, this, [this, kind] { addChange(kind); });
    }
    return menu;
}
void StructureEditor::load() {
    load(true);
}
void StructureEditor::load(bool announce) {
    if (!base_.existing || !adapter_ || disconnected_)
        return;
    loadFailed_ = false;
    loadAnnounced_ = announce;
    targetToken_ = nextRequestToken();
    indexesToken_ = nextRequestToken();
    keysToken_ = nextRequestToken();
    if (announce)
        emit statusChanged(tr("Loading the table structure…"), false, true);
    if (!adapter_->inspectEditTarget(connection_, objectId_, targetToken_)) {
        failLoad(tr("The table columns could not be loaded."));
        return;
    }
    adapter_->loadObjectInspection(connection_, objectId_, ObjectInspectionPane::Indexes,
                                   indexesToken_);
    adapter_->loadObjectInspection(connection_, objectId_, ObjectInspectionPane::Keys, keysToken_);
    updateActions();
}
void StructureEditor::setTableName(const QString& name) {
    tableName_ = name;
    reviewTimer_.start();
}
void StructureEditor::setPane(std::optional<ObjectInspectionPane> pane) {
    const auto actions = add_->menu()->actions();
    for (qsizetype index = 0; index < kinds_.size() && index < actions.size(); ++index)
        actions.at(index)->setVisible(!pane || kinds_.at(index).pane == *pane);
}
bool StructureEditor::canApply() const {
    return adapter_ && !loading() && !loadFailed_ && !isApplying() && planValid_;
}
QString StructureEditor::shownSql() const {
    return sqlPreview_->toPlainText();
}
QString StructureEditor::plannedSql() {
    updateReview();
    return shownSql();
}
StructurePlan StructureEditor::plan() const {
    return EngineAdapter::structurePlan(table(), changes());
}
StructureTable StructureEditor::table() const {
    auto table = base_;
    if (!base_.existing)
        table.tableName = tableName_;
    return table;
}
QList<StructureChange> StructureEditor::changes() const {
    QList<StructureChange> result;
    for (const auto& editor : editors_) {
        StructureChange change{editor.kind, {}};
        for (const auto& field : editor.fields) {
            QString value;
            if (auto* line = qobject_cast<QLineEdit*>(field.widget))
                value = line->text();
            else if (auto* check = qobject_cast<QCheckBox*>(field.widget))
                value = check->isChecked() ? QStringLiteral("true") : QStringLiteral("false");
            else if (auto* box = qobject_cast<QComboBox*>(field.widget))
                value = box->isEditable() || !box->currentData().isValid()
                            ? box->currentText()
                            : box->currentData().toString();
            change.values.push_back({field.key, value});
        }
        result.push_back(std::move(change));
    }
    return result;
}
void StructureEditor::setChanges(const QList<StructureChange>& changes) {
    if (isApplying())
        return;
    showChanges(changes);
    editChanges();
}
void StructureEditor::showChanges(const QList<StructureChange>& changes) {
    for (const auto& editor : std::as_const(editors_)) {
        editor.frame->hide();
        editor.frame->deleteLater();
    }
    editors_.clear();
    for (const auto& change : changes) {
        const auto kind = std::find_if(kinds_.cbegin(), kinds_.cend(), [&change](const auto& info) {
            return info.code == change.kind;
        });
        if (kind == kinds_.cend())
            continue;
        for (const auto& field : addEditor(*kind).fields) {
            const auto value =
                std::find_if(change.values.cbegin(), change.values.cend(),
                             [&field](const auto& entry) { return entry.first == field.key; });
            if (value == change.values.cend())
                continue;
            const QSignalBlocker blocker(field.widget);
            if (auto* line = qobject_cast<QLineEdit*>(field.widget))
                line->setText(value->second);
            else if (auto* check = qobject_cast<QCheckBox*>(field.widget))
                check->setChecked(value->second == QStringLiteral("true"));
            else if (auto* box = qobject_cast<QComboBox*>(field.widget); box && box->isEditable())
                box->setCurrentText(value->second);
            else if (box)
                box->setCurrentIndex(
                    qMax(box->findData(value->second), box->findText(value->second)));
        }
    }
}
QWidget* StructureEditor::fieldWidget(const StructureField& field, QWidget* parent) {
    if (field.input == QStringLiteral("flag")) {
        auto* check = design::createSwitch(field.label, parent);
        connect(check, &QCheckBox::toggled, this, &StructureEditor::editChanges);
        return check;
    }
    if (field.input == QStringLiteral("text")) {
        auto* line = new QLineEdit(parent);
        connect(line, &QLineEdit::textChanged, this, [this] {
            clearApplyFailure();
            reviewTimer_.start();
        });
        return line;
    }
    QStringList names;
    if (field.names == QStringLiteral("table_columns")) {
        for (const auto& column : base_.columns)
            names.push_back(column.name);
    } else if (field.names == QStringLiteral("table_indexes")) {
        names = base_.indexes;
    } else if (field.names == QStringLiteral("table_keys")) {
        for (const auto& key : base_.keys)
            names.push_back(key.name);
    }
    auto* box =
        field.choices.isEmpty() ? new QComboBox(parent) : codeLabelChoices(field.choices, parent);
    box->addItems(names);
    box->ensurePolished();
    box->setMinimumWidth(
        field.choices.isEmpty()
            ? qMin(box->sizeHint().width(), design::dimension(design::Dimension::TableColumn))
            : box->sizeHint().width());
    if (field.choices.isEmpty())
        box->setSizeAdjustPolicy(QComboBox::AdjustToMinimumContentsLengthWithIcon);
    if (field.input == QStringLiteral("editable_choice")) {
        box->setEditable(true);
        box->addItems(types_);
        box->setCurrentIndex(field.required ? 0 : -1);
        connect(box, &QComboBox::editTextChanged, this, [this] {
            clearApplyFailure();
            reviewTimer_.start();
        });
    }
    connect(box, &QComboBox::currentIndexChanged, this, &StructureEditor::editChanges);
    return box;
}
void StructureEditor::addChange(const StructureChangeKindInfo& kind) {
    if (isApplying() || !kind.unavailable.isEmpty())
        return;
    const auto& editor = addEditor(kind);
    if (!editor.fields.isEmpty())
        editor.fields.first().widget->setFocus();
    editChanges();
}
StructureEditor::ChangeEditor& StructureEditor::addEditor(const StructureChangeKindInfo& kind) {
    ChangeEditor editor;
    editor.kind = kind.code;
    editor.frame = new QWidget(changeList_);
    editor.frame->setObjectName(QStringLiteral("structureChange_%1").arg(editors_.size()));
    auto* layout = new QVBoxLayout(editor.frame);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::One));
    auto* header = new QHBoxLayout();
    editor.title = new design::Text(kind.label, editor.frame);
    editor.title->setObjectName("structureChangeTitle");
    editor.title->setTextStyle(design::TextStyle::Caption);
    editor.title->setWeight(QFont::DemiBold);
    header->addWidget(editor.title, 1);
    auto* remove = new design::Button(QString(), editor.frame);
    remove->setObjectName("structureChangeRemove");
    remove->setVariant(design::ButtonVariant::Ghost);
    remove->setButtonSize(design::ButtonSize::IconSmall);
    remove->setDesignIcon(design::Icon::Trash);
    remove->setAccessibleName(tr("Remove change"));
    remove->setToolTip(tr("Remove change"));
    header->addWidget(remove);
    layout->addLayout(header);
    editor.grid = new QGridLayout();
    editor.grid->setHorizontalSpacing(design::spacing(design::Spacing::Three));
    editor.grid->setVerticalSpacing(design::spacing(design::Spacing::Two));
    for (const auto& field : kind.fields) {
        auto* widget = fieldWidget(field, editor.frame);
        widget->setObjectName(QStringLiteral("structureField_") + field.key);
        widget->setAccessibleName(field.label);
        widget->setToolTip(field.hint);
        widget->setAccessibleDescription(field.hint);
        const bool flag = field.input == QStringLiteral("flag");
        auto* cell = new QVBoxLayout();
        cell->setSpacing(design::spacing(design::Spacing::One));
        auto* caption = new design::Text(flag ? QString() : field.label, editor.frame);
        caption->setTextStyle(design::TextStyle::Caption);
        caption->setProperty("designRole", "description");
        caption->setBuddy(widget);
        cell->addWidget(caption);
        if (flag)
            widget->setMinimumHeight(design::dimension(design::Dimension::Control));
        else
            widget->setMinimumWidth(
                qMax(widget->minimumWidth(), design::dimension(design::Dimension::TableColumnMin)));
        cell->addWidget(widget);
        editor.fields.push_back({field.key, widget, cell, flag});
    }
    placeFields(editor, changeList_->parentWidget()->width());
    layout->addLayout(editor.grid);
    connect(remove, &QPushButton::clicked, this,
            [this, frame = editor.frame] { removeChange(frame); });
    changeLayout_->insertWidget(changeLayout_->count() - 1, editor.frame);
    editors_.push_back(editor);
    return editors_.last();
}
void StructureEditor::placeFields(ChangeEditor& editor, int width) {
    const auto count = static_cast<int>(editor.fields.size());
    const auto gap = editor.grid->horizontalSpacing();
    const auto fieldWidth = [&editor](int index) {
        auto* widget = editor.fields.at(index).widget;
        widget->ensurePolished();
        return qMax(widget->minimumWidth(), widget->minimumSizeHint().width());
    };
    int columns = qMin(count, kFieldsPerRow);
    for (; columns > 1; --columns) {
        const auto rows = (count + columns - 1) / columns;
        const auto balanced = (count + rows - 1) / rows;
        int needed = gap * (balanced - 1);
        for (int column = 0; column < balanced; ++column) {
            int widest = 0;
            for (int index = column; index < count; index += balanced)
                widest = qMax(widest, fieldWidth(index));
            needed += widest;
        }
        if (needed <= width) {
            columns = balanced;
            break;
        }
    }
    if (columns == editor.columns)
        return;
    editor.columns = columns;
    for (int column = 0; column < editor.grid->columnCount(); ++column)
        editor.grid->setColumnStretch(column, 0);
    for (const auto& field : editor.fields)
        editor.grid->removeItem(field.cell);
    for (int index = 0; index < count; ++index) {
        const auto& field = editor.fields.at(index);
        editor.grid->addLayout(field.cell, index / columns, index % columns);
        if (!field.flag)
            editor.grid->setColumnStretch(index % columns, 1);
    }
}
bool StructureEditor::eventFilter(QObject* watched, QEvent* event) {
    if (event->type() == QEvent::Resize && watched == changeList_->parentWidget()) {
        const auto width = static_cast<QWidget*>(watched)->width();
        for (auto& editor : editors_)
            placeFields(editor, width);
    }
    return QWidget::eventFilter(watched, event);
}
void StructureEditor::removeChange(QWidget* frame) {
    if (isApplying())
        return;
    for (qsizetype index = 0; index < editors_.size(); ++index) {
        if (editors_.at(index).frame != frame)
            continue;
        editors_.removeAt(index);
        frame->deleteLater();
        break;
    }
    editChanges();
}
void StructureEditor::clearApplyFailure() {
    if (!loadFailed_)
        failure_.clear();
}
void StructureEditor::editChanges() {
    clearApplyFailure();
    updateReview();
}
void StructureEditor::recordStep(const QList<StructureChange>& changes) {
    if (changes != recorded_) {
        quint64 bytes = sizeof(Step);
        for (const QList<StructureChange>* side : {&std::as_const(recorded_), &changes})
            for (const auto& change : *side) {
                bytes += sizeof(StructureChange);
                for (const auto& [key, value] : change.values)
                    bytes += quint64(key.size() + value.size()) * sizeof(QChar);
            }
        const auto recorded = history_.record(GridHistoryAction::ChangeStructure, bytes);
        for (const auto id : recorded.dropped)
            steps_.remove(id);
        if (recorded.id)
            steps_.insert(recorded.id, {recorded_, changes});
    }
    recorded_ = changes;
}
void StructureEditor::replayStep(const QList<StructureChange>& changes) {
    showChanges(changes);
    recorded_ = this->changes();
    editChanges();
}
void StructureEditor::undo() {
    updateReview();
    if (!isApplying() && !undoLabel().isEmpty())
        replayStep(steps_.value(history_.undo()).before);
}
void StructureEditor::redo() {
    updateReview();
    if (!isApplying() && !redoLabel().isEmpty())
        replayStep(steps_.value(history_.redo()).after);
}
QString StructureEditor::undoLabel() const {
    return history_.undoLabel();
}
QString StructureEditor::redoLabel() const {
    return history_.redoLabel();
}
void StructureEditor::updateReview() {
    reviewTimer_.stop();
    empty_->setVisible(editors_.isEmpty());
    const auto staged = changes();
    recordStep(staged);
    const auto plan = EngineAdapter::structurePlan(table(), staged);
    for (qsizetype index = 0; index < editors_.size(); ++index)
        editors_.at(index).title->setText(plan.summaries.value(index));
    planValid_ = plan.valid && !editors_.isEmpty();
    const auto error = !failure_.isEmpty()                  ? failure_
                       : !plan.valid && !editors_.isEmpty() ? plan.error
                                                            : QString();
    design::showFieldError(*error_, error);
    design::showCodePreview(*sqlPreview_,
                            plan.statements.join(QStringLiteral(";\n\n")) +
                                (plan.statements.isEmpty() ? QString() : QStringLiteral(";")));
    updateActions();
}
void StructureEditor::updateActions() {
    add_->setEnabled(adapter_ && !loading() && !loadFailed_ && !isApplying());
    changeList_->setEnabled(!isApplying());
    emit stateChanged();
}
bool StructureEditor::apply(const QString& reviewedSql) {
    if (!adapter_ || isApplying())
        return false;
    if (plannedSql() != reviewedSql) {
        fail(tr("The SQL changed after you reviewed it. Review the SQL again."));
        return false;
    }
    if (!canApply())
        return false;
    failure_.clear();
    updateReview();
    applyToken_ = nextRequestToken();
    QString error;
    if (!adapter_->applyStructure(connection_, table(), changes(), applyToken_, &error)) {
        applyToken_ = 0;
        fail(error);
        return false;
    }
    emit statusChanged(tr("Applying the structure changes…"), false, true);
    updateActions();
    return true;
}
void StructureEditor::handleEvent(const BridgeEvent& value) {
    if (value.id != connection_)
        return;
    const auto kind = fromRust(value.kind);
    if (kind == "disconnected") {
        if (disconnected_)
            return;
        disconnected_ = true;
        failLoad(
            isApplying()
                ? tr("The connection closed before the changes completed. Their outcome is "
                     "unknown. %1")
                      .arg(EngineAdapter::recoveryHint(RecoveryHint::ReconnectAndRefreshNavigator))
                : tr("The connection closed. Discard the staged changes, reconnect and edit "
                     "the structure again."));
        return;
    }
    if (targetToken_ != 0 && value.request_token == targetToken_ &&
        (kind == "edit_target" || kind == "edit_target_failed")) {
        targetToken_ = 0;
        if (kind == "edit_target_failed") {
            failLoad(fromRust(value.error));
            return;
        }
        base_.qualifiedName = fromRust(value.edit_target.qualified_name);
        base_.columns.clear();
        for (const auto& column : value.edit_target.columns)
            base_.columns.push_back(
                {fromRust(column.name), fromRust(column.database_type), column.nullable});
        finishLoadStep();
        updateReview();
        return;
    }
    if (!isApplying() || value.request_token != applyToken_ ||
        (kind != "edit_applied" && kind != "edit_failed"))
        return;
    applyToken_ = 0;
    if (kind == "edit_failed") {
        fail(EngineAdapter::failureMessage(
            fromRust(value.error), {},
            EngineAdapter::failureHint(value, RecoveryHint::CorrectChanges)));
        emit applyFailed(connection_);
        load(false);
        return;
    }
    updateActions();
    emit applied(connection_);
}
void StructureEditor::handleInspection(quint64 connection, quint64 token,
                                       const ObjectInspection& inspection) {
    if (connection != connection_ || token == 0)
        return;
    const bool indexes = token == indexesToken_;
    const bool keys = token == keysToken_;
    if (!indexes && !keys)
        return;
    if (inspection.availability == MetadataAvailability::Unavailable) {
        failLoad(inspection.reason);
        return;
    }
    if (indexes) {
        indexesToken_ = 0;
        base_.indexes.clear();
        for (const auto& row : inspection.rows)
            base_.indexes.push_back(row.name);
    } else {
        keysToken_ = 0;
        base_.keys.clear();
        for (const auto& row : inspection.rows)
            base_.keys.push_back({row.name, row.kind});
    }
    finishLoadStep();
    updateActions();
}
void StructureEditor::finishLoadStep() {
    if (!loading() && !loadFailed_ && std::exchange(loadAnnounced_, false))
        emit statusChanged({}, false, false);
}
void StructureEditor::failLoad(const QString& error) {
    loadFailed_ = true;
    applyToken_ = targetToken_ = indexesToken_ = keysToken_ = 0;
    fail(error);
}
void StructureEditor::fail(const QString& error) {
    failure_ = error;
    updateReview();
    emit statusChanged(error, true, false);
}
}
