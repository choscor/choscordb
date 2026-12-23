#include "app/main_window_ui_connection.h"
#include "design_system/button/button.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/separator/separator.h"
#include "design_system/status_line/status_line.h"
#include <QCoreApplication>
#include <QHBoxLayout>
#include <QLabel>
#include <QMenu>
#include <QToolBar>
#include <QVBoxLayout>

namespace choscordb {
namespace {
QString tr(const char* text) {
    return QCoreApplication::translate("MainWindow", text);
}
}

ConnectionToolbar buildConnectionToolbar(QToolBar* toolbar) {
    auto* connection = new design::Button(tr("Choose connection"), toolbar);
    connection->setObjectName("queryConnectionButton");
    connection->setDesignIcon(design::Icon::Database);
    connection->setTrailingIcon(design::Icon::CaretUpDown);
    connection->setVariant(design::ButtonVariant::Outline);
    connection->setButtonSize(design::ButtonSize::Small);
    connection->setMaximumWidth(design::dimension(design::Dimension::DocumentTabWidth) * 2);
    toolbar->addWidget(connection);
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
    auto* rowLimit = new QMenu(tr("Row limit"), menu);
    rowLimit->setObjectName("rowLimitMenu");
    auto* safety = new QMenu(tr("Safety level"), menu);
    safety->setObjectName("safetyLevelMenu");
    safety->setToolTipsVisible(true);
    QObject::connect(options, &QPushButton::clicked, menu, [options, menu] {
        design::popupContextMenu(*menu, options->mapToGlobal(options->rect().bottomLeft()));
    });
    return {connection, rowLimit, menu, safety};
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
    auto* tag = new QLabel(footer);
    tag->setObjectName("connectionTag");
    tag->setProperty("designRole", "badge");
    tag->hide();
    footer->setLeadingWidget(tag);
    column->addWidget(footer);
    return {row, tag, line};
}
}
