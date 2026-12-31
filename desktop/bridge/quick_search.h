#pragma once

#include <QList>
#include <QString>
#include <memory>
#include <optional>

namespace choscordb {

struct QuickSearchDestination {
    enum class Kind : quint8 { OpenTab, Command, Object };
    Kind kind = Kind::Command;
    QString group, title, context, id;
};
struct QuickSearchPlan {
    QList<qsizetype> destinations;
    qsizetype editorRows = 0, historyRows = 0;
    bool more = false;
};
struct QuickSearchLimits {
    qsizetype editorRows = 0, recentObjects = 0, historyRows = 0;
};
int maxQuickSearchCharacters();
struct QuickSearchStatus {
    bool editorIncomplete = false, historyIncomplete = false, historyClearing = false;
    bool historyEmpty = false, noResults = false, filtered = false, recordingOff = false;
    QString policyError, objectStatus, recentStatus;
    bool more = false;
};
QString quickSearchStatus(const QuickSearchStatus& facts);

struct QuickHistoryStep {
    enum class Kind { Stopped, Continue, Finished };
    Kind kind = Kind::Stopped;
    quint32 rows = 0;
    bool incomplete = false;
    QString message;
};
QuickHistoryStep quickHistoryStep(qsizetype rowsFound, bool pageIncomplete, quint64 cursor,
                                  quint64 nextCursor);

class EditorScan final {
  public:
    enum class Line { Stop, Skip, Read };
    EditorScan();
    ~EditorScan();
    void beginPass();
    [[nodiscard]] bool passHasRoom() const;
    [[nodiscard]] bool canRead() const;
    [[nodiscard]] int rowRoom() const;
    Line offerLine(quint64 chars);
    void keepRows(qsizetype found);
    void finish(bool textLeft);
    [[nodiscard]] bool incomplete() const;

  private:
    struct Rust;
    std::unique_ptr<Rust> rust_;
};

class QuickSearchNeedle final {
  public:
    explicit QuickSearchNeedle(const QString& query);
    ~QuickSearchNeedle();
    QuickSearchNeedle(const QuickSearchNeedle&) = delete;
    QuickSearchNeedle& operator=(const QuickSearchNeedle&) = delete;
    [[nodiscard]] std::optional<int> score(const QString& name) const;
    [[nodiscard]] QuickSearchPlan plan(const QList<QuickSearchDestination>& destinations,
                                       qsizetype editorRows, qsizetype historyRows) const;
    static const QuickSearchLimits& limits();

  private:
    struct Rust;
    std::unique_ptr<Rust> rust_;
};

}
