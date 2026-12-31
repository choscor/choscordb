#include "bridge/navigator_rules.h"
#include "bridge/rust_text.h"

namespace choscordb {
using bridge_detail::fromRust;
using bridge_detail::toRust;
using bridge_detail::utf8View;

struct NavigatorSearch::Rust {
    rust::Box<RustNavigatorSearch> search;
};
NavigatorSearch::NavigatorSearch(std::unique_ptr<Rust> rust) : rust_(std::move(rust)) {}
NavigatorSearch::~NavigatorSearch() = default;
NavigatorSearch::NavigatorSearch(NavigatorSearch&&) noexcept = default;
NavigatorSearch& NavigatorSearch::operator=(NavigatorSearch&&) noexcept = default;
NavigatorSearch NavigatorSearch::objects(const QString& query) {
    return NavigatorSearch(
        std::make_unique<Rust>(Rust{navigator_object_search(utf8View(query.toUtf8()))}));
}
NavigatorSearch NavigatorSearch::filter(const QString& text) {
    return NavigatorSearch(
        std::make_unique<Rust>(Rust{navigator_filter_search(utf8View(text.toUtf8()))}));
}
QString NavigatorSearch::unavailableMessage() {
    return fromRust(navigator_search_unavailable());
}
void NavigatorSearch::startWalk() {
    navigator_search_start_walk(*rust_->search);
}
void NavigatorSearch::walkLater() {
    navigator_search_walk_later(*rust_->search);
}
NavigatorVisit NavigatorSearch::visit(const NavigatorSearchNode& node) {
    const auto visit = navigator_search_visit(
        *rust_->search, {toRust(node.kind), toRust(node.name), toRust(node.qualifiedName),
                         toRust(node.error), node.loading, node.hasMore, node.resumed});
    switch (visit.step) {
    case NavigatorStepDto::Skip:
        return {visit.matches, NavigatorSearchStep::Skip};
    case NavigatorStepDto::Children:
        return {visit.matches, NavigatorSearchStep::Children};
    case NavigatorStepDto::Load:
        return {visit.matches, NavigatorSearchStep::Load};
    case NavigatorStepDto::LimitReached:
        break;
    }
    return {visit.matches, NavigatorSearchStep::LimitReached};
}
bool NavigatorSearch::keepResult() {
    return navigator_search_keep_result(*rust_->search);
}
void NavigatorSearch::loadFailed(const QString& error) {
    navigator_search_load_failed(*rust_->search, utf8View(error.toUtf8()));
}
NavigatorSearchSummary NavigatorSearch::summary() const {
    const auto summary = navigator_search_summary(*rust_->search);
    return {fromRust(summary.message), summary.incomplete, summary.searching};
}

struct ObjectLookup::Rust {
    rust::Box<RustObjectLookup> lookup;
};
namespace {
ObjectIdentityDto identity(const ObjectIdentity& object) {
    return {toRust(object.id), toRust(object.kind), toRust(object.qualifiedName),
            toRust(object.relationSubtype)};
}
ObjectLookupStep::Kind stepKind(ObjectLookupStepKind kind) {
    using Kind = ObjectLookupStep::Kind;
    switch (kind) {
    case ObjectLookupStepKind::Descend:
        return Kind::Descend;
    case ObjectLookupStepKind::Refresh:
        return Kind::Refresh;
    case ObjectLookupStepKind::Fetch:
        return Kind::Fetch;
    case ObjectLookupStepKind::NextPage:
        return Kind::NextPage;
    case ObjectLookupStepKind::Wait:
        return Kind::Wait;
    case ObjectLookupStepKind::Found:
        return Kind::Found;
    case ObjectLookupStepKind::Unavailable:
        return Kind::Unavailable;
    case ObjectLookupStepKind::Retry:
        break;
    }
    return Kind::Retry;
}
}
ObjectLookup::ObjectLookup(const QStringList& route, const ObjectIdentity& target,
                           bool refreshLastParent)
    : rust_(std::make_unique<Rust>(Rust{object_lookup(bridge_detail::toRustStrings(route),
                                                      identity(target), refreshLastParent)})) {}
ObjectLookup::~ObjectLookup() = default;
ObjectLookup::ObjectLookup(ObjectLookup&&) noexcept = default;
ObjectLookup& ObjectLookup::operator=(ObjectLookup&&) noexcept = default;
QString ObjectLookup::expectedId() const {
    return fromRust(object_lookup_expected_id(*rust_->lookup));
}
ObjectLookupStep ObjectLookup::step(const ObjectLookupParent& parent,
                                    const std::optional<ObjectIdentity>& child) {
    rust::Vec<ObjectIdentityDto> found;
    if (child)
        found.push_back(identity(*child));
    const auto step = object_lookup_step(*rust_->lookup,
                                         {toRust(parent.id), toRust(parent.error), parent.visible,
                                          parent.notLoaded, parent.hasMore, parent.complete},
                                         std::move(found));
    return {stepKind(step.kind), fromRust(step.message)};
}

QString navigatorPageError(const NavigatorPage& page) {
    return fromRust(navigator_page_error(
        {page.offset, page.hasMore, page.nextOffset, page.objects, page.loaded}));
}
QString repeatedObjectError(const std::vector<RepeatedObject>& repeated) {
    std::vector<RepeatedObjectDto> objects;
    objects.reserve(repeated.size());
    for (const auto& object : repeated)
        objects.push_back(
            {toRust(object.kind), toRust(object.otherKind), object.sameParent, object.hasChildren});
    return fromRust(navigator_repeated_object_error(
        rust::Slice<const RepeatedObjectDto>(objects.data(), objects.size())));
}

const QString& relationSubtypeName() {
    static const auto name = fromRust(metadata_relation_subtype_name());
    return name;
}
const QString& definitionName() {
    static const auto name = fromRust(metadata_definition_name());
    return name;
}

struct CompletionBudget::Rust {
    rust::Box<RustCompletionBudget> budget;
};
CompletionBudget::CompletionBudget(quint64 entries, quint64 bytes, quint64 visits)
    : rust_(std::make_unique<Rust>(Rust{completion_budget(entries, bytes, visits)})) {}
CompletionBudget::~CompletionBudget() = default;
bool CompletionBudget::visit() {
    return completion_budget_visit(*rust_->budget);
}
bool CompletionBudget::keep(quint64 bytes) {
    return completion_budget_keep(*rust_->budget, bytes);
}

}
