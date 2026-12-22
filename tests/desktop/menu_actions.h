#pragma once
#include <QAction>
#include <QMenu>

inline QList<QAction*> menuActions(const QMenu* menu) {
    QList<QAction*> output;
    for (auto* action : menu->actions()) {
        output.append(action);
        if (action->menu())
            output.append(menuActions(action->menu()));
    }
    return output;
}
inline QAction* menuAction(const QMenu* menu, const QString& name) {
    for (auto* action : menuActions(menu))
        if (action->objectName() == name)
            return action;
    return nullptr;
}
