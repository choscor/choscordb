#pragma once

#include <QList>
#include <QString>
#include <QStringList>
#include <optional>

namespace choscordb {

struct PinRecord {
    QString profileId{};
    QString profileName{};
    QString objectId{};
    QString name{};
    QString qualifiedName{};
    QString kind{};
    QString parentObjectId{};
    QString relationSubtype{};
    QStringList ancestryIds{};
    QStringList ancestryNames{};
    bool unavailable = false;
};

struct PinnedObjectChange {
    QString profileId, objectId, kind, qualifiedName;
    bool dropped = false;
    QString newObjectId, newQualifiedName, newName;
};

class PinStore {
  public:
    explicit PinStore(QString storagePath = {});
    QList<PinRecord> load(QString* error = nullptr) const;
    bool save(const QList<PinRecord>& pins, QString* error = nullptr) const;
    static bool valid(const PinRecord& pin);
    static QString identityKey(const PinRecord& pin);
    static std::optional<QList<PinRecord>> toggled(const QList<PinRecord>& pins,
                                                   const PinRecord& candidate, bool unpin);
    static std::optional<QList<PinRecord>> withoutPin(const QList<PinRecord>& pins,
                                                      const QString& key);
    static std::optional<QList<PinRecord>> withoutProfile(const QList<PinRecord>& pins,
                                                          const QString& profileId);

    static std::optional<QList<PinRecord>> withUnavailable(const QList<PinRecord>& pins,
                                                           const QString& key);
    static std::optional<QList<PinRecord>> followingObject(const QList<PinRecord>& pins,
                                                           const PinnedObjectChange& change);

  private:
    QString storageLocation_;
    bool profileStorage_ = false;
};

}
