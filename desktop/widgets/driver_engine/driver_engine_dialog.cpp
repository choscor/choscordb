#include "widgets/driver_engine/driver_engine_dialog.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include "widgets/driver_engine/driver_engine_status.h"
#include <QLabel>
#include <QVBoxLayout>

namespace choscordb {
DriverEngineDialog::DriverEngineDialog(EngineAdapter* adapter, const QString& driver,
                                       const QString& title, const QString& description,
                                       QWidget* parent)
    : DialogShell(parent) {
    setObjectName("driverEngineDialog");
    setWindowTitle(title);
    setAppModal();
    resize(design::dialogInitialSize(design::DialogSize::Short));
    auto* sections = createSections();
    auto* heading = new design::Text(title, sections->headerLayout()->parentWidget());
    heading->setTextStyle(design::TextStyle::Headline);
    sections->headerLayout()->addWidget(heading);
    auto* body = sections->bodyLayout();
    auto* reason = createDescription(description, body->parentWidget());
    reason->setWordWrap(true);
    body->addWidget(reason);
    status_ = new DriverEngineStatus(adapter, "driverEngine", body->parentWidget());
    body->addWidget(status_);
    body->addStretch(1);
    auto* cancel = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    cancel->setObjectName("driverEngineCancel");
    download_ = sections->addAction(design::DialogActionRole::Primary, {});
    download_->setObjectName("driverEngineDownload");
    download_->setDefault(true);
    connect(cancel, &QPushButton::clicked, this, &QDialog::reject);
    connect(download_, &QPushButton::clicked, status_, &DriverEngineStatus::download);
    connect(status_, &DriverEngineStatus::changed, this, &DriverEngineDialog::sync);
    status_->setDriver(driver);
    download_->setFocus();
}

void DriverEngineDialog::sync() {
    const auto& engine = status_->engine();
    download_->setEnabled(!engine.busy);
    if (engine.action.isEmpty())
        accept();
    else if (!engine.busy)
        download_->setText(engine.action);
}

void DriverEngineDialog::reject() {
    if (status_->engine().busy)
        status_->cancel();
    DialogShell::reject();
}
}
