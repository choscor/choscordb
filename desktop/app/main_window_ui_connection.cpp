#include "app/main_window_ui_connection.h"
#include "design_system/button/button.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/separator/separator.h"
#include "design_system/status_line/status_line.h"
#include <QComboBox>
#include <QCoreApplication>
#include <QHBoxLayout>
#include <QLabel>
#include <QMenu>
#include <QToolBar>
#include <QVBoxLayout>

namespace choscordb {
namespace {
QComboBox* addSelect(QToolBar* toolbar, const char* name, const QString& label,
                     const QString& tip) {
    auto* select = new QComboBox(toolbar);
    select->setObjectName(QString::fromLatin1(name));
    select->setAccessibleName(label);
    select->setToolTip(tip);
    toolbar->addWidget(select);
    return select;
}
QString tr(const char* text) {
    return QCoreApplication::translate("MainWindow", text);
}
}

ConnectionToolbar buildConnectionToolbar(QToolBar* toolbar) {
    auto* rowLimit =
        addSelect(toolbar, "rowLimit", tr("Row limit for SELECT"), tr("Row limit for SELECT"));
    rowLimit->setSizeAdjustPolicy(QComboBox::AdjustToContents);
    auto* options = new design::Button({}, toolbar);
    options->setObjectName("queryOptionsButton");
    options->setAccessibleName(tr("Query options"));
    options->setToolTip(tr("Query options"));
    options->setDesignIcon(design::Icon::Settings);
    options->setVariant(design::ButtonVariant::Outline);
    options->setButtonSize(design::ButtonSize::IconSmall);
    toolbar->addWidget(options);
    auto* menu = new QMenu(options);
    menu->setObjectName("queryOptionsMenu");
    auto* safety = new QMenu(tr("Safety level"), menu);
    safety->setObjectName("safetyLevelMenu");
    safety->setToolTipsVisible(true);
    QObject::connect(options, &QPushButton::clicked, menu, [options, menu] {
        design::popupContextMenu(*menu, options->mapToGlobal(options->rect().bottomLeft()));
    });
    return {rowLimit, menu, safety};
}

ResultFooterRow buildResultFooterRow(design::StatusLine* footer) {
    auto* row = new QWidget;
    row->setObjectName("sqlResultFooterRow");
    auto* column = new QVBoxLayout(row);
    column->setContentsMargins(0, 0, 0, 0);
    column->setSpacing(0);
    auto* line = design::createToneLine(row);
    line->setObjectName("connectionToneLine");
    column->addWidget(line);
    auto* layout = new QHBoxLayout;
    layout->setContentsMargins(design::spacing(design::Spacing::Two), 0, 0, 0);
    layout->setSpacing(design::spacing(design::Spacing::Two));
    auto* tag = new QLabel(row);
    tag->setObjectName("connectionTag");
    tag->setProperty("designRole", "badge");
    tag->hide();
    layout->addWidget(tag);
    layout->addWidget(footer, 1);
    column->addLayout(layout);
    return {row, tag, line};
}
}
