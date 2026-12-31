#pragma once

#include <QByteArray>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <chrono>
#include <memory>
#include <optional>

namespace choscordb {
struct UpdateRecord {
    QString version;
    QUrl url;
    QString notes;
};
struct UpdateSource {
    QByteArray feedBase;
    QByteArray publicKey;
    QByteArray platform;
    QByteArray architecture;
    QByteArray repository;
};
struct UpdateCheck {
    std::optional<UpdateRecord> record;
    QString error;
};
struct UpdateDownload {
    bool success = false;
    bool cancelled = false;
    bool stagingUnavailable = false;
    QString error;
};
struct UpdateProgress {
    std::optional<int> permille;
    bool verifying = false;
};
struct UpdateInstall {
    bool success = false;
    bool invalidPackage = false;
    QString error;
};
struct UpdateHelperResult {
    bool success = false;
    QString error;
    QUrl manualUrl;
};
struct SavedUpdateConsent {
    std::optional<bool> value;
    QString error;
};

class UpdateSession final {
  public:
    explicit UpdateSession(const UpdateSource& source);
    explicit UpdateSession(const QString& failingFeedUrl);
    ~UpdateSession();
    UpdateSession(const UpdateSession&) = delete;
    UpdateSession& operator=(const UpdateSession&) = delete;

    void beginCheck() const;
    [[nodiscard]] UpdateCheck check(const QString& baseline) const;
    [[nodiscard]] UpdateDownload download() const;
    [[nodiscard]] UpdateProgress progress() const;
    [[nodiscard]] UpdateInstall install(qint64 parentPid) const;
    void cancel() const;
    void discardStaged() const;

  private:
    struct State;
    std::unique_ptr<State> state_;
};

std::chrono::seconds updateCheckInterval();
std::chrono::milliseconds updateProgressPollInterval();
std::chrono::milliseconds updateStartupCheckDelay();
bool takeWindowsUpdateFailure();
SavedUpdateConsent loadUpdateConsent(const QString& directory, const QString& legacyIni = {});
QString saveUpdateConsent(const QString& directory, bool enabled);
UpdateHelperResult runLinuxUpdateHelper(const QStringList& arguments, const QByteArray& publicKey,
                                        const QString& version, const QByteArray& repository);
}
