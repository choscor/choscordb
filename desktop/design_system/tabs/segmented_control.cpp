#include "design_system/tabs/segmented_control.h"
#include "design_system/button/button.h"
#include "design_system/metrics/metrics.h"
#include "design_system/metrics/pixel_frame.h"
#include "design_system/theme.h"
#include <QHBoxLayout>
#include <QKeyEvent>
#include <QPainter>

namespace choscordb::design {
SegmentedControl::SegmentedControl(QWidget* parent)
    : QWidget(parent), layout_(new QHBoxLayout(this)) {
    const int inset = spacing(Spacing::Half);
    layout_->setContentsMargins(inset, inset, inset, inset);
    layout_->setSpacing(0);
    setFixedHeight(dimension(Dimension::Tab));
}
void SegmentedControl::addSegment(Button* segment) {
    segment->setParent(this);
    segment->setButtonContext(ButtonContext::Segment);
    segment->setVariant(ButtonVariant::Ghost);
    segment->setButtonSize(ButtonSize::Icon);
    segment->setCheckable(true);
    segment->setMinimumWidth(0);
    segment->setMaximumWidth(QWIDGETSIZE_MAX);
    segment->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Fixed);
    layout_->addWidget(segment, 1);
    segments_.append(segment);
    segment->installEventFilter(this);
}
bool SegmentedControl::eventFilter(QObject* watched, QEvent* event) {
    if (event->type() != QEvent::KeyPress)
        return QWidget::eventFilter(watched, event);
    const auto key = static_cast<QKeyEvent*>(event)->key();
    const int step = key == Qt::Key_Right ? 1 : key == Qt::Key_Left ? -1 : 0;
    const auto index = segments_.indexOf(qobject_cast<Button*>(watched));
    if (!step || index < 0)
        return QWidget::eventFilter(watched, event);
    auto next = index;
    do
        next = (next + step + segments_.size()) % segments_.size();
    while (next != index && (segments_.at(next)->isHidden() || !segments_.at(next)->isEnabled()));
    segments_.at(next)->setFocus(Qt::TabFocusReason);
    segments_.at(next)->click();
    return true;
}
void SegmentedControl::addTextSegment(Button* segment) {
    addSegment(segment);
    segment->setButtonSize(ButtonSize::Default);
    segment->setMinimumWidth(0);
}
void SegmentedControl::paintEvent(QPaintEvent*) {
    QPainter painter(this);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);
    painter.setBrush(resolvedThemeForWidget(*this).colors.recessed);
    const int rounding = radius(Radius::Large);
    painter.drawRoundedRect(pixelFrame(painter, rect()).outer, rounding, rounding);
}
}
