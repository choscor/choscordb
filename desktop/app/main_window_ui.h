#pragma once
#include "app/main_window.h"
#include "app/result_pane.h"
#include <QList>

class QAction;
class QDockWidget;
class QFrame;
class QLabel;
class QTabBar;
class QListWidget;
class QMenu;
class QPlainTextEdit;
class QSplitter;
class QStackedWidget;
class QTableView;
class QToolBar;
class QTreeView;
class QWidget;
namespace choscordb {
class FilterField;
class SavedSqlTree;
class SidebarSection;
namespace main_window_detail {
class WorkspaceTabs;
}
namespace design {
class Button;
class StatusLine;
class Text;
}
struct MainWindow::Ui {
    QMenu* fileMenu{};
    QAction* newQuery{};
    QAction* open{};
    QAction* save{};
    QAction* saveAs{};
    QAction* quit{};
    QMenu* editMenu{};
    QMenu* queryMenu{};
    QAction* newConnection{};
    QMenu* viewMenu{};
    QDockWidget* navigator{};
    design::Button* addConnection{};
    design::Button* refreshNavigator{};
    QStackedWidget* sidebarPanels{};
    QListWidget* savedConnections{};
    SidebarSection* pinnedSection{};
    QTreeView* pinnedList{};
    design::Text* pinnedEmpty{};
    FilterField* filter{};
    QTreeView* tree{};
    design::Text* objectsEmpty{};
    SidebarSection* objectSection{};
    FilterField* savedSearch{};
    SidebarSection* savedSection{};
    design::Text* savedStatus{};
    SavedSqlTree* savedFiles{};
    FilterField* historySearch{};
    SidebarSection* historySection{};
    design::Text* historyStatus{};
    QListWidget* historyItems{};
    QAction* resetLayout{};
    QToolBar* toolbar{};
    QAction* run{};
    QAction* runAll{};
    QAction* cancel{};
    design::Button* cancelButton{};
    QAction* querySettings{};
    QSplitter* splitter{};
    main_window_detail::WorkspaceTabs* workspaceTabs{};
    QWidget* toolbarHost{};
    ResultPaneWidgets result{};
    QWidget* resultHeader{};
    QTabBar* statementResults{};
    QAction* stopOnFirstError{};
    QMenu* rowLimit{};
    QMenu* rowsMenu{};
    QMenu* safetyLevel{};
    QAction* explain{};
    QLabel* connectionTag{};
    QFrame* connectionToneLine{};
    QList<QAction*> searchActions{};
    ToastRegion* toast{};
};
}
