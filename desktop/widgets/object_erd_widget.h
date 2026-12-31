#pragma once

#include "bridge/engine_adapter.h"
#include <QGraphicsView>
#include <QHash>
#include <QPoint>
#include <QWidget>

class QGraphicsRectItem;
class QGraphicsScene;
class QLabel;

namespace choscordb {
class FilterField;
}

namespace choscordb {

class ObjectErdWidget final : public QWidget {
    Q_OBJECT
  public:
    explicit ObjectErdWidget(QWidget* parent = nullptr);
    void setGraph(const ObjectGraph& graph, const QString& selectedId);
    void clearGraph();
    const ObjectGraph& graph() const { return graph_; }
    QWidget* searchBar() const { return searchBar_; }
    qreal zoomFactor() const;
    void fitGraph();

  signals:
    void tableActivated(const QString& id, const QString& qualifiedName);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;
    void changeEvent(QEvent* event) override;

  private:
    QSet<QString> markedTables() const;
    void render();
    void initialView();
    void zoom(qreal factor);
    void fitByUser();
    void zoomAt(qreal factor, const QPoint& anchor);
    void activate(const QString& id);
    void showZoomLevel();
    void search(const QString& text);
    ObjectGraph graph_;
    QString centerId_;
    QString selectedId_;
    QGraphicsView* view_;
    QGraphicsScene* scene_;
    QLabel* zoomLevel_ = nullptr;
    QWidget* searchBar_ = nullptr;
    FilterField* search_ = nullptr;
    QLabel* matches_ = nullptr;
    QHash<QString, QGraphicsRectItem*> boxes_;
    qreal horizontalWidth_ = 0;
    qreal minZoom_ = 0.1;
    bool stacked_ = false;
    bool schema_ = false;
    bool denseLayout_ = false;
    bool userNavigated_ = false;
    bool panning_ = false;
    QPoint panStart_;
    QPoint scrollStart_;
};

}
