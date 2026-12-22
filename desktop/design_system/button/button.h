#pragma once

#include "design_system/icons.h"
#include <QPushButton>
#include <QStyle>
#include <QVariantAnimation>
#include <optional>

namespace choscordb::design {
enum class ButtonContext { Standard, Choice, Segment, TabAction };
enum class ButtonVariant { Default, Secondary, Outline, Ghost, Destructive, Link };
enum class ButtonSize { ExtraSmall, Small, Default, IconExtraSmall, IconSmall, Icon };

class Button : public QPushButton {
    Q_OBJECT
  public:
    explicit Button(const QString& text, QWidget* parent = nullptr);
    void setDesignIcon(Icon icon);
    void setTrailingIcon(Icon icon);
    void setCustomIcon(const QIcon& icon);
    void setButtonContext(ButtonContext context);
    [[nodiscard]] ButtonContext buttonContext() const;
    void setVariant(ButtonVariant variant);
    [[nodiscard]] ButtonVariant variant() const;
    void setButtonSize(ButtonSize size);
    [[nodiscard]] ButtonSize buttonSize() const;
    void setLoading(bool loading);
    [[nodiscard]] bool isLoading() const;
    [[nodiscard]] QSize sizeHint() const override;

  protected:
    bool event(QEvent* event) override;
    void paintEvent(QPaintEvent* event) override;
    void focusInEvent(QFocusEvent* event) override;
    [[nodiscard]] virtual QStyle::State visualState() const;

  private:
    void animateHover(qreal target);
    [[nodiscard]] qreal hoverAmount(bool hover) const;

    [[nodiscard]] int trailingWidth() const;

    std::optional<Icon> designIcon_;
    std::optional<Icon> trailingIcon_;
    QVariantAnimation* hoverAnimation_ = nullptr;
    QIcon paintedIcon_;
    QColor paintedIconColor_;
    ButtonContext context_ = ButtonContext::Standard;
    ButtonVariant variant_ = ButtonVariant::Default;
    ButtonSize size_ = ButtonSize::Default;
    bool keyboardFocus_ = false;
    bool loading_ = false;
    bool enabledBeforeLoading_ = true;
};
Button* createDismissButton(const QString& accessibleName, QWidget* parent);
}
