#pragma once

#include <QLayout>
#include <QList>

namespace choscordb::design {
class WrapLayout final : public QLayout {
    Q_OBJECT

  public:
    explicit WrapLayout(QWidget* parent);
    ~WrapLayout() override;
    void addItem(QLayoutItem* item) override;
    [[nodiscard]] int count() const override;
    [[nodiscard]] QLayoutItem* itemAt(int index) const override;
    QLayoutItem* takeAt(int index) override;
    [[nodiscard]] Qt::Orientations expandingDirections() const override;
    [[nodiscard]] QSize minimumSize() const override;
    [[nodiscard]] QSize sizeHint() const override;
    void setGeometry(const QRect& rect) override;

  private:
    [[nodiscard]] int wrappedHeight() const;
    int arrange(const QRect& rect, bool apply) const;

    QList<QLayoutItem*> items_;
    int width_ = 0;
};
}
