#pragma once
#include <QList>
#include <QObject>
#include <QString>
#include <optional>

class QTabBar;
class QWidget;
namespace choscordb {
class ObjectPaneTabs final : public QObject {
    Q_OBJECT
  public:
    explicit ObjectPaneTabs(QWidget* parent);
    QTabBar* viewTabs() const { return views_; }
    QTabBar* structureTabs() const { return structure_; }
    int count() const;
    int currentIndex() const { return pane_; }
    void setCurrentIndex(int pane);
    bool isTabVisible(int pane) const { return visible_.value(pane); }
    QString tabText(int pane) const;
    static bool basicObject(const QString& kind);
    void setObject(const QString& kind, const std::optional<QString>& driver);
    void step(int delta);
  signals:
    void currentChanged(int pane);

  private:
    void setPanes(const QList<bool>& visible, bool detailsOnly);
    void follow();
    void show(int pane);
    QTabBar* views_;
    QTabBar* structure_;
    QList<bool> visible_;
    bool detailsOnly_ = false;
    int pane_ = 0;
};
}
