#pragma once
#include <QList>
#include <QObject>
#include <QString>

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
    void setColumnsLabel(const QString& label);
    void setPanes(const QList<bool>& visible, bool detailsOnly);
    void step(int delta);
  signals:
    void currentChanged(int pane);

  private:
    void follow();
    void show(int pane);
    QTabBar* views_;
    QTabBar* structure_;
    QList<bool> visible_;
    bool detailsOnly_ = false;
    int pane_ = 0;
};
}
