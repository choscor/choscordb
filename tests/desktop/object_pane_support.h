#pragma once
#include "app/object_pane_tabs.h"
#include <QTabBar>
#include <QtTest>

inline void clickObjectPane(const choscordb::ObjectPaneTabs* panes, int pane) {
    const auto click = [](QTabBar* bar, const QString& text) {
        for (int index = 0; index < bar->count(); ++index)
            if (bar->isTabVisible(index) && bar->tabText(index) == text)
                QTest::mouseClick(bar, Qt::LeftButton, Qt::NoModifier,
                                  bar->tabRect(index).center());
    };
    const auto title = panes->tabText(pane);
    const auto* views = panes->viewTabs();
    bool isView = false;
    for (int index = 0; index < views->count(); ++index)
        isView |= views->tabText(index) == title;
    if (!isView)
        click(panes->viewTabs(), QStringLiteral("Structure"));
    click(isView ? panes->viewTabs() : panes->structureTabs(), title);
}
