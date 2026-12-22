#pragma once
#include <QAction>
#include <QMenu>
#include <ranges>

inline QList<QAction*> menuActions(const QMenu* menu) {
    if (!menu)
        return {};
    auto output = menu->actions();
    for (qsizetype i = 0; i < output.size(); ++i)
        if (const auto* submenu = output.at(i)->menu())
            for (auto* action : submenu->actions() | std::views::reverse)
                output.insert(i + 1, action);
    return output;
}
inline QAction* menuAction(const QMenu* menu, const QString& name) {
    for (auto* action : menuActions(menu))
        if (action->objectName() == name)
            return action;
    return nullptr;
}
