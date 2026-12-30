#pragma once

#include <QStyledItemDelegate>

namespace choscordb::design {

class MeterCellDelegate final : public QStyledItemDelegate {
  public:
    MeterCellDelegate(int shareRole, int highlightRole, QObject* parent = nullptr);
    void paint(QPainter*, const QStyleOptionViewItem&, const QModelIndex&) const override;
    QSize sizeHint(const QStyleOptionViewItem&, const QModelIndex&) const override;

  private:
    int shareRole_;
    int highlightRole_;
};
}
