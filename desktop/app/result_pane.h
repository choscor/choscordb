#pragma once
#include "app/query_workspace.h"
#include <QList>
#include <functional>

class QBoxLayout;
class QLabel;
class QPlainTextEdit;
class QStackedWidget;
class QTabBar;
class QTableView;
class QWidget;
namespace choscordb {
namespace design {
class Button;
class PendingBar;
class StatusLine;
class Text;
}
class ResultFilterBar;
class RowPanel;
struct GridEditBarNames {
    const char *bar, *summary, *undoEdit, *redoEdit, *discardEdits, *applyEdits;
};
struct GridEditBar {
    design::PendingBar* bar;
    design::Button *undoEdit, *redoEdit, *discardEdits, *applyEdits;
};
struct ResultPaneNames {
    const char *views, *grid, *messages, *footer, *summary, *outcome, *duration, *page, *rows,
        *previous, *next, *exportResult, *editReason, *addRow, *rowCommands;
    GridEditBarNames edits;
};
struct ResultPaneText {
    QString grid, messages, idle;
};
struct ResultPaneWidgets {
    QStackedWidget* views{};
    QTableView* grid{};
    QPlainTextEdit* messages{};
    design::StatusLine* footer{};
    design::Text *summary{}, *outcome{}, *duration{}, *page{}, *rows{};
    design::Button *previous{}, *next{}, *exportResult{}, *addRow{}, *rowPanelToggle{};
    RowPanel* rowPanel{};
    ResultFilterBar* filter{};
    QString rowCommands;
    GridEditBar edits{};
    QLabel* editReason{};
    void addActionsTo(QBoxLayout& layout) const;
    void chainTabOrder(QList<QWidget*> leading) const;
    QueryWorkspace::Widgets workspaceWidgets(QAction* run, QAction* runAll, QAction* cancel,
                                             QAction* newConnection,
                                             std::function<SqlEditor*()> currentEditor,
                                             QWidget* dialogParent) const;
};
ResultPaneWidgets createResultPane(const ResultPaneNames& names, const ResultPaneText& text,
                                   QWidget* parent, QWidget* actionParent);
QTabBar* createResultTabs(QStackedWidget* views, const char* name, QWidget* parent);
void followExecutionPane(QueryWorkspace* workspace, QStackedWidget* views);
}
