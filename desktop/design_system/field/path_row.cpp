#include "design_system/field/path_row.h"
#include "design_system/button/button.h"
#include "design_system/field/field.h"
#include "design_system/metrics/metrics.h"
#include <QHBoxLayout>
#include <QLineEdit>

namespace choscordb::design {
PathRow::PathRow(QLineEdit* field, QWidget* parent)
    : QWidget(parent), validation_(new FieldValidation(field, this)),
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
}
