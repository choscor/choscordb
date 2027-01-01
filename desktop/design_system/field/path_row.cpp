#include "design_system/field/path_row.h"
#include "design_system/button/button.h"
#include "design_system/field/field.h"
#include "design_system/metrics/metrics.h"
#include <QHBoxLayout>
#include <QKeyEvent>
#include <QLineEdit>
#include <utility>

namespace choscordb::design {
PathRow::PathRow(QLineEdit* field, QWidget* parent)
    : QWidget(parent), field_(field), validation_(new FieldValidation(field, this)),
      browse_(new Button(QObject::tr("Browse…"), this)) {
    auto* layout = new QHBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(spacing(Spacing::Two));
    layout->addWidget(validation_, 1);
    browse_->setVariant(ButtonVariant::Outline);
    layout->addWidget(browse_, 0, Qt::AlignTop);
    setFocusProxy(field);
    setTabOrder(field, browse_);
}
void PathRow::reviewBeforeAccept(std::function<void()> review) {
    review_ = std::move(review);
    field_->installEventFilter(this);
}
bool PathRow::eventFilter(QObject* watched, QEvent* event) {
    if (watched == field_ && event->type() == QEvent::KeyPress) {
        const auto key = static_cast<QKeyEvent*>(event)->key();
        if (key == Qt::Key_Return || key == Qt::Key_Enter) {
            review_();
            return true;
        }
    }
    return QWidget::eventFilter(watched, event);
}
}
