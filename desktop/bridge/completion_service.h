#pragma once
#include <QList>
#include <QString>
#include <QStringList>
#include <memory>
namespace choscordb {
struct CompletionCandidate {
    QString label, insertText, kind;
};
struct CompletionRelation {
    quint64 item = 0;
    QString id;
    bool loaded = false;
    QStringList keys;
};
struct CompletionContainer {
    QString id, name, group;
    bool loaded = false;
};
struct CompletionStructure {
    QList<CompletionRelation> relations;
    QList<CompletionContainer> containers;
    QString driver, sqlMode;
};
struct CompletionPage {
    bool valid = false, partial = false;
    quint64 start = 0, end = 0;
    QList<CompletionCandidate> items;
    QStringList loads;
};
struct CompletionLimits {
    quint64 maxMetadataEntries = 0, maxMetadataBytes = 0, maxMetadataVisits = 0;
};
class CompletionService final {
  public:
    explicit CompletionService(const QList<CompletionCandidate>& items = {}, bool partial = false,
                               const CompletionStructure& structure = {});
    static CompletionLimits limits();
    static bool sourceSupported(quint64 bytes);
    CompletionPage complete(const QString& source, quint64 cursor, bool requested) const;

  private:
    struct Private;
    std::shared_ptr<const Private> d_;
};
}
