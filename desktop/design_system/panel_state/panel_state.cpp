#include "design_system/panel_state/panel_state.h"

#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include "design_system/theme.h"

#include <QBoxLayout>
#include <QEvent>
#include <QStyle>

namespace choscordb::design {

namespace {

class PanelStateIcon final : public QLabel {
  public:
    PanelStateIcon(Icon icon, QWidget* parent) : QLabel(parent), icon_(icon) {
        setObjectName("panelStateIcon");
        setProperty("panelStateIcon", true);
        setAlignment(Qt::AlignCenter);
        refresh();
    }

  protected:
    bool event(QEvent* event) override {
        const auto result = QLabel::event(event);
        if (event->type() == QEvent::PaletteChange || event->type() == QEvent::StyleChange ||
            event->type() == QEvent::DevicePixelRatioChange)
            refresh();
        return result;
    }

  private:
    void refresh() {
        const auto color = resolvedThemeForWidget(*this).colors.textSubtle;
        const auto scale = devicePixelRatioF();
        if (color == color_ && pixmap().devicePixelRatioF() == scale)
            return;
        color_ = color;
        const int size = dimension(Dimension::PanelStateIcon);
        setPixmap(themedIcon(icon_, color, size).pixmap(QSize(size, size), scale));
    }

    Icon icon_;
    QColor color_;
};

}

Text* createPanelStateText(const QString& text, QWidget* parent) {
    auto* label = new Text(text, parent);
    label->setWordWrap(true);
    label->setAlignment(Qt::AlignCenter);
    label->setProperty("panelState", true);
    label->setTextFormat(Qt::PlainText);
    showPanelState(label, text.isEmpty() ? PanelStateKind::Hidden : PanelStateKind::Empty, text);
    return label;
}

QWidget* createIconPanelState(Icon icon, Text* label, QWidget* parent) {
    auto* group = new QWidget(parent);
    group->setProperty("panelStateGroup", true);
    auto* layout = new QVBoxLayout(group);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(spacing(Spacing::Three));
    layout->addWidget(new PanelStateIcon(icon, group));
    layout->addWidget(label);
    label->setAlignment(Qt::AlignHCenter | Qt::AlignTop);
    label->style()->unpolish(label);
    label->style()->polish(label);
    return group;
}

void showPanelState(Text* label, PanelStateKind kind, const QString& text) {
    const bool failed = kind == PanelStateKind::Failed;
    label->setProperty("designRole", failed ? "fieldError" : "description");
    label->setProperty("state", failed ? "error" : "");
    label->setText(text);
    label->setAccessibleName(text);
    label->style()->unpolish(label);
    label->style()->polish(label);
    label->setVisible(kind != PanelStateKind::Hidden && !text.isEmpty());
}

}
