#pragma once
#include "app/query_workspace.h"
#include <functional>

class QHBoxLayout;
class QLabel;
class QPlainTextEdit;
class QStackedWidget;
class QTableView;
class QWidget;
namespace choscordb {
namespace design {
class Button;
class StatusLine;
class Text;
}
struct GridEditBarNames {
    const char *bar, *addRow, *deleteRows, *restoreRows, *setNull, *undoEdit, *redoEdit,
        *discardEdits, *applyEdits;
};
struct GridEditBar {
    QWidget* bar;
    design::Button *addRow, *deleteRows, *restoreRows, *setNull, *undoEdit, *redoEdit,
        *discardEdits, *applyEdits;
};
struct ResultPaneNames {
    const char *views, *grid, *messages, *header, *tabs, *footer, *summary, *outcome, *duration,
        *page, *rows, *visibleSize, *previous, *next, *exportResult, *editReason;
    GridEditBarNames edits;
};
struct ResultPaneText {
    QString grid, messages, idle;
};
struct ResultPaneWidgets {
    QStackedWidget* views{};
    QTableView* grid{};
    QPlainTextEdit* messages{};
    QWidget* header{};
    QHBoxLayout* headerLayout{};
    design::StatusLine* footer{};
    design::Text *summary{}, *outcome{}, *duration{}, *page{}, *rows{}, *visibleSize{};
    design::Button *previous{}, *next{}, *exportResult{};
    GridEditBar edits{};
    QLabel* editReason{};
    QueryWorkspace::Widgets workspaceWidgets(QAction* run, QAction* runAll, QAction* cancel,
                                             QAction* newConnection,
                                             std::function<SqlEditor*()> currentEditor,
                                             QWidget* dialogParent) const;
};
ResultPaneWidgets createResultPane(const ResultPaneNames& names, const ResultPaneText& text,
                                   QWidget* parent, QWidget* actionParent = nullptr);
void followExecutionPane(QueryWorkspace* workspace, QStackedWidget* views);
}
