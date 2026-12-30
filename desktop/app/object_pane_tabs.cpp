#include "app/object_pane_tabs.h"
#include "bridge/engine_adapter.h"
#include <QSignalBlocker>
#include <QTabBar>
#include <algorithm>
#include <array>

namespace choscordb {
namespace {
enum View { DataView, StructureView, DdlView, ErdView };
constexpr std::array structurePanes{
    int(ObjectInspectionPane::Columns), int(ObjectInspectionPane::Indexes),
    int(ObjectInspectionPane::Keys), int(ObjectInspectionPane::Triggers)};
constexpr int ddlPane = int(ObjectInspectionPane::Ddl);
constexpr int erdPane = 4;
constexpr int dataPane = 5;
constexpr std::array paneOrder{
    dataPane, structurePanes[0], structurePanes[1], structurePanes[2], structurePanes[3], ddlPane,
    erdPane};
int structureIndex(int pane) {
    const auto found = std::find(structurePanes.begin(), structurePanes.end(), pane);
    return found == structurePanes.end() ? -1 : int(found - structurePanes.begin());
}
int viewOf(int pane) {
    return pane == dataPane  ? DataView
           : pane == ddlPane ? DdlView
           : pane == erdPane ? ErdView
                             : StructureView;
}
QTabBar* createBar(const char* name, const QString& label, const QStringList& titles,
                   QWidget* parent) {
    auto* bar = new QTabBar(parent);
    bar->setObjectName(name);
    bar->setAccessibleName(label);
    bar->setExpanding(false);
    for (const auto& title : titles)
        bar->addTab(title);
    return bar;
}
}
ObjectPaneTabs::ObjectPaneTabs(QWidget* parent)
    : QObject(parent),
      views_(createBar("objectTabs", tr("Object views"),
                       {tr("Data"), tr("Structure"), tr("DDL"), tr("ERD")}, parent)),
      structure_(createBar("objectStructureTabs", tr("Structure sections"),
                           {tr("Columns"), tr("Indexes"), tr("Keys"), tr("Triggers")}, parent)),
      visible_(qsizetype(paneOrder.size()), true) {
    setObjectName("objectPanes");
    show(pane_);
    connect(views_, &QTabBar::currentChanged, this, &ObjectPaneTabs::follow);
    connect(structure_, &QTabBar::currentChanged, this, &ObjectPaneTabs::follow);
}
int ObjectPaneTabs::count() const {
    return int(visible_.size());
}
QString ObjectPaneTabs::tabText(int pane) const {
    const int section = structureIndex(pane);
    return section < 0 || detailsOnly_ ? views_->tabText(viewOf(pane))
                                       : structure_->tabText(section);
}
void ObjectPaneTabs::setCurrentIndex(int pane) {
    if (pane < 0 || pane >= count() || !visible_.at(pane) || pane == pane_)
        return;
    show(pane);
    emit currentChanged(pane);
}
bool ObjectPaneTabs::basicObject(const QString& kind) {
    const auto traits = EngineAdapter::objectKindTraits(kind);
    return (traits.opensObjectTab || traits.schemaDiagram) && !traits.relation;
}
void ObjectPaneTabs::setObject(const QString& kind, const std::optional<QString>& driver) {
    const auto traits = EngineAdapter::objectKindTraits(kind);
    const bool basic = basicObject(kind);
    QList<bool> visible;
    for (int pane = 0; pane < count(); ++pane)
        visible.append(pane == erdPane ? traits.diagram || traits.schemaDiagram
                                       : !basic || pane == structurePanes[0] || pane == ddlPane);
    if (driver) {
        const auto workflow = EngineAdapter::driverWorkflow(*driver);
        visible[structurePanes[2]] &= workflow.hasKeys;
        visible[structurePanes[3]] &= EngineAdapter::hasTriggers(*driver);
        visible[erdPane] &= workflow.hasDiagram;
        structure_->setTabText(0, workflow.columnsLabel);
    }
    setPanes(visible, basic);
}
void ObjectPaneTabs::setPanes(const QList<bool>& visible, bool detailsOnly) {
    visible_ = visible;
    detailsOnly_ = detailsOnly;
    const QSignalBlocker viewsBlocked(views_);
    const QSignalBlocker structureBlocked(structure_);
    views_->setTabText(StructureView, detailsOnly ? tr("Details") : tr("Structure"));
    for (const int pane : {dataPane, ddlPane, erdPane})
        views_->setTabVisible(viewOf(pane), visible_.at(pane));
    for (const int pane : structurePanes)
        structure_->setTabVisible(structureIndex(pane), visible_.at(pane));
    const int pane = visible_.at(pane_) ? pane_ : structurePanes.front();
    const bool changed = pane != pane_;
    show(pane);
    if (changed)
        emit currentChanged(pane);
}
void ObjectPaneTabs::step(int delta) {
    const auto current = std::find(paneOrder.begin(), paneOrder.end(), pane_);
    for (int index = int(current - paneOrder.begin()) + delta;
         index >= 0 && index < int(paneOrder.size()); index += delta)
        if (visible_.at(paneOrder[index])) {
            setCurrentIndex(paneOrder[index]);
            return;
        }
}
void ObjectPaneTabs::follow() {
    const int view = views_->currentIndex();
    const int pane = view == DataView  ? dataPane
                     : view == DdlView ? ddlPane
                     : view == ErdView ? erdPane
                                       : structurePanes[qMax(0, structure_->currentIndex())];
    setCurrentIndex(pane);
}
void ObjectPaneTabs::show(int pane) {
    pane_ = pane;
    const QSignalBlocker viewsBlocked(views_);
    const QSignalBlocker structureBlocked(structure_);
    views_->setCurrentIndex(viewOf(pane));
    const int section = structureIndex(pane);
    if (section >= 0)
        structure_->setCurrentIndex(section);
    const bool sections = section >= 0 && !detailsOnly_;
    if (!sections && structure_->hasFocus())
        views_->setFocus();
    structure_->setVisible(sections);
}
}
