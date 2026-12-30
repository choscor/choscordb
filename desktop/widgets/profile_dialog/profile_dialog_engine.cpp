#include "design_system/button/button.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme.h"
#include "widgets/driver_engine/driver_engine_status.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include <QComboBox>
#include <QHBoxLayout>
#include <QLayout>
namespace choscordb {
void ProfileDialog::createEngineControls() {
    engineStatus_ = new DriverEngineStatus(adapter_, "profileEngine", form_);
    addTabRow(Tab::General, tr("Engine"), engineStatus_);
    auto* status = engineStatus_->layout();
    const int inset =
        (design::dimension(design::Dimension::Control) - engineStatus_->fontMetrics().height()) / 2;
    status->setContentsMargins(0, std::max(0, inset), 0, status->contentsMargins().bottom());
    auto* row = new QWidget(form_);
    auto* layout = new QHBoxLayout(row);
    layout->setContentsMargins(0, 0, 0, 0);
    auto* action = new design::Button({}, row);
    action->setVariant(design::ButtonVariant::Outline);
    engineAction_ = action;
    engineAction_->setObjectName("profileEngineAction");
    layout->addWidget(engineAction_);
    layout->addStretch(1);
    addTabRow(Tab::General, {}, row);
    connect(engineStatus_, &DriverEngineStatus::changed, this, [this] {
        engineAction_->setText(engineStatus_->engine().action);
        updateRowVisibility();
    });
    connect(engineAction_, &QPushButton::clicked, this, [this] {
        if (!busy())
            statusLine_->clearReport();
        if (engineStatus_->engine().busy)
            engineStatus_->cancel();
        else
            engineStatus_->download();
    });
}
}
