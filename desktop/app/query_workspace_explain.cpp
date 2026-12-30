#include "app/query_settings.h"
#include "app/query_workspace.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/meter_cell/meter_cell.h"
#include "design_system/right_sheet/right_sheet.h"
#include "design_system/status_line/status_line.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/sql_editor/sql_editor.h"
#include <QHeaderView>
#include <QLabel>
#include <QPushButton>
#include <QTreeWidget>
#include <Qsci/qsciscintilla.h>

namespace choscordb {
using bridge_detail::fromRust;
namespace {
enum PlanColumn { Step, Object, Time, Rows, EstimatedRows, Cost, Detail, PlanColumnCount };
constexpr int ShareRole = Qt::UserRole + 1;
constexpr int SlowestRole = Qt::UserRole + 2;
constexpr int MaxStepWidth = 280;
constexpr int MaxObjectWidth = 220;

void fillPlanItem(QTreeWidgetItem* item, const PlanNodeDto& node) {
    item->setText(Step, fromRust(node.operation));
    item->setText(Object, fromRust(node.target));
    item->setText(EstimatedRows, fromRust(node.rows));
    item->setText(Cost, fromRust(node.cost));
    item->setText(Detail, fromRust(node.detail));
    for (const int column : {Time, Rows, EstimatedRows, Cost})
        item->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
    for (const int column : {Step, Object, Detail})
        item->setToolTip(column, item->text(column));
    if (!node.measured)
        return;
    const auto timing = fromRust(node.timing);
    item->setText(Time, fromRust(node.time));
    item->setText(Rows, fromRust(node.measured_rows));
    item->setData(Time, ShareRole, node.share);
    item->setData(Time, SlowestRole, node.slowest);
    item->setToolTip(Time, timing);
    item->setData(Time, Qt::AccessibleDescriptionRole, timing);
}
}

void QueryWorkspace::createPlanSheet() {
    planSheet_ = new design::RightSheet(widgets_.dialogParent);
    planSheet_->setObjectName("queryPlanSheet");
    planSheet_->setTitle(tr("Query plan"));
    planSheet_->setSheetWidth(2 * design::dimension(design::Dimension::TableColumnMax));
    planTree_ = new QTreeWidget(planSheet_);
    planTree_->setObjectName("queryPlanTree");
    planTree_->setAccessibleName(tr("Query plan"));
    planTree_->setHeaderLabels({tr("Step"), tr("Object"), tr("Time"), tr("Rows"),
                                tr("Estimated rows"), tr("Cost"), tr("Detail")});
    for (const int column : {Time, Rows, EstimatedRows, Cost})
        planTree_->headerItem()->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
    planTree_->header()->setStretchLastSection(true);
    planTree_->header()->setResizeContentsPrecision(200);
    planTree_->setUniformRowHeights(true);
    planTree_->setItemDelegateForColumn(
        Time, new design::MeterCellDelegate(ShareRole, SlowestRole, planTree_));
    planSheet_->setBody(planTree_);
    auto* sections = planSheet_->sections();
    planStatus_ = sections->addStatusLine();
    planStatus_->setObjectName("queryPlanStatusLine");
    planStatus_->findChild<QLabel*>("statusMessage")->setObjectName("queryPlanStatus");
    auto* close = sections->addAction(design::DialogActionRole::Dismiss, tr("Close"));
    close->setObjectName("queryPlanClose");
    planMeasure_ = sections->addAction(design::DialogActionRole::Primary, tr("Run and measure"));
    planMeasure_->setObjectName("queryPlanMeasure");
    planMeasure_->setToolTip(tr("Run the statement and time each step"));
    planStop_ = sections->addAction(design::DialogActionRole::Primary, tr("Stop"));
    planStop_->setObjectName("queryPlanStop");
    connect(close, &QPushButton::clicked, planSheet_, &QDialog::reject);
    connect(planMeasure_, &QPushButton::clicked, this, &QueryWorkspace::measurePlan);
    connect(planStop_, &QPushButton::clicked, this, [this] {
        if (movePlan(PlanEvent::Stop))
            adapter_->stopPlan(explainConnection_, explainToken_);
    });
    connect(planSheet_, &QDialog::finished, this, [this] {
        if (explainToken_ != 0)
            adapter_->stopPlan(explainConnection_, explainToken_);
        explainToken_ = 0;
        movePlan(PlanEvent::Close);
    });
}

bool QueryWorkspace::movePlan(PlanEvent event, const QString& detail) {
    const auto next = EngineAdapter::planTransition(planPhase_, event);
    if (!next.allowed)
        return false;
    planPhase_ = next.state;
    const auto shown = EngineAdapter::planPresentation(planPhase_, detail);
    planStatus_->setMessage(shown.message);
    planStatus_->setBusy(shown.busy);
    planStatus_->setState(statusLineState(shown.tone));
    planStatus_->show();
    const bool running = EngineAdapter::planTransition(planPhase_, PlanEvent::Stop).allowed ||
                         planPhase_ == PlanPhase::Stopping;
    const bool offered = EngineAdapter::planTransition(planPhase_, PlanEvent::Measure).allowed &&
                         adapter_->planMeasureOffer(explainConnection_, planRequest_).decision !=
                             SqlGateDecision::Reject;
    auto* focused = planSheet_->focusWidget();
    const bool followFocus = focused == planMeasure_ || focused == planStop_;
    planStop_->setEnabled(planPhase_ != PlanPhase::Stopping);
    planStop_->setVisible(running);
    planMeasure_->setVisible(offered);
    if (followFocus && running)
        planStop_->setFocus(Qt::OtherFocusReason);
    else if (followFocus && offered)
        planMeasure_->setFocus(Qt::OtherFocusReason);
    return true;
}

void QueryWorkspace::explainStatement() {
    const auto connection = selectedConnection();
    auto* editor = widgets_.currentEditor();
    if (!connection || !editor || !connectionAvailable(*connection) ||
        planPhase_ != PlanPhase::Closed)
        return;
    const auto sql = editor->text();
    const auto driver = driverForConnection(*connection);
    const auto sqlMode = connectionSqlModes_.value(*connection);
    const auto range = EngineAdapter::executionRange(
        sql, static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETCURRENTPOS)),
        static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETSELECTIONSTART)),
        static_cast<quint64>(editor->SendScintilla(QsciScintilla::SCI_GETSELECTIONEND)),
        RunScope::Current, driver, sqlMode);
    const auto bytes = sql.toUtf8();
    auto statement =
        range.valid ? QString::fromUtf8(bytes.mid(static_cast<qsizetype>(range.start),
                                                  static_cast<qsizetype>(range.end - range.start)))
                    : QString();
    if (const auto filled = withParameterValues(statement, *connection, tr("Explain")))
        statement = *filled;
    else
        return;
    if (!planSheet_)
        createPlanSheet();
    planTree_->clear();
    explainToken_ = nextRequestToken();
    explainConnection_ = *connection;
    planRequest_ = {statement, driver, sqlMode, connectionTags_.value(*connection).safety};
    planSheet_->open();
    movePlan(PlanEvent::Open);
    QString error;
    if (!adapter_->explain(*connection, driver, statement, explainToken_, &error)) {
        explainToken_ = 0;
        movePlan(PlanEvent::PlanFailed, error);
    }
}

void QueryWorkspace::measurePlan() {
    const auto offer = adapter_->planMeasureOffer(explainConnection_, planRequest_);
    const bool confirmed =
        offer.decision == SqlGateDecision::Confirm &&
        ConfirmationDialog::confirm(planSheet_, offer.title, offer.message, offer.accept,
                                    ConfirmationDialog::Consequence::Safe);
    if (offer.decision == SqlGateDecision::Confirm && !confirmed)
        return;
    if (!movePlan(PlanEvent::Measure))
        return;
    explainToken_ = nextRequestToken();
    const auto error = adapter_->measurePlan(explainConnection_, planRequest_, confirmed,
                                             querySettings_->preferences(), explainToken_);
    if (error.isEmpty())
        return;
    explainToken_ = 0;
    movePlan(PlanEvent::Fail, error);
}

void QueryWorkspace::handleExplainEvent(const BridgeEvent& event) {
    if (planPhase_ == PlanPhase::Closed || event.id != explainConnection_ || !planSheet_)
        return;
    const auto kind = fromRust(event.kind);
    if (kind == "disconnected") {
        explainToken_ = 0;
        movePlan(PlanEvent::Disconnect);
        return;
    }
    if (explainToken_ == 0 || event.request_token != explainToken_ ||
        (kind != "explain_ready" && kind != "explain_failed"))
        return;
    explainToken_ = 0;
    const bool estimating = planPhase_ == PlanPhase::Estimating;
    if (kind == "explain_failed") {
        movePlan(estimating ? PlanEvent::PlanFailed : PlanEvent::Fail, fromRust(event.error));
        return;
    }
    auto summary = fromRust(event.plan_summary);
    if (estimating) {
        const auto offer = adapter_->planMeasureOffer(explainConnection_, planRequest_);
        if (offer.decision == SqlGateDecision::Reject)
            summary = tr("%1 %2").arg(summary, offer.message);
    }
    if (planPhase_ != PlanPhase::Stopping)
        showPlan(event);
    movePlan(estimating ? PlanEvent::Planned : PlanEvent::Finish, summary);
}

void QueryWorkspace::showPlan(const BridgeEvent& event) {
    planTree_->clear();
    QList<QTreeWidgetItem*> parents;
    QList<bool> filled(PlanColumnCount, false);
    QTreeWidgetItem* slowest = nullptr;
    for (const auto& node : event.plan) {
        parents.resize(std::min(parents.size(), static_cast<qsizetype>(node.depth)));
        auto* item = parents.isEmpty() ? new QTreeWidgetItem(planTree_)
                                       : new QTreeWidgetItem(parents.last());
        fillPlanItem(item, node);
        for (int column = 0; column < PlanColumnCount; ++column)
            filled[column] = filled[column] || !item->text(column).isEmpty();
        if (!parents.isEmpty())
            parents.last()->setExpanded(true);
        if (node.slowest)
            slowest = item;
        parents.push_back(item);
    }
    filled[Detail] = filled[Detail] || filled[Cost] || filled[EstimatedRows] || filled[Time];
    for (int column = 0; column < PlanColumnCount; ++column) {
        planTree_->setColumnHidden(column, !filled[column]);
        if (filled[column])
            // perf-ok: a plan holds one row for each step of one statement.
            planTree_->resizeColumnToContents(column);
    }
    planTree_->setColumnWidth(Step, std::min(planTree_->columnWidth(Step), MaxStepWidth));
    planTree_->setColumnWidth(Object, std::min(planTree_->columnWidth(Object), MaxObjectWidth));
    if (slowest)
        planTree_->scrollToItem(slowest);
}
}
