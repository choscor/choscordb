#include "app/main_window.h"
#include "app/updater.h"
#include "bridge/application_data.h"
#include "bridge/engine_adapter.h"
#include "bridge/update_flow.h"
#include "bridge/update_session.h"
#include "design_system/button/button.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/metrics/metrics.h"
#include "design_system/text/text.h"
#include "widgets/screen_state/screen_state.h"

#include <QApplication>
#include <QDesktopServices>
#include <QFutureWatcher>
#include <QHBoxLayout>
#include <QLabel>
#include <QMenu>
#include <QMenuBar>
#include <QPointer>
#include <QProgressBar>
#include <QSignalBlocker>
#include <QStandardPaths>
#include <QThreadPool>
#include <QTimer>
#include <QVBoxLayout>
#include <QtConcurrentRun>
#include <algorithm>
#include <memory>
#include <optional>
#include <utility>

namespace choscordb {
namespace {
#ifdef Q_OS_WIN
constexpr auto platform = "windows";
constexpr auto architecture = "x64";
#else
constexpr auto platform = "linux";
constexpr auto architecture = "x86_64";
#endif

QByteArray updatePublicKey() {
    return QByteArray::fromBase64(QByteArray(CHOSCORDB_UPDATE_PUBLIC_KEY));
}

void report(QWidget* parent, const QString& title, const QString& detail) {
    ConfirmationDialog dialog(QMessageBox::Warning, title, detail, QMessageBox::Ok, parent);
    dialog.setTextFormat(Qt::PlainText);
    dialog.exec();
}

#ifdef Q_OS_LINUX
void offerManualUpdate(const QUrl& url, const QString& detail) {
    if (ConfirmationDialog::confirm(
            nullptr, QObject::tr("Manual update available"),
            detail + QObject::tr(" Open the verified release download page?"),
            QObject::tr("Open download page"), ConfirmationDialog::Consequence::Safe))
        QDesktopServices::openUrl(url);
}
#endif

class UpdateProgressDialog final : public DialogShell {
  public:
    explicit UpdateProgressDialog(QWidget* parent) : DialogShell(parent) {
        setObjectName(QStringLiteral("updateDownloadProgress"));
        setWindowTitle(tr("ChoscorDB update"));
        auto* sections = createSections();
        auto* title = new design::Text(tr("Updating ChoscorDB"), sections);
        title->setTextStyle(design::TextStyle::Headline);
        sections->headerLayout()->addWidget(title);
        auto* dismiss = sections->addDismissButton(tr("Cancel update download"));
        dismiss->setObjectName(QStringLiteral("updateDownloadDismiss"));
        connect(dismiss, &QPushButton::clicked, this, &QDialog::reject);
        auto* body = sections->bodyLayout();
        message_ = createDescription(tr("Downloading update…"), sections);
        body->addWidget(message_);
        progress_ = new QProgressBar(sections);
        progress_->setObjectName(QStringLiteral("updateDownloadProgressBar"));
        progress_->setRange(0, 1000);
        progress_->setValue(0);
        progress_->setTextVisible(false);
        body->addWidget(progress_);
        auto* cancel = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
        cancel->setObjectName(QStringLiteral("cancelUpdateDownload"));
        connect(cancel, &QPushButton::clicked, this, &QDialog::reject);
        resize(design::dialogInitialSize(design::DialogSize::Short));
        setAppModal();
    }
    void setProgress(int value) { progress_->setValue(value); }
    void setVerifying() {
        message_->setText(tr("Verifying downloaded update…"));
        progress_->setRange(0, 0);
    }

  private:
    QLabel* message_ = nullptr;
    QProgressBar* progress_ = nullptr;
};

class NativeUpdater final : public QObject {
  public:
    explicit NativeUpdater(MainWindow& window) : QObject(&window), window_(&window) {
        session_ = std::make_shared<UpdateSession>(
            UpdateSource{.feedBase = CHOSCORDB_UPDATE_BASE_URL,
                         .publicKey = updatePublicKey(),
                         .platform = platform,
                         .architecture = architecture,
                         .repository = CHOSCORDB_UPDATE_REPOSITORY});
        consentDirectory_ = platformDataDirectory();
#ifdef CHOSCORDB_TEST_UPDATER_MENU
        const auto testDataDirectory = qEnvironmentVariable("CHOSCORDB_TEST_UPDATE_DATA_DIR");
        if (!testDataDirectory.isEmpty())
            consentDirectory_ = testDataDirectory;
#endif
        consentPool_.setMaxThreadCount(1);
#ifdef Q_OS_WIN
        QTimer::singleShot(0, this, [this] {
            auto* watcher = new QFutureWatcher<bool>(this);
            connect(watcher, &QFutureWatcher<bool>::finished, this, [this, watcher] {
                const bool failed = watcher->result();
                watcher->deleteLater();
                if (failed && window_)
                    report(window_, tr("Could not install the update"),
                           tr("The installer could not complete the upgrade. Your previous version "
                              "remains available. Please try again or install manually."));
            });
            watcher->setFuture(QtConcurrent::run([] { return takeWindowsUpdateFailure(); }));
        });
#endif
        auto* menu = window.findChild<QMenu*>(QStringLiteral("helpMenu"));
        auto* anchor = window.findChild<QAction*>(QStringLiteral("exportDiagnostics"));
        Q_ASSERT(menu && anchor);
        const auto add = [menu, anchor](const QString& text) {
            auto* action = new QAction(text, menu);
            menu->insertAction(anchor, action);
            return action;
        };
        auto* check = add(tr("Check for updates…"));
        check->setObjectName(QStringLiteral("checkForUpdates"));
        check->setMenuRole(QAction::ApplicationSpecificRole);
        connect(check, &QAction::triggered, this, [this] { checkForUpdates(true); });
        installAction_ = add(tr("Install downloaded update…"));
        installAction_->setObjectName(QStringLiteral("installDownloadedUpdate"));
        installAction_->setMenuRole(QAction::ApplicationSpecificRole);
        installAction_->setEnabled(false);
        connect(installAction_, &QAction::triggered, this, [this] { promptToInstall(); });
        auto* automatic = add(tr("Check for updates automatically"));
        automaticAction_ = automatic;
        automatic->setObjectName(QStringLiteral("automaticUpdateChecks"));
        automatic->setCheckable(true);
        automatic->setEnabled(false);
        status_ = add(QString());
        status_->setObjectName(QStringLiteral("updateStatus"));
        status_->setEnabled(false);
        status_->setVisible(false);
        menu->insertSeparator(anchor);
        connect(automatic, &QAction::toggled, this, [this](bool enabled) {
            persistConsent(enabled);
            if (enabled) {
                timer_.start();
                checkForUpdates(false);
            } else {
                timer_.stop();
            }
        });
        timer_.setInterval(updateCheckInterval());
        connect(&timer_, &QTimer::timeout, this, [this] { checkForUpdates(false); });
        progressTimer_.setInterval(updateProgressPollInterval());
        connect(&progressTimer_, &QTimer::timeout, this, [this] {
            if (!progress_)
                return;
            const auto progress = session_->progress();
            if (progress.verifying)
                showingVerification_ = true;
            if (showingVerification_)
                progress_->setVerifying();
            else if (progress.permille)
                progress_->setProgress(*progress.permille);
        });
        loadConsent();
    }

    ~NativeUpdater() override {
        auto session = std::move(session_);
        session->cancel();
        (void)QtConcurrent::run(&consentPool_, [session = std::move(session)] { (void)session; });
    }

#ifdef CHOSCORDB_TEST_UPDATER_MENU
    void markDownloadedReadyForTest() {
        step(UpdateFlow::Event::Check);
        step(UpdateFlow::Event::Found);
        flow_.download(QStringLiteral("99.0.0"));
        flow_.downloaded(true, false);
        showInstallAction();
    }
#endif

  private:
    UpdateFlow::Step step(UpdateFlow::Event event) {
        auto result = flow_.step(event);
        showFlow();
        return result;
    }
    void showFlow() {
        if (status_ &&
            EngineAdapter::updaterPresentation(flow_.state()).body != PanelBody::FailedPlaceholder)
            status_->setVisible(false);
        showInstallAction();
    }
    void showInstallAction() {
        if (installAction_)
            installAction_->setEnabled(flow_.staged());
    }
    void presentFailure(const QString& detail) {
        const auto shown = EngineAdapter::updaterPresentation(UpdaterState::Failed, detail);
        if (status_) {
            status_->setText(shown.message);
            status_->setVisible(flow_.state() == UpdaterState::Failed);
        }
        if (window_)
            showPresentationToast(window_, shown);
    }
    void loadConsent() {
        const auto directory = consentDirectory_;
        auto* watcher = new QFutureWatcher<SavedUpdateConsent>(this);
        connect(watcher, &QFutureWatcher<SavedUpdateConsent>::finished, this, [this, watcher] {
            const auto result = watcher->result();
            watcher->deleteLater();
            if (!window_ || !automaticAction_)
                return;
            automaticAction_->setEnabled(true);
            if (!result.error.isEmpty())
                report(window_, tr("Automatic update checks"), result.error);
            if (result.value) {
                consent_.loaded(*result.value);
                const QSignalBlocker blocker(automaticAction_);
                automaticAction_->setChecked(*result.value);
                if (*result.value) {
                    timer_.start();
                    QTimer::singleShot(updateStartupCheckDelay(), this,
                                       [this] { checkForUpdates(false); });
                }
                return;
            }
            QTimer::singleShot(0, this, [this] {
                if (!window_ || !automaticAction_)
                    return;
                const bool enabled = ConfirmationDialog::confirm(
                    window_, tr("Automatic update checks"),
                    tr("Check for stable ChoscorDB updates in the background? You can change this "
                       "in the Help menu."),
                    tr("Check automatically"), ConfirmationDialog::Consequence::Safe);
                if (automaticAction_->isChecked() != enabled)
                    automaticAction_->setChecked(enabled);
                else
                    persistConsent(enabled);
            });
        });
        watcher->setFuture(QtConcurrent::run(&consentPool_, [directory] {
#ifdef CHOSCORDB_TEST_UPDATER_MENU
            const auto legacyIni = qEnvironmentVariable("CHOSCORDB_TEST_UPDATE_LEGACY_INI");
#else
            const QString legacyIni;
#endif
            return loadUpdateConsent(directory, legacyIni);
        }));
    }

    void persistConsent(bool enabled) {
        const auto generation = consent_.begin();
        const auto directory = consentDirectory_;
        auto* watcher = new QFutureWatcher<QString>(this);
        connect(watcher, &QFutureWatcher<QString>::finished, this,
                [this, watcher, generation, enabled] {
                    const auto error = watcher->result();
                    watcher->deleteLater();
                    if (error.isEmpty()) {
                        consent_.saved(generation, enabled);
                        return;
                    }
                    const auto restored = consent_.failed(generation);
                    if (!restored || !automaticAction_)
                        return;
                    const QSignalBlocker blocker(automaticAction_);
                    automaticAction_->setChecked(*restored);
                    if (*restored)
                        timer_.start();
                    else
                        timer_.stop();
                    if (window_)
                        report(window_, tr("Automatic update checks"), error);
                });
        watcher->setFuture(QtConcurrent::run(
            &consentPool_, [directory, enabled] { return saveUpdateConsent(directory, enabled); }));
    }

    void promptToInstall() {
        if (!flow_.staged() || !window_)
            return;
        const auto message = tr("Install ChoscorDB %1 and restart now? Open work will be saved or "
                                "confirmed before installation.")
                                 .arg(flow_.offeredVersion());
        if (ConfirmationDialog::confirm(window_, tr("Install update"), message,
                                        tr("Install and restart"),
                                        ConfirmationDialog::Consequence::Safe))
            requestInstall();
    }

    void checkForUpdates(bool manual) {
        if (!step(UpdateFlow::Event::Check).allowed)
            return;
        manual_ = manual;
#ifdef CHOSCORDB_TEST_UPDATER_MENU
        const auto testUrl = qEnvironmentVariable("CHOSCORDB_TEST_UPDATE_FEED_URL");
        if (!testUrl.isEmpty())
            session_ = std::make_shared<UpdateSession>(testUrl);
#endif
        const auto session = session_;
        session->beginCheck();
        const auto baseline = flow_.baseline(QCoreApplication::applicationVersion());
        auto* watcher = new QFutureWatcher<UpdateCheck>(this);
        connect(watcher, &QFutureWatcher<UpdateCheck>::finished, this, [this, watcher] {
            const auto result = watcher->result();
            watcher->deleteLater();
            if (!result.error.isEmpty()) {
                step(UpdateFlow::Event::CheckFailed);
                presentFailure(result.error);
                return;
            }
            if (!result.record) {
                step(UpdateFlow::Event::NothingFound);
                if (manual_ && window_)
                    report(window_, tr("Updates"),
                           EngineAdapter::updaterPresentation(UpdaterState::UpToDate).message);
                return;
            }
            step(UpdateFlow::Event::Found);
            if (!window_)
                return;
            if (ConfirmationDialog::confirm(
                    window_, tr("ChoscorDB %1 is available").arg(result.record->version),
                    tr("Release notes:\n%1\n\nDownload this update?").arg(result.record->notes),
                    tr("Download update"), ConfirmationDialog::Consequence::Safe))
                download(*result.record);
            else
                step(UpdateFlow::Event::Declined);
        });
        watcher->setFuture(
            QtConcurrent::run([session, baseline] { return session->check(baseline); }));
    }

    void download(const UpdateRecord& record) {
        if (!window_ || !flow_.download(record.version).allowed)
            return;
        showFlow();
        showingVerification_ = false;
        auto* progress = new UpdateProgressDialog(window_);
        progress_ = progress;
        progress->open();
        connect(progress, &QDialog::rejected, this, [this, session = session_] {
            if (step(UpdateFlow::Event::Cancel).allowed)
                session->cancel();
        });
        progressTimer_.start();
        const auto session = session_;
        auto* watcher = new QFutureWatcher<UpdateDownload>(this);
        connect(watcher, &QFutureWatcher<UpdateDownload>::finished, this,
                [this, watcher, page = record.url] {
                    progressTimer_.stop();
                    const auto result = watcher->result();
                    watcher->deleteLater();
                    const auto end = flow_.downloaded(result.success, result.cancelled);
                    showFlow();
                    if (end == UpdateFlow::DownloadEnd::DiscardStaged) {
                        auto* cleanup = new QFutureWatcher<void>(this);
                        connect(cleanup, &QFutureWatcher<void>::finished, this, [this, cleanup] {
                            cleanup->deleteLater();
                            step(UpdateFlow::Event::Discarded);
                            closeProgress();
                        });
                        cleanup->setFuture(
                            QtConcurrent::run([session = session_] { session->discardStaged(); }));
                        return;
                    }
                    closeProgress();
                    if (end == UpdateFlow::DownloadEnd::Failed) {
                        if (!result.stagingUnavailable)
                            presentFailure(result.error);
                        else if (window_)
                            manualDownload(page);
                    } else if (end == UpdateFlow::DownloadEnd::Ready) {
                        promptToInstall();
                    }
                });
        watcher->setFuture(QtConcurrent::run([session = session_] { return session->download(); }));
    }

    void closeProgress() {
        if (!progress_)
            return;
        const QSignalBlocker blocker(progress_);
        progress_->close();
        progress_->deleteLater();
        progress_ = nullptr;
    }

    void manualDownload(const QUrl& page) {
        if (ConfirmationDialog::confirm(
                window_, tr("Manual update required"),
#ifdef Q_OS_LINUX
                tr("This AppImage cannot be safely replaced at its current path. Open the verified "
                   "release download page?"),
#else
                tr("This computer cannot safely stage the installer. Open the verified release "
                   "download page?"),
#endif
                tr("Open download page"), ConfirmationDialog::Consequence::Safe))
            QDesktopServices::openUrl(page);
    }

    void requestInstall() {
        if (!window_)
            return;
        if (const auto allowed = step(UpdateFlow::Event::AskToInstall); !allowed.allowed) {
            presentFailure(allowed.error);
            return;
        }
        QPointer<MainWindow> window = window_;
        window_->requestUpdateRestart([this, window] {
            if (!window)
                return;
            if (const auto next = step(UpdateFlow::Event::Install); !next.allowed) {
                window->setEnabled(true);
                presentFailure(next.error);
                return;
            }
            auto* watcher = new QFutureWatcher<UpdateInstall>(this);
            connect(watcher, &QFutureWatcher<UpdateInstall>::finished, this,
                    [this, watcher, window] {
                        const auto result = watcher->result();
                        watcher->deleteLater();
                        if (result.success) {
                            qApp->quit();
                            return;
                        }
                        step(result.invalidPackage ? UpdateFlow::Event::PackageRejected
                                                   : UpdateFlow::Event::InstallFailed);
                        if (!window)
                            return;
                        window->setEnabled(true);
                        presentFailure(result.error);
                    });
            watcher->setFuture(
                QtConcurrent::run([session = session_, pid = QCoreApplication::applicationPid()] {
                    return session->install(pid);
                }));
        });
    }

    QPointer<MainWindow> window_;
    QPointer<QAction> installAction_;
    QPointer<QAction> automaticAction_;
    QPointer<QAction> status_;
    QPointer<UpdateProgressDialog> progress_;
    std::shared_ptr<UpdateSession> session_;
    QThreadPool consentPool_;
    QString consentDirectory_;
    QTimer timer_;
    QTimer progressTimer_;
    bool manual_ = false;
    UpdateFlow flow_;
    UpdateConsentState consent_;
    bool showingVerification_ = false;
};
}

void installNativeUpdater(MainWindow& window, bool isolated) {
    if (!isolated && !QStandardPaths::isTestModeEnabled() &&
        qEnvironmentVariable("QT_QPA_PLATFORM") != QStringLiteral("offscreen"))
        new NativeUpdater(window);
}

#ifdef CHOSCORDB_TEST_UPDATER_MENU
void installNativeUpdaterForTest(MainWindow& window, bool downloadedReady) {
    auto* updater = new NativeUpdater(window);
    if (downloadedReady)
        updater->markDownloadedReadyForTest();
}
#endif

int runNativeUpdateHelper(const QStringList& arguments) {
#ifdef Q_OS_LINUX
    const auto result =
        runLinuxUpdateHelper(arguments, updatePublicKey(), QCoreApplication::applicationVersion(),
                             CHOSCORDB_UPDATE_REPOSITORY);
    if (result.success)
        return 0;
    if (!result.manualUrl.isEmpty())
        offerManualUpdate(result.manualUrl, result.error);
    else
        report(nullptr, QObject::tr("Update could not be installed"), result.error);
    return 1;
#else
    Q_UNUSED(arguments)
    return 2;
#endif
}
}
