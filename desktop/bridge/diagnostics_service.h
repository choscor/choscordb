#pragma once

#include <QDateTime>
#include <QMap>
#include <QString>
#include <QStringList>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <memory>
class QObject;

namespace choscordb {
struct RustDiagnostics;

enum class DiagnosticEvent {
    Startup,
    Shutdown,
    ConnectionSucceeded,
    ConnectionFailed,
    QuerySucceeded,
    QueryFailed,
    ResultPage,
    ExportSucceeded,
    ExportFailed,
    Cancelled,
    UiHangStart,
    UiHangEnd,
    UncleanExit,
    Error,
    MemorySample
};
enum class DiagnosticDriver {
    Unknown,
    SQLite,
    PostgreSQL,
    MySQL,
    MariaDB,
    Oracle,
    SQLServer,
    DuckDB,
    ClickHouse
};
enum class DiagnosticErrorClass { Unknown, Connection, Authentication, Query, IO, Internal };
enum class DiagnosticDurationBucket { Unknown, Under100Ms, Under1s, Under10s, Over10s };

struct DiagnosticRecord {
    DiagnosticEvent event = DiagnosticEvent::Error;
    DiagnosticDriver driver = DiagnosticDriver::Unknown;
    DiagnosticErrorClass errorClass = DiagnosticErrorClass::Unknown;
    DiagnosticDurationBucket durationBucket = DiagnosticDurationBucket::Unknown;
    int openTabs = 0;
    int durationMs = 0;
    bool forceMemory = false;
};

struct DiagnosticSummary {
    qint64 estimatedBytes = 0;
    QMap<QString, int> categoryCounts;
    QMap<QString, int> durationBucketCounts;
    QDateTime fromUtc;
    QDateTime toUtc;
    QStringList unavailableCategories;
    quint64 droppedRecords = 0;
    bool hasHistory = false;
};

struct DiagnosticExportResult {
    bool success = false;
    bool cancelled = false;
    QString error;
};

class DiagnosticsService {
  public:
    DiagnosticsService(const QString& applicationDataDirectory, const QString& appVersion,
                       const QString& buildVersion = {});
    ~DiagnosticsService();
    DiagnosticsService(const DiagnosticsService&) = delete;
    DiagnosticsService& operator=(const DiagnosticsService&) = delete;

    bool start();
    void stop();
    void record(DiagnosticRecord record) noexcept;
    void sampleMemory(int openTabs = 0, bool force = false) noexcept;
    void setOpenTabs(int openTabs) noexcept;
    void flush();
    DiagnosticSummary preview();
    DiagnosticExportResult exportZip(const QString& destination,
                                     const std::atomic_bool* cancel = nullptr);
    bool clear(QString* error = nullptr);
    QString folderPath() const;
    QString warning() const;
    const RustDiagnostics& backend() const;
    void observeCommandFailure();

  private:
    struct State;
    std::unique_ptr<State> state_;
};

struct DiagnosticsClearResult {
    bool success = false;
    QString error;
    DiagnosticSummary summary;
};

class DiagnosticsExportCancellation final {
  public:
    DiagnosticsExportCancellation();
    ~DiagnosticsExportCancellation();
    DiagnosticsExportCancellation(const DiagnosticsExportCancellation&) = delete;
    DiagnosticsExportCancellation& operator=(const DiagnosticsExportCancellation&) = delete;
    void cancel();

  private:
    friend class DiagnosticsWorker;
    struct State;
    std::unique_ptr<State> state_;
};

class DiagnosticsWorker final {
  public:
    explicit DiagnosticsWorker(const DiagnosticsService& service);
    ~DiagnosticsWorker();
    DiagnosticsWorker(const DiagnosticsWorker&) = delete;
    DiagnosticsWorker& operator=(const DiagnosticsWorker&) = delete;
    DiagnosticSummary preview() const;
    DiagnosticsClearResult clearThenPreview() const;
    DiagnosticExportResult exportZip(const QString& destination,
                                     const DiagnosticsExportCancellation& cancellation) const;

  private:
    struct State;
    std::unique_ptr<State> state_;
};

QString diagnosticsExportDestination(const QString& chosen);
std::chrono::seconds diagnosticsMemorySampleInterval();

class DiagnosticsWatchdog {
  public:
    DiagnosticsWatchdog(QObject* mainContext, DiagnosticsService* service);
    ~DiagnosticsWatchdog();
    DiagnosticsWatchdog(const DiagnosticsWatchdog&) = delete;
    DiagnosticsWatchdog& operator=(const DiagnosticsWatchdog&) = delete;
    void start();
    void stop();

  private:
    struct State;
    std::shared_ptr<State> state_;
};

}
