#include "app/appearance_controller.h"
#include "app/main_window.h"
#include "app/updater.h"
#include "bridge/application_data.h"
#include "bridge/diagnostics_service.h"
#ifdef CHOSCORDB_CROSS_PLATFORM_UPDATER
#include "app/workspace_recovery.h"
#include "bridge/update_readiness.h"
#endif
#include "bridge/engine_adapter.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include <QApplication>
#include <QCommandLineParser>
#include <QDebug>
#include <QDir>
#include <QStandardPaths>
#include <QTimer>
#include <QtGlobal>
#ifdef CHOSCORDB_CROSS_PLATFORM_UPDATER
#include <QtConcurrentRun>
#endif
#include <chrono>
#include <future>
#include <system_error>
namespace {
std::future<bool> startDiagnostics(choscordb::DiagnosticsService& diagnostics) {
    try {
        return std::async(std::launch::async, [&diagnostics] { return diagnostics.start(); });
    } catch (const std::system_error&) {
        return {};
    }
}
int helperExitCode() {
    const auto askpass = choscordb::EngineAdapter::askpassExitCode();
    return askpass >= 0
               ? askpass
               : choscordb::EngineAdapter::assistantExitCode(choscordb::platformDataDirectory());
}
}

#ifdef CHOSCORDB_CROSS_PLATFORM_UPDATER
static void acknowledgeUpdate(choscordb::MainWindow& window, const QString& readyPath) {
    auto* recovery = window.findChild<choscordb::WorkspaceRecoveryController*>();
    auto* appearance = window.findChild<choscordb::AppearanceController*>();
    if (readyPath.isEmpty() || !recovery || !appearance)
        return;
    const auto acknowledge = [&window, recovery, readyPath] {
        if (window.isVisible() && recovery->isReady())
            (void)QtConcurrent::run(
                [readyPath] { (void)choscordb::writeUpdateReadinessFile(readyPath); });
    };
    const auto later = [&window, acknowledge] { QTimer::singleShot(0, &window, acknowledge); };
    QObject::connect(recovery, &choscordb::WorkspaceRecoveryController::restoreCompleted, &window,
                     later);
    QObject::connect(appearance, &choscordb::AppearanceController::readyChanged, &window, later);
    later();
}
#endif
int main(int argc, char** argv) {
    if (const auto code = helperExitCode(); code >= 0)
        return code;
    QApplication app(argc, argv);
    QApplication::setApplicationName("ChoscorDB");
    QApplication::setOrganizationName(CHOSCORDB_APP_ID);
    QApplication::setApplicationVersion(CHOSCORDB_VERSION);
#ifdef CHOSCORDB_CROSS_PLATFORM_UPDATER
    if (argc > 1 && QString::fromLocal8Bit(argv[1]) == QStringLiteral("--apply-update"))
        return choscordb::runNativeUpdateHelper(app.arguments());
#endif
    QCommandLineParser args;
    args.addHelpOption();
    args.addVersionOption();
    args.addOption({"smoke-test", "Launch and exit through the Qt event loop."});
    args.addOption({"screenshot", "Save a workspace screenshot then exit.", "path"});
    args.addOption({"screenshot-theme", "Theme for a screenshot (system, light, or dark).", "theme",
                    "system"});
    args.addOption({"screenshot-size", "Window size for a screenshot, for example 960x640.", "size",
                    "1280x900"});
    args.process(app);
    const bool unattended = args.isSet("smoke-test") || args.isSet("screenshot");
    const auto applicationData =
        choscordb::EngineAdapter::applicationDataDirectory(choscordb::platformDataDirectory());
    if (!applicationData.error.isEmpty()) {
        qCritical().noquote() << applicationData.error;
        if (!unattended) {
            choscordb::ConfirmationDialog dialog(QMessageBox::Critical,
                                                 QObject::tr("Could not start ChoscorDB"),
                                                 applicationData.error, QMessageBox::Close);
            dialog.setObjectName("dataDirectoryErrorDialog");
            dialog.exec();
        }
        return 2;
    }
    const auto& dataDirectory = applicationData.path;
    choscordb::DiagnosticsService diagnostics(dataDirectory, app.applicationVersion());
    auto diagnosticsStartup = startDiagnostics(diagnostics);
    choscordb::DiagnosticsWatchdog watchdog(&app, &diagnostics);
    const auto storagePath = QDir(dataDirectory).filePath("choscordb.sqlite");
    choscordb::MainWindow window(nullptr, storagePath, &diagnostics);
    const auto applyScreenshotOptions = [&] {
        const auto requestedTheme = args.value("screenshot-theme");
        if (auto* appearance = window.findChild<choscordb::AppearanceController*>())
            (void)appearance->preview(requestedTheme);
        const auto dimensions = args.value("screenshot-size").split('x');
        if (dimensions.size() == 2) {
            bool widthOk = false, heightOk = false;
            const int width = dimensions[0].toInt(&widthOk),
                      height = dimensions[1].toInt(&heightOk);
            if (widthOk && heightOk)
                window.resize(width, height);
        }
    };
    window.open();
    if (!diagnosticsStartup.valid()) {
        window.disableDiagnostics();
        window.reportNotice(QObject::tr("Local diagnostics could not be started."));
    }
    bool diagnosticsStarted = false;
    QTimer startupPoll;
    QObject::connect(&startupPoll, &QTimer::timeout, &window, [&] {
        if (!diagnosticsStartup.valid() ||
            diagnosticsStartup.wait_for(std::chrono::seconds(0)) != std::future_status::ready)
            return;
        try {
            diagnosticsStarted = diagnosticsStartup.get();
        } catch (...) {
            diagnosticsStarted = false;
        }
        startupPoll.stop();
        if (diagnosticsStarted) {
            watchdog.start();
        } else {
            window.disableDiagnostics();
            window.reportNotice(QObject::tr("Local diagnostics could not be started."));
        }
    });
    if (diagnosticsStartup.valid())
        startupPoll.start(choscordb::EngineAdapter::startupPollMs());
    choscordb::installNativeUpdater(window, unattended || applicationData.overridden);
#ifdef CHOSCORDB_CROSS_PLATFORM_UPDATER
    if (!args.isSet("smoke-test") && !args.isSet("screenshot"))
        acknowledgeUpdate(window, qEnvironmentVariable("CHOSCORDB_UPDATE_READY_FILE"));
#endif
    if (args.isSet("screenshot")) {
        // ui-ok: the screenshot option waits for the first layout and paint
        QTimer::singleShot(400, &window, applyScreenshotOptions);
        // ui-ok: the screenshot option grabs the window after the options apply
        QTimer::singleShot(700, &app,
                           [&] { app.exit(window.grab().save(args.value("screenshot")) ? 0 : 1); });
    } else if (args.isSet("smoke-test")) {
        bool validDelay = false;
        const int requestedDelay =
            qEnvironmentVariableIntValue("CHOSCORDB_TEST_SMOKE_DELAY_MS", &validDelay);
        // ui-budget: the packaged smoke test keeps the window open for at most ten seconds.
        QTimer::singleShot(validDelay ? qBound(100, requestedDelay, 10000) : 100, &app,
                           &QApplication::quit);
    }
    const int result = app.exec();
    startupPoll.stop();
    if (diagnosticsStartup.valid()) {
        try {
            diagnosticsStarted = diagnosticsStartup.get();
        } catch (...) {
            diagnosticsStarted = false;
        }
    }
    watchdog.stop();
    diagnostics.stop();
    if (args.isSet("smoke-test")) {
        const auto exportPath = qEnvironmentVariable("CHOSCORDB_TEST_EXPORT_PATH");
        if (!exportPath.isEmpty() &&
            (!diagnosticsStarted || !diagnostics.exportZip(exportPath).success))
            return result == 0 ? 2 : result;
    }
    return result;
}
