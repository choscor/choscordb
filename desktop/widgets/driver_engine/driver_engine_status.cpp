#include "widgets/driver_engine/driver_engine_status.h"
#include "design_system/theme.h"
#include "widgets/help_text/help_text.h"
#include <QProgressBar>
#include <QStyle>
#include <QTimer>
#include <QVBoxLayout>

namespace choscordb {
namespace {
constexpr int kEnginePollMilliseconds = 100;
}
DriverEngineStatus::DriverEngineStatus(EngineAdapter* adapter, const QString& objectPrefix,
                                       QWidget* parent)
    : QWidget(parent), adapter_(adapter) {
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, design::spacing(design::Spacing::One));
    layout->setSpacing(design::spacing(design::Spacing::OneHalf));
    text_ = new HelpText({}, this);
    text_->setObjectName(objectPrefix + "Text");
    layout->addWidget(text_);
    progress_ = new QProgressBar(this);
    progress_->setObjectName(objectPrefix + "Progress");
    progress_->setAccessibleName(tr("Engine download progress"));
    progress_->setTextVisible(false);
    progress_->hide();
    layout->addWidget(progress_);
    poll_ = new QTimer(this);
    poll_->setInterval(kEnginePollMilliseconds);
    connect(poll_, &QTimer::timeout, this, &DriverEngineStatus::refresh);
}

void DriverEngineStatus::setDriver(const QString& driver) {
    driver_ = driver;
    refresh();
}

void DriverEngineStatus::refresh() {
    if (adapter_)
        show(adapter_->driverEngine(driver_));
}

void DriverEngineStatus::download() {
    if (adapter_)
        show(adapter_->downloadDriverEngine(driver_));
}

void DriverEngineStatus::cancel() {
    if (adapter_)
        show(adapter_->cancelDriverEngine(driver_));
}

void DriverEngineStatus::show(const DriverEngine& engine) {
    const bool differs = engine.required != engine_.required || engine.action != engine_.action;
    engine_ = engine;
    const QVariant role = engine.failed ? "fieldError" : "description";
    text_->setText(engine.text);
    if (text_->property("designRole") != role) {
        text_->setProperty("designRole", role);
        text_->style()->unpolish(text_);
        text_->style()->polish(text_);
    }
    progress_->setValue(engine.percent);
    progress_->setVisible(engine.busy);
    if (engine.busy)
        poll_->start();
    else
        poll_->stop();
    if (differs)
        emit changed();
}
}
