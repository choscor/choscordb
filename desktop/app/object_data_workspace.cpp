#include "app/object_data_workspace.h"
#include "app/query_workspace.h"
#include "app/result_filter_bar.h"
#include "app/result_pane.h"
#include "bridge/engine_adapter.h"
#include "design_system/button/button.h"
#include "design_system/field/field.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"
#include "design_system/toolbar/bar_layout.h"
#include <QAction>
#include <QComboBox>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QStackedWidget>
#include <QStringList>
#include <QTableView>
#include <QVBoxLayout>
#include <memory>
#include <utility>
namespace choscordb {
namespace {
struct HeaderSizingState {
    QStringList labels;
    QVector<bool> keys;
    bool newLabels = false;
};
template <typename Field> Field* createSmallField(QWidget* parent) {
    auto* field = new Field(parent);
    design::setFieldSize(*field, design::FieldSize::Small);
    return field;
}
QLineEdit* createHistoryTimeField(QWidget* parent) {
    auto* field = createSmallField<QLineEdit>(parent);
    field->setObjectName("objectDataAsOf");
    field->setAccessibleName(ObjectDataWorkspace::tr("History time"));
    field->setPlaceholderText(ObjectDataWorkspace::tr("YYYY-MM-DD HH:MM:SS"));
    const QFontMetrics metrics(design::resolveTypography(design::TextStyle::Caption));
    field->setMinimumWidth(metrics.horizontalAdvance(field->placeholderText()) +
                           2 * design::spacing(design::Spacing::Three));
    field->hide();
    return field;
}
}
ObjectDataWorkspace::ObjectDataWorkspace(QueryWorkspace* sqlWorkspace, QWidget* parent)
    : QWidget(parent), sql_(sqlWorkspace) {
    setObjectName("objectDataWorkspace");
    setProperty("designSurface", "panel");
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    toolbar_ = new QWidget(this);
    toolbar_->setObjectName("objectDataToolbar");
    const auto pane = createResultPane(
        {.views = "objectDataViews",
         .grid = "objectDataResults",
         .messages = "objectDataMessages",
         .footer = "objectDataFooter",
         .summary = "objectDataSummary",
         .outcome = "objectDataOutcome",
         .duration = "objectDataDuration",
         .page = "objectDataPage",
         .rows = "objectDataRows",
         .previous = "objectDataPrevious",
         .next = "objectDataNext",
         .exportResult = "objectDataExport",
         .editReason = "objectDataEditReason",
         .addRow = "objectDataAddRow",
         .rowCommands = "objectData",
         .edits = {"objectDataEditBar", "objectDataEditSummary", "objectDataUndoEdit",
                   "objectDataRedoEdit", "objectDataDiscardEdits", "objectDataApply"}},
        {tr("Object data"), tr("Object data messages"), tr("No rows loaded.")}, this, toolbar_);
    auto* table = pane.grid;
    setFocusProxy(table);
    table->horizontalHeader()->setDefaultSectionSize(
        design::dimension(design::Dimension::TableColumn));
    pane.messages->setMaximumBlockCount(1000);
    footer_ = pane.footer;
    auto* toolbar = new design::BarLayout(toolbar_);
    toolbar->setContentsMargins(0, 0, 0, 0);
    toolbar->setSpacing(design::spacing(design::Spacing::Two));
    actions_ = new QWidget(this);
    actions_->setObjectName("objectDataActions");
    auto* actions = new QHBoxLayout(actions_);
    actions->setContentsMargins(0, 0, 0, 0);
    actions->setSpacing(design::spacing(design::Spacing::Two));
    auto* header = new design::BarLayout;
    header->setSpacing(design::spacing(design::Spacing::Two));
    header->addWidget(toolbar_, 1);
    header->addWidget(actions_);
    layout->addLayout(header);
    layout->addWidget(pane.views, 1);
    layout->addWidget(footer_);
    history_ = new QWidget(toolbar_);
    history_->setObjectName("objectDataHistory");
    auto* historyLayout = new QHBoxLayout(history_);
    historyLayout->setContentsMargins(0, 0, 0, 0);
    historyLayout->setSpacing(design::spacing(design::Spacing::One));
    timeMode_ = createSmallField<QComboBox>(history_);
    timeMode_->setObjectName("objectDataTimeMode");
    timeMode_->setAccessibleName(tr("Rows to show"));
    timeMode_->setToolTip(tr("Rows to show"));
    timeMode_->addItem(tr("Current"), int(ObjectDataTime::Mode::Current));
    timeMode_->addItem(tr("As of…"), int(ObjectDataTime::Mode::AsOf));
    timeMode_->addItem(tr("All history"), int(ObjectDataTime::Mode::All));
    asOf_ = createHistoryTimeField(history_);
    historyLayout->addWidget(timeMode_);
    historyLayout->addWidget(asOf_);
    toolbar->addWidget(history_);
    history_->hide();
    toolbar->addWidget(pane.filter, 1);
    toolbar->addWidget(pane.editReason);
    toolbar->addWidget(pane.addRow);
    auto* cancelButton = new design::Button({}, actions_);
    cancelButton->setObjectName("objectDataCancel");
    cancelButton->setVariant(design::ButtonVariant::Outline);
    cancelButton->setButtonSize(design::ButtonSize::IconSmall);
    cancelButton->setDesignIcon(design::Icon::Cancel);
    actions->addWidget(cancelButton);
    pane.addActionsTo(*actions);
    pane.chainTabOrder({timeMode_, asOf_, pane.filter, pane.addRow, cancelButton});
    auto* run = new QAction(this);
    auto* runAll = new QAction(this);
    auto* cancel = new QAction(tr("Stop"), this);
    auto* newConnection = new QAction(this);
    auto widgets =
        pane.workspaceWidgets(run, runAll, cancel, newConnection, [] { return nullptr; }, this);
    widgets.sharedAdapter = sql_->adapter();
    widgets.sharedSettings = sql_->querySettings();
    widgets.objectReadOnly = true;
    widgets.transactionActive = [this](quint64 connection) {
        return sql_ && sql_->activeTransaction(connection);
    };
    result_ = new QueryWorkspace(std::move(widgets), this);
    auto headerSizing = std::make_shared<HeaderSizingState>();
    connect(table->model(), &QAbstractItemModel::modelReset, table, [table, headerSizing] {
        auto* model = table->model();
        QStringList current;
        for (int column = 0; column < model->columnCount(); ++column)
            current.append(model->headerData(column, Qt::Horizontal, Qt::DisplayRole).toString());
        headerSizing->newLabels = current != headerSizing->labels;
        if (!headerSizing->newLabels)
            return;
        headerSizing->labels = current;
        design::fitColumnsToContents(*table);
    });
    connect(table->model(), &QAbstractItemModel::headerDataChanged, table,
            [table, headerSizing](Qt::Orientation orientation, int first, int last) {
                if (orientation != Qt::Horizontal)
                    return;
                auto* model = table->model();
                auto* header = table->horizontalHeader();
                headerSizing->keys.resize(model->columnCount());
                for (int column = first; column <= last; ++column) {
                    const bool key =
                        model->headerData(column, Qt::Horizontal, ResultTableModel::HeaderKeyRole)
                            .toBool();
                    if ((headerSizing->newLabels || key != headerSizing->keys[column]) && key)
                        header->resizeSection(column, qMax(header->sectionSize(column),
                                                           header->sectionSizeHint(column)));
                    headerSizing->keys[column] = key;
                }
                headerSizing->newLabels = false;
            });
    const auto showCancel = [cancel, cancelButton] {
        cancelButton->setEnabled(cancel->isEnabled());
        cancelButton->setVisible(cancel->isEnabled());
        cancelButton->setAccessibleName(cancel->text());
        cancelButton->setToolTip(cancel->text());
    };
    connect(cancel, &QAction::changed, cancelButton, showCancel);
    showCancel();
    connect(cancelButton, &QPushButton::clicked, cancel, &QAction::trigger);
    followExecutionPane(result_, views_ = pane.views);
    connect(result_, &QueryWorkspace::activityChanged, this, [this, cancelButton](bool busy) {
        if (sql_)
            sql_->setExternalWork(this, busy);
        cancelButton->setProperty("busy", busy);
        emit busyChanged(busy);
    });
    connect(result_, &QueryWorkspace::foreignKeyRequested, this,
            &ObjectDataWorkspace::foreignKeyRequested);
    connect(result_, &QueryWorkspace::activityChanged, history_,
            [this](bool busy) { history_->setEnabled(!busy); });
    connect(timeMode_, &QComboBox::currentIndexChanged, this, [this] {
        const bool asOf = time().mode == ObjectDataTime::Mode::AsOf;
        asOf_->setVisible(asOf);
        if (asOf) {
            asOf_->setFocus();
            return;
        }
        readSelectedTime();
    });
    connect(asOf_, &QLineEdit::returnPressed, this, &ObjectDataWorkspace::readSelectedTime);
    connect(sql_, &QueryWorkspace::transactionStateChanged, this,
            [this](quint64, bool) { result_->refreshEditActions(); });
}
void ObjectDataWorkspace::openObject(quint64 connection, const QString& object,
                                     const QString& label, const QString& relationSubtype) {
    if (!canRead() || object.isEmpty())
        return;
    const bool history = EngineAdapter::relationSubtypeHasHistory(relationSubtype);
    if (!history || connection != connection_ || object != object_) {
        const QSignalBlocker blocker(timeMode_);
        timeMode_->setCurrentIndex(0);
        shownTimeMode_ = 0;
        asOf_->clear();
        asOf_->hide();
    }
    history_->setVisible(history);
    const bool sameObject = object == object_;
    connection_ = connection;
    object_ = object;
    label_ = label;
    const auto filter = std::exchange(initialFilter_, {});
    read(filter, sameObject && filter.isEmpty());
}
bool ObjectDataWorkspace::canRead() const {
    return sql_ && sql_->navigationAllowed() && result_->navigationAllowed();
}
ObjectDataTime ObjectDataWorkspace::time() const {
    const auto mode = ObjectDataTime::Mode(timeMode_->currentData().toInt());
    return {mode, mode == ObjectDataTime::Mode::AsOf ? asOf_->text() : QString{}};
}
void ObjectDataWorkspace::bindConnection() {
    result_->setDriverForConnection(connection_, sql_->driverForConnection(connection_));
    result_->setProfileForConnection(connection_, sql_->profileIdForConnection(connection_));
}
void ObjectDataWorkspace::resume(quint64 connection) {
    connection_ = connection;
    bindConnection();
    result_->resumeStagedEdits(connection);
    views_->setCurrentIndex(0);
}
void ObjectDataWorkspace::leaveConnection() {
    result_->leaveConnection(connection_);
}
void ObjectDataWorkspace::read(const QString& filter, bool keepView,
                               const std::function<void(bool)>& done) {
    bindConnection();
    result_->setColumnContext(
        EngineAdapter::resultColumnsContext(sql_->profileIdForConnection(connection_), object_));
    result_->openObjectData(connection_, object_, label_, sql_->queryPreferences(), keepView,
                            filter, time(), done);
}
void ObjectDataWorkspace::readSelectedTime() {
    const auto settle = [this](bool opened) {
        if (opened) {
            shownTimeMode_ = timeMode_->currentIndex();
            return;
        }
        const QSignalBlocker blocker(timeMode_);
        timeMode_->setCurrentIndex(shownTimeMode_);
        asOf_->setVisible(time().mode == ObjectDataTime::Mode::AsOf);
    };
    if (canRead())
        read({}, false, settle);
    else
        settle(false);
}
void ObjectDataWorkspace::invalidate(const QString& object, bool connectionLost) {
    if (object == object_ && result_->hasPendingEdits())
        return;
    result_->invalidateResult(connectionLost);
}
void ObjectDataWorkspace::resolvePendingEdits(QueryWorkspace::EditsResolved done) {
    result_->resolvePendingEdits(std::move(done));
}
}
