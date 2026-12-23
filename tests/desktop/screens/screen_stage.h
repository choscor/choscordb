#pragma once

#include "app/main_window.h"
#include "design_system/theme.h"
#include <QImage>
#include <QPointer>
#include <QTemporaryDir>
#include <memory>

namespace choscordb {
class DiagnosticsService;
class ObjectExplorer;
class QueryWorkspace;
class SqlEditor;
}

namespace choscordb::test {
class ScreenStage final {
  public:
    explicit ScreenStage(const QString& theme, QSize size = {1120, 720});
    ~ScreenStage();
    ScreenStage(const ScreenStage&) = delete;
    ScreenStage& operator=(const ScreenStage&) = delete;

    [[nodiscard]] QString prepare();
    [[nodiscard]] MainWindow& window() { return *window_; }
    [[nodiscard]] QueryWorkspace& workspace();
    [[nodiscard]] SqlEditor* editor();
    [[nodiscard]] ObjectExplorer* explorer();
    [[nodiscard]] quint64 connection() const { return connection_; }
    [[nodiscard]] QWidget& surface();
    [[nodiscard]] QDialog* dialog() const { return dialog_; }

    [[nodiscard]] QString runSql(const QString& sql);
    [[nodiscard]] QString openTable(int pane);
    [[nodiscard]] QString trigger(const QString& action);
    [[nodiscard]] QString showDialog(QDialog* dialog);
    [[nodiscard]] QString adoptDialog();
    template <typename Widget> Widget* find(const QString& name) {
        return surface().findChild<Widget*>(name);
    }
    [[nodiscard]] QString press(const QString& button);
    void closeDialog();
    void settle();
    [[nodiscard]] QImage picture();

  private:
    [[nodiscard]] QString saveProfiles();
    [[nodiscard]] QString applyTheme();
    void fixTimes();
    QString theme_;
    QSize size_;
    QString previousDirectory_;
    QTemporaryDir directory_;
    std::unique_ptr<DiagnosticsService> diagnostics_;
    std::unique_ptr<MainWindow> window_;
    QPointer<QDialog> dialog_;
    quint64 connection_ = 0;
};

[[nodiscard]] bool waitUntil(const std::function<bool()>& ready);
}
