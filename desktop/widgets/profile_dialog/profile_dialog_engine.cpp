#include "design_system/button/button.h"
#include "design_system/status_line/status_line.h"
#include "design_system/theme.h"
#include "widgets/profile_dialog/profile_dialog.h"
#include <QComboBox>
#include <QHBoxLayout>
#include <QLabel>
#include <QProgressBar>
#include <QStyle>
#include <QTimer>
#include <QVBoxLayout>
namespace choscordb {
namespace {
constexpr int kEnginePollMilliseconds = 100;
}
void ProfileDialog::createEngineControls() {
    engineText_ = addHelpRow(Tab::General, {}, tr("Engine"));
    engineText_->setObjectName("profileEngineText");
    engineProgress_ = new QProgressBar(engineText_->parentWidget());
    engineProgress_->setObjectName("profileEngineProgress");
    engineProgress_->setAccessibleName(tr("Engine download progress"));
    engineProgress_->setTextVisible(false);
    engineProgress_->hide();
    auto* status = engineText_->parentWidget()->layout();
    const int inset =
        (design::dimension(design::Dimension::Control) - engineText_->fontMetrics().height()) / 2;
    status->setContentsMargins(0, std::max(0, inset), 0, status->contentsMargins().bottom());
    status->addWidget(engineProgress_);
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
    enginePoll_ = new QTimer(this);
    enginePoll_->setInterval(kEnginePollMilliseconds);
    connect(enginePoll_, &QTimer::timeout, this, &ProfileDialog::updateDriverEngine);
    connect(engineAction_, &QPushButton::clicked, this, [this] {
        if (!adapter_)
            return;
        if (!busy())
            statusLine_->clearReport();
        const auto driver = driver_->currentData().toString();
        showDriverEngine(engine_.busy ? adapter_->cancelDriverEngine(driver)
                                      : adapter_->downloadDriverEngine(driver));
    });
}

void ProfileDialog::updateDriverEngine() {
    if (adapter_)
        showDriverEngine(adapter_->driverEngine(driver_->currentData().toString()));
}

void ProfileDialog::showDriverEngine(const DriverEngine& engine) {
    const bool changed = engine.required != engine_.required || engine.action != engine_.action;
    engine_ = engine;
    const QVariant role = engine.failed ? "fieldError" : "description";
    engineText_->setText(engine.text);
    if (engineText_->property("designRole") != role) {
        engineText_->setProperty("designRole", role);
        engineText_->style()->unpolish(engineText_);
        engineText_->style()->polish(engineText_);
    }
    engineProgress_->setValue(engine.percent);
    engineProgress_->setVisible(engine.busy);
    engineAction_->setText(engine.action);
    if (engine.busy)
        enginePoll_->start();
    else
        enginePoll_->stop();
    if (changed)
        updateRowVisibility();
}
}
