#pragma once
#include <QElapsedTimer>
#include <QJsonObject>
#include <QObject>
#include <functional>
class QTabWidget;
class QTableView;
namespace choscordb {
class MainWindow;
class QueryWorkspace;
}
class SessionLoad final : public QObject {
  public:
    struct Hooks {
        std::function<void(const QString& phase)> phase;
        std::function<void(const QString& error, const QJsonObject& report)> done;
    };
    SessionLoad(choscordb::MainWindow& window, int minutes, Hooks hooks, QObject* parent);
    void start();

  private:
    void step(const char* phase, void (SessionLoad::*action)());
    void openTab();
    void runQuery();
    void rowsShown();
    void scrollGrid();
    void switchTab();
    void returnToTab();
    void openQuickSearch();
    void typeQuickSearch();
    void openSettings();
    void closeDialogs();
    void closeTab();
    void endCycle();
    bool sample(const QString& name);
    void finish(const QString& error);
    choscordb::MainWindow& window_;
    choscordb::QueryWorkspace* workspace_;
    QTabWidget* tabs_;
    QTableView* grid_;
    int minutes_;
    Hooks hooks_;
    QJsonObject report_;
    QElapsedTimer elapsed_, progress_;
    quint64 connection_ = 0;
    qint64 cycle_ = 0;
    int scrolls_ = 0;
    bool waitingRows_ = false, warm_ = false, finished_ = false;
};
