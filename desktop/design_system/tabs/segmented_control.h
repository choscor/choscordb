#pragma once

#include <QList>
#include <QWidget>

class QHBoxLayout;

namespace choscordb::design {
class Button;

class SegmentedControl final : public QWidget {
    Q_OBJECT
  public:
    explicit SegmentedControl(QWidget* parent = nullptr);
    int segmentCount() const { return int(segments_.size()); }
    void addSegment(Button* segment);
    void addTextSegment(Button* segment);

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;
    void paintEvent(QPaintEvent* event) override;

  private:
    QHBoxLayout* layout_;
    QList<Button*> segments_;
};
}
