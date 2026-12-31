#pragma once

#include <QString>
#include <QStringList>
#include <memory>
#include <optional>
#include <vector>

namespace choscordb {

struct NavigatorSearchNode {
    QString kind, name, qualifiedName, error;
    bool loading = false, hasMore = false, resumed = false;
};
enum class NavigatorSearchStep { LimitReached, Skip, Children, Load };
struct NavigatorVisit {
    bool matches = false;
    NavigatorSearchStep step = NavigatorSearchStep::LimitReached;
};
struct NavigatorSearchSummary {
    QString message;
    bool incomplete = false, searching = false;
};

class NavigatorSearch final {
  public:
    static NavigatorSearch objects(const QString& query);
    static NavigatorSearch filter(const QString& text);
    static QString unavailableMessage();
    ~NavigatorSearch();
    NavigatorSearch(NavigatorSearch&&) noexcept;
    NavigatorSearch& operator=(NavigatorSearch&&) noexcept;
    void startWalk();
    void walkLater();
    NavigatorVisit visit(const NavigatorSearchNode& node);
    [[nodiscard]] bool keepResult();
    void loadFailed(const QString& error);
    [[nodiscard]] NavigatorSearchSummary summary() const;

  private:
    struct Rust;
    explicit NavigatorSearch(std::unique_ptr<Rust> rust);
    std::unique_ptr<Rust> rust_;
};

struct ObjectIdentity {
    QString id, kind, qualifiedName, relationSubtype;
};
struct ObjectLookupParent {
    QString id, error;
    bool visible = false, notLoaded = false, hasMore = false, complete = false;
};
struct ObjectLookupStep {
    enum class Kind { Retry, Descend, Refresh, Fetch, NextPage, Wait, Found, Unavailable };
    Kind kind = Kind::Retry;
    QString message;
};

class ObjectLookup final {
  public:
    ObjectLookup(const QStringList& route, const ObjectIdentity& target, bool refreshLastParent);
    ~ObjectLookup();
    ObjectLookup(ObjectLookup&&) noexcept;
    ObjectLookup& operator=(ObjectLookup&&) noexcept;
    [[nodiscard]] QString expectedId() const;
    ObjectLookupStep step(const ObjectLookupParent& parent,
                          const std::optional<ObjectIdentity>& child);

  private:
    struct Rust;
    std::unique_ptr<Rust> rust_;
};

struct NavigatorPage {
    quint64 offset = 0;
    bool hasMore = false;
    quint64 nextOffset = 0, objects = 0, loaded = 0;
};
struct RepeatedObject {
    QString kind, otherKind;
    bool sameParent = false, hasChildren = false;
};
QString navigatorPageError(const NavigatorPage& page);
QString repeatedObjectError(const std::vector<RepeatedObject>& repeated);

const QString& relationSubtypeName();
const QString& definitionName();

class CompletionBudget final {
  public:
    CompletionBudget(quint64 entries, quint64 bytes, quint64 visits);
    ~CompletionBudget();
    [[nodiscard]] bool visit();
    [[nodiscard]] bool keep(quint64 bytes);

  private:
    struct Rust;
    std::unique_ptr<Rust> rust_;
};

}
