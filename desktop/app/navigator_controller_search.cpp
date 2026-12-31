#include "app/navigator_controller.h"
#include "bridge/engine_adapter.h"
#include "bridge/navigator_rules.h"
#include "models/navigator_model.h"
#include <QLineEdit>
#include <QSet>
#include <QSortFilterProxyModel>
#include <QTimer>
#include <QTreeView>

namespace choscordb {
void NavigatorController::startQuickObjectSearch(const QString& query,
                                                 std::optional<quint64> connection, int delayMs) {
    const auto text = query.trimmed();
    quickObjectResults_.clear();
    quickObjectAwaiting_ = false;
    const auto& visible = visibleConnections();
    const bool available = connection ? visible.contains(*connection) : !visible.isEmpty();
    quickObjectConnection_ = connection.value_or(visible.isEmpty() ? 0 : visible.first());
    quickObjectSearch_.reset();
    quickObjectSummary_ = {};
    if (!text.isEmpty() && available) {
        quickObjectSearch_ = NavigatorSearch::objects(text);
        quickObjectSummary_ = quickObjectSearch_->summary();
    } else if (!text.isEmpty())
        quickObjectSummary_ = {NavigatorSearch::unavailableMessage(), true, false};
    ++quickObjectGeneration_;
    emit quickObjectSearchChanged();
    if (quickObjectSearch_)
        advanceQuickObjectSearchLater(delayMs);
}
void NavigatorController::advanceQuickObjectSearchLater(int delayMs) {
    QTimer::singleShot(std::max(0, delayMs), this, [this, generation = quickObjectGeneration_] {
        advanceQuickObjectSearch(generation);
    });
}
void NavigatorController::rescanQuickObjects() {
    if (!quickObjectSearch_)
        return;
    quickObjectResults_.clear();
    quickObjectSearch_->walkLater();
    quickObjectSummary_ = quickObjectSearch_->summary();
    emit quickObjectSearchChanged();
    advanceQuickObjectSearchLater(0);
}
void NavigatorController::cancelQuickObjectSearch() {
    quickObjectAwaiting_ = false;
    quickObjectResults_.clear();
    quickObjectSearch_.reset();
    quickObjectSummary_ = {};
    ++quickObjectGeneration_;
    emit quickObjectSearchChanged();
}
namespace {
NavigatorSearchNode searchNode(const NavigatorModel& model, const QModelIndex& index) {
    return {index.data(NavigatorModel::KindRole).toString(),
            index.data(Qt::DisplayRole).toString(),
            index.data(NavigatorModel::QualifiedNameRole).toString(),
            index.data(NavigatorModel::ErrorRole).toString(),
            index.data(NavigatorModel::StatusRole).toInt() == int(RowStatusKind::Loading),
            model.canFetchMore(index) || index.data(NavigatorModel::HasMoreRole).toBool()};
}
void loadNext(NavigatorModel& model, const QModelIndex& index) {
    if (index.data(NavigatorModel::HasMoreRole).toBool())
        model.requestNextPage(index);
    else
        model.fetchMore(index);
}
std::optional<QuickObjectResult> quickObjectResult(const QModelIndex& current) {
    const auto kindOf = [](const QModelIndex& index) {
        return index.data(NavigatorModel::KindRole).toString();
    };
    auto target = current;
    while (target.isValid() && !EngineAdapter::objectKindTraits(kindOf(target)).opensObjectTab)
        target = target.parent();
    if (!target.isValid())
        return std::nullopt;
    QStringList ancestors;
    for (auto parent = current.parent(); parent.isValid(); parent = parent.parent())
        ancestors.prepend(parent.data(Qt::DisplayRole).toString());
    QuickObjectResult result;
    result.connection = current.data(NavigatorModel::ConnectionRole).toULongLong();
    result.objectId = current.data(NavigatorModel::ObjectIdRole).toString();
    result.name = current.data(Qt::DisplayRole).toString();
    result.qualifiedName = current.data(NavigatorModel::QualifiedNameRole).toString();
    result.kind = kindOf(current);
    result.parentObjectId = current.parent().data(NavigatorModel::ObjectIdRole).toString();
    result.context = ancestors.join(QStringLiteral(" / "));
    result.properties = current.data(NavigatorModel::PropertiesRole).toList();
    result.targetObjectId = target.data(NavigatorModel::ObjectIdRole).toString();
    result.targetQualifiedName = target.data(NavigatorModel::QualifiedNameRole).toString();
    result.targetKind = kindOf(target);
    result.targetParentObjectId = target.parent().data(NavigatorModel::ObjectIdRole).toString();
    result.targetProperties = target.data(NavigatorModel::PropertiesRole).toList();
    result.targetPane = EngineAdapter::objectKindTraits(result.kind).detailPane;
    return result;
}
}
void NavigatorController::advanceQuickObjectSearch(quint64 generation) {
    if (generation != quickObjectGeneration_ || !quickObjectSearch_ ||
        !visibleConnections().contains(quickObjectConnection_))
        return;
    std::vector<QModelIndex> stack;
    for (int row = model_->rowCount() - 1; row >= 0; --row) {
        const auto root = model_->index(row, 0);
        if (root.data(NavigatorModel::ConnectionRole).toULongLong() == quickObjectConnection_)
            stack.push_back(root);
    }
    QList<QuickObjectResult> results;
    const auto publish = [this, &results] {
        quickObjectResults_ = std::move(results);
        quickObjectSummary_ = quickObjectSearch_->summary();
        emit quickObjectSearchChanged();
    };
    quickObjectSearch_->startWalk();
    while (!stack.empty()) {
        const auto current = stack.back();
        stack.pop_back();
        if (!model_->isBrowsable(current))
            continue;
        const auto visit = quickObjectSearch_->visit(searchNode(*model_, current));
        if (visit.matches)
            if (auto result = quickObjectResult(current)) {
                if (!quickObjectSearch_->keepResult())
                    break;
                results.append(std::move(*result));
            }
        if (visit.step == NavigatorSearchStep::LimitReached)
            break;
        if (visit.step == NavigatorSearchStep::Load) {
            const QPersistentModelIndex requestIndex(current);
            quickObjectAwaiting_ = true;
            publish();
            if (generation == quickObjectGeneration_ && requestIndex.isValid())
                loadNext(*model_, requestIndex);
            return;
        }
        if (visit.step == NavigatorSearchStep::Children)
            for (int row = model_->rowCount(current) - 1; row >= 0; --row)
                stack.push_back(model_->index(row, 0, current));
    }
    publish();
}
void NavigatorController::restartSearch() {
    ++searchGeneration_;
    searchPending_ = false;
    search_.reset();
    resetSearch();
    if (filter_->text().trimmed().isEmpty()) {
        finishSearch({});
        return;
    }
    search_ = NavigatorSearch::filter(filter_->text());
    emit searchNoticeChanged({});
    emit searchBusyChanged(true);
    advanceSearch(searchGeneration_);
}
void NavigatorController::searchRequestFinished(bool accepted, bool failed, const QString& error) {
    if (!accepted)
        return;
    searchPending_ = false;
    if (failed && !search_)
        return;
    if (failed)
        search_->loadFailed(error);
    const auto generation = searchGeneration_;
    QTimer::singleShot(0, this, [this, generation] { advanceSearch(generation, true); });
}
void NavigatorController::advanceSearch(quint64 generation, bool resume) {
    if (generation != searchGeneration_ || searchPending_ || filter_->text().trimmed().isEmpty())
        return;
    auto& search = search_ ? *search_ : search_.emplace(NavigatorSearch::filter(filter_->text()));
    const auto& visible = visibleConnections();
    if (visible.isEmpty()) {
        finishSearch({});
        return;
    }
    if (resume && searchStateGeneration_ == generation) {
        if (searchFinished_)
            return;
    } else {
        resetSearch();
        search.startWalk();
        searchStateGeneration_ = generation;
        for (int row = 0; row < model_->rowCount(); ++row) {
            const auto root = model_->index(row, 0);
            if (visible.contains(root.data(NavigatorModel::ConnectionRole).toULongLong()))
                searchStack_.push_back({root});
        }
    }
    while (!searchStack_.empty()) {
        const auto entry = std::move(searchStack_.back());
        searchStack_.pop_back();
        const QModelIndex current = entry.index;
        if (!current.isValid() || !model_->isBrowsable(current) ||
            (!entry.resumed && !showsSidebarChild(current)))
            continue;
        auto node = searchNode(*model_, current);
        node.resumed = entry.resumed;
        const auto visit = search.visit(node);
        if (visit.matches)
            searchMatches_.emplace_back(current);
        if (visit.step == NavigatorSearchStep::LimitReached)
            break;
        if (visit.step == NavigatorSearchStep::Load) {
            searchPending_ = true;
            searchPendingConnection_ = current.data(NavigatorModel::ConnectionRole).toULongLong();
            searchPendingIndex_ = current;
            searchStack_.push_back({QPersistentModelIndex(current), true});
            loadNext(*model_, current);
            searchPendingToken_ = model_->pendingRequestToken(current);
            return;
        }
        if (visit.step == NavigatorSearchStep::Children)
            for (int row = model_->rowCount(current) - 1; row >= 0; --row)
                searchStack_.push_back({model_->index(row, 0, current)});
    }
    searchStack_.clear();
    searchFinished_ = true;
    revealSearchMatches();
    finishSearch(search.summary().message);
}
void NavigatorController::revealSearchMatches() {
    QSet<QModelIndex> ancestors;
    for (const auto& found : std::exchange(searchMatches_, {})) {
        for (auto ancestor = QModelIndex(found).parent(); ancestor.isValid();
             ancestor = ancestor.parent()) {
            if (ancestors.contains(ancestor))
                break;
            ancestors.insert(ancestor);
            const auto visibleAncestor = proxy_->mapFromSource(ancestor);
            if (visibleAncestor.isValid() && !tree_->isExpanded(visibleAncestor))
                tree_->expand(visibleAncestor);
        }
    }
}
void NavigatorController::finishSearch(const QString& notice) {
    emit searchBusyChanged(false);
    emit searchNoticeChanged(notice);
}
bool NavigatorController::matchesSearchRequest(quint64 connection, const QString& parent,
                                               quint64 token) const {
    return searchPending_ && connection == searchPendingConnection_ &&
           searchPendingIndex_.isValid() &&
           searchPendingIndex_.data(NavigatorModel::ObjectIdRole).toString() == parent &&
           searchPendingToken_ == token;
}
}
