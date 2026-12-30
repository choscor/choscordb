#pragma once

#include <QHBoxLayout>

namespace choscordb::design {
class BarLayout final : public QHBoxLayout {
  public:
    using QHBoxLayout::QHBoxLayout;
    void setGeometry(const QRect& rect) override;
    [[nodiscard]] QSize sizeHint() const override;
    [[nodiscard]] QSize minimumSize() const override;
    [[nodiscard]] int heightForWidth(int width) const override;
    [[nodiscard]] int minimumHeightForWidth(int width) const override;
    [[nodiscard]] int lineHeight() const;

  private:
    [[nodiscard]] int withOverhang(int height) const;
};
}
