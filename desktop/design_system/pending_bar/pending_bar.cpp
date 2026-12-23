#include "design_system/pending_bar/pending_bar.h"
#include "design_system/button/button.h"
#include "design_system/field/focus_indicator.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include <QHBoxLayout>
#include <QPointer>

namespace choscordb::design {
PendingBar::PendingBar(const char* name, const char* summaryName, QWidget* parent)
    : QWidget(parent), layout_(new QHBoxLayout(this)), summary_(new Text({}, this)) {
    setObjectName(name);
    setAccessibleName(tr("Unsaved changes"));
    layout_->setContentsMargins(0, 0, 0, 0);
    layout_->setSpacing(spacing(Spacing::One));
    summary_->setObjectName(summaryName);
    summary_->setTextStyle(TextStyle::Callout);
    summary_->setWeight(QFont::Medium);
    layout_->addWidget(summary_);
    layout_->addSpacing(spacing(Spacing::One));
    hide();
}
void PendingBar::returnFocusTo(QWidget* target) {
    moveLostFocus(this, [target = QPointer<QWidget>(target)] { return target.data(); });
}
void PendingBar::setSummary(const QString& summary) {
    if (summary_->text() == summary)
        return;
    summary_->setText(summary);
    summary_->setToolTip(summary);
    summary_->setAccessibleName(summary);
    updateGeometry();
}
Button* PendingBar::add(const QString& text, const QString& label, const char* name) {
    auto* button = new Button(text, this);
    button->setObjectName(name);
    button->setAccessibleName(label);
    button->setToolTip(label);
    button->setVariant(ButtonVariant::Outline);
    button->setButtonSize(text.isEmpty() ? ButtonSize::IconSmall : ButtonSize::Small);
    button->setEnabled(false);
    layout_->addWidget(button);
    return button;
}
Button* PendingBar::addStep(const QString& label, const char* name, bool redo) {
    auto* button = add({}, label, name);
    button->setDesignIcon(redo ? Icon::Redo : Icon::Undo);
    return button;
}
Button* PendingBar::addDiscard(const char* name) {
    return add(tr("Discard"), tr("Discard changes…"), name);
}
Button* PendingBar::addApply(const char* name) {
    auto* button = add(tr("Apply…"), tr("Apply changes…"), name);
    button->setVariant(ButtonVariant::Default);
    return button;
}
}
