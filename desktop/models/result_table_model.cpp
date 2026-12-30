#include "models/result_table_model.h"
#include "bridge/engine_adapter.h"
#include "bridge/grid_edit_history.h"
#include "design_system/fonts/fonts.h"
#include "design_system/table/table_style.h"
#include "models/result_table_model_p.h"
#include <QArrayData>
#include <QFont>
#include <QLocale>
#include <QRect>
#include <algorithm>
#include <cstddef>
#include <functional>
#include <limits>
#include <new>
#include <numeric>
#include <unordered_set>
namespace choscordb {
namespace {
using result_model_detail::AllocationCounter;
using result_model_detail::insertedRowBytes;
using result_model_detail::QtHeaderBytes;
GridCell gridCellKind(const Cell& cell) {
    if (std::holds_alternative<QByteArray>(cell))
        return GridCell::Binary;
    if (std::holds_alternative<DeferredValue>(cell))
        return GridCell::Deferred;
    if (std::holds_alternative<FallbackText>(cell))
        return GridCell::FallbackText;
    if (std::holds_alternative<UnavailableValue>(cell))
        return GridCell::Unavailable;
    return GridCell::Value;
}
QString valueText(const Cell& cell) {
    return std::visit(
        [](const auto& value) -> QString {
            using T = std::decay_t<decltype(value)>;
            if constexpr (std::is_same_v<T, std::monostate>)
                return QString("NULL");
            else if constexpr (std::is_same_v<T, bool>)
                return value ? QString("true") : QString("false");
            else if constexpr (std::is_same_v<T, qint64>)
                return QString::number(value);
            else if constexpr (std::is_same_v<T, double>)
                return EngineAdapter::realText(value);
            else if constexpr (std::is_same_v<T, DecimalValue> || std::is_same_v<T, FallbackText>)
                return value.text;
            else if constexpr (std::is_same_v<T, QString>)
                return value;
            else if constexpr (std::is_same_v<T, QByteArray>)
                return QString("0x") + QString::fromLatin1(value.left(64).toHex()) +
                       (value.size() > 64
                            ? QString("… (%1)").arg(QLocale().formattedDataSize(value.size()))
                            : QString());
            else if constexpr (std::is_same_v<T, DeferredValue>)
                return QString("[%1 · %2 · open to load]")
                    .arg(value.type, QLocale().formattedDataSize(qint64(value.bytes)));
            else if constexpr (std::is_same_v<T, UnavailableValue>)
                return ResultTableModel::tr("[unavailable · %1]").arg(value.databaseType);
            else
                return QString{};
        },
        cell);
}
QString editBudgetError() {
    return ResultTableModel::tr("This value exceeds the remaining edit memory budget. Shorten the "
                                "value or discard other staged edits.");
}
QString displayText(const Cell& cell) {
    const auto* fallback = std::get_if<FallbackText>(&cell);
    const auto* value = fallback ? &fallback->text : std::get_if<QString>(&cell);
    if (!value)
        return valueText(cell);
    const auto isBreak = [](QChar character) {
        return character == QLatin1Char('\n') || character == QLatin1Char('\r') ||
               character == QChar::LineSeparator || character == QChar::ParagraphSeparator;
    };
    const auto limit = std::min(value->size(), ResultTableModel::DisplayPreviewChars);
    const auto begin = value->cbegin();
    if (value->size() <= ResultTableModel::DisplayPreviewChars &&
        std::none_of(begin, begin + limit, isBreak))
        return *value;
    QString preview = value->left(limit);
    for (auto& character : preview)
        if (isBreak(character))
            character = QLatin1Char(' ');
    if (value->size() > ResultTableModel::DisplayPreviewChars)
        preview += QChar(0x2026);
    return preview;
}
bool sharesText(const QString& display, const Cell& cell) {
    if (const auto* text = std::get_if<QString>(&cell))
        return display.isSharedWith(*text);
    if (const auto* fallback = std::get_if<FallbackText>(&cell))
        return display.isSharedWith(fallback->text);
    if (const auto* decimal = std::get_if<DecimalValue>(&cell))
        return display.isSharedWith(decimal->text);
    return false;
}
QString headerType(const ResultColumn& column) {
    QString type = column.databaseType;
    if (column.precision && !type.contains('(')) {
        type += '(' + QString::number(*column.precision);
        if (column.scale)
            type += ',' + QString::number(*column.scale);
        type += ')';
    }
    return type;
}
}
ResultTableModel::ResultTableModel(QObject* parent, std::size_t byteBudget)
    : QAbstractTableModel(parent), history_(std::make_unique<GridEditHistory>()),
      byteBudget_(byteBudget) {
    for (std::size_t kind = 0; kind < GridCellKinds; ++kind)
        cellPolicies_[kind] = EngineAdapter::gridCellPolicy(GridCell(kind));
}
ResultTableModel::~ResultTableModel() = default;
bool ResultTableModel::setByteBudget(std::size_t bytes) {
    if (bytes < residentBytes_ + stagedBytes_)
        return false;
    if (bytes < byteBudget_)
        clearHistory();
    byteBudget_ = bytes;
    return true;
}
const GridCellPolicy& ResultTableModel::cellPolicy(const Cell& cell) const {
    return cellPolicies_[std::size_t(gridCellKind(cell))];
}
std::optional<DeferredValue> ResultTableModel::deferredValue(const QModelIndex& index) const {
    if (!index.isValid() || index.model() != this || index.row() < 0 || index.column() < 0 ||
        static_cast<size_t>(index.row()) >= rows_.size() ||
        static_cast<size_t>(index.column()) >= rows_[index.row()].size())
        return std::nullopt;
    if (const auto* value = std::get_if<DeferredValue>(&rows_[index.row()][index.column()]))
        return *value;
    return std::nullopt;
}
std::optional<Cell> ResultTableModel::cellValue(const QModelIndex& index) const {
    if (!index.isValid() || index.model() != this || index.row() < 0 || index.column() < 0 ||
        index.row() >= rowCount() || index.column() >= columnCount())
        return std::nullopt;
    return rows_[index.row()][index.column()];
}

const ResultTableModel::Row& ResultTableModel::originalRow(std::size_t row) const {
    if (const auto found = editedOriginals_.find(row); found != editedOriginals_.end())
        return found->second;
    return rows_[row];
}

const ResultTableModel::CellEdit* ResultTableModel::edit(std::size_t row,
                                                         std::size_t column) const {
    if (edits_.empty())
        return nullptr;
    const auto found = edits_.find(cellKey(row, column));
    return found == edits_.end() ? nullptr : &found->second;
}
bool ResultTableModel::touched(std::size_t row, std::size_t column) const {
    return edit(row, column) != nullptr;
}
std::vector<bool> ResultTableModel::touchedRow(std::size_t row) const {
    std::vector<bool> result(columns_.size(), false);
    if (!edits_.empty())
        for (std::size_t column = 0; column < result.size(); ++column)
            result[column] = touched(row, column);
    return result;
}
std::size_t ResultTableModel::editBytes(int row, int column) const {
    const auto* value = edit(row, column);
    return value ? value->bytes : 0;
}
bool ResultTableModel::cellFilterable(int row, int column) const {
    if (const auto* value = edit(row, column))
        return value->filterable;
    return static_cast<std::size_t>(row) < originalRowCount_ &&
           filterable_[static_cast<std::size_t>(row) * columns_.size() +
                       static_cast<std::size_t>(column)];
}
bool ResultTableModel::linkable(int row, int column) const {
    return row >= 0 && column >= 0 && row < rowCount() && column < columnCount() &&
           linkColumns_[column] && cellFilterable(row, column);
}

void ResultTableModel::resetPendingCounts() {
    editedOriginals_.clear();
    edits_.clear();
    originalRowCount_ = rows_.size();
    insertedCount_ = deletedCount_ = 0;
}

std::optional<ResultCellMetadata> ResultTableModel::linkedColumn(const QModelIndex& index) const {
    if (!index.isValid() || index.model() != this || !linkable(index.row(), index.column()))
        return std::nullopt;
    return cellMetadata_[index.column()];
}

std::optional<QString> ResultTableModel::identityValue(int row, int column) const {
    const auto& cell = rows_[std::size_t(row)][std::size_t(column)];
    if (std::holds_alternative<std::monostate>(cell))
        return std::nullopt;
    return valueText(cell);
}
ResultTableModel::RowIdentity ResultTableModel::rowIdentity(int row, int current) const {
    RowIdentity identity;
    identity.row = row;
    identity.column = current;
    for (const auto& column : columns_)
        identity.columns.append(column.name);
    const bool keyed = std::ranges::contains(keyColumns_, true);
    for (int column = 0; column < columnCount(); ++column)
        if (!keyed || keyColumns_[std::size_t(column)]) {
            identity.fields.push_back(column);
            identity.values.push_back(identityValue(row, column));
        }
    return identity;
}
std::optional<int> ResultTableModel::findRow(const RowIdentity& identity) const {
    if (!std::ranges::equal(identity.columns, columns_, {}, {}, &ResultColumn::name))
        return std::nullopt;
    const auto matches = [&](int row) {
        for (std::size_t field = 0; field < identity.fields.size(); ++field)
            if (identityValue(row, identity.fields[field]) != identity.values[field])
                return false;
        return true;
    };
    if (identity.row < rowCount() && matches(identity.row))
        return identity.row;
    for (int row = 0; row < rowCount(); ++row)
        if (matches(row))
            return row;
    return std::nullopt;
}

int ResultTableModel::rowCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : static_cast<int>(rows_.size());
}
int ResultTableModel::columnCount(const QModelIndex& parent) const {
    return parent.isValid() ? 0 : static_cast<int>(columns_.size());
}
bool ResultTableModel::validIndex(const QModelIndex& index) const {
    return index.isValid() && index.model() == this && index.row() >= 0 && index.column() >= 0 &&
           index.row() < rowCount() && index.column() < columnCount();
}
QVariant ResultTableModel::data(const QModelIndex& index, int role) const {
    // perf-ok: Rust formats one visible number, which has a fixed size.
    return validIndex(index) ? cellData(index.row(), index.column(), role) : QVariant();
}
void ResultTableModel::multiData(const QModelIndex& index, QModelRoleDataSpan roleDataSpan) const {
    const bool valid = validIndex(index);
    for (auto& roleData : roleDataSpan)
        roleData.setData(valid ? cellData(index.row(), index.column(), roleData.role())
                               : QVariant());
}
QVariant ResultTableModel::cellData(int row, int column, int role) const {
    const auto& cell = rows_[row][column];
    const bool staged = touched(row, column);
    if (role == design::CellChangeRole)
        return deleted_[row]    ? int(design::CellChange::Deleted)
               : inserted_[row] ? int(design::CellChange::Inserted)
               : staged         ? int(design::CellChange::Changed)
                                : int(design::CellChange::None);
    if (role == design::ForeignKeyLinkRole)
        return linkable(row, column);
    if (role == Qt::ToolTipRole && deleted_[row])
        return tr("Pending deletion");
    if (role == Qt::ToolTipRole && inserted_[row])
        return staged ? tr("Pending insert value") : tr("Omitted; database default applies");
    if (role == ResultValueKindRole) {
        if (std::holds_alternative<FallbackText>(cell))
            return QStringLiteral("fallback_text");
        if (std::holds_alternative<UnavailableValue>(cell))
            return QStringLiteral("unavailable");
        if (const auto* deferred = std::get_if<DeferredValue>(&cell);
            deferred && deferred->fallback)
            return QStringLiteral("deferred_fallback");
    }
    if (role == Qt::ToolTipRole) {
        if (const auto* fallback = std::get_if<FallbackText>(&cell))
            return tr("Read-only text · %1").arg(fallback->databaseType);
        if (const auto* unavailable = std::get_if<UnavailableValue>(&cell))
            return tr("Unavailable · %1: %2").arg(unavailable->databaseType, unavailable->reason);
        if (const auto* deferred = std::get_if<DeferredValue>(&cell);
            deferred && deferred->fallback)
            return tr("Read-only text · %1 · open to load").arg(deferred->type);
    }
    if (role == Qt::FontRole) {
        if (!std::holds_alternative<std::monostate>(cell))
            return {};
        static const auto nullFont = [] {
            auto font = design::resolveTypography(design::TextStyle::Callout);
            font.setItalic(true);
            return font;
        }();
        return nullFont;
    }
    if (role == Qt::TextAlignmentRole &&
        (std::holds_alternative<qint64>(cell) || std::holds_alternative<double>(cell) ||
         std::holds_alternative<DecimalValue>(cell)))
        return int(Qt::AlignRight | Qt::AlignVCenter);
    if (role == Qt::UserRole)
        return staged && std::holds_alternative<std::monostate>(cell);
    if (role == design::CellNullRole)
        return std::holds_alternative<std::monostate>(cell);
    if (role == design::ChoiceLabelsRole && cellEditable(row, column) &&
        column < static_cast<int>(cellMetadata_.size())) {
        const auto& metadata = cellMetadata_[column];
        if (metadata.boolean)
            return QStringList{QStringLiteral("true"), QStringLiteral("false")};
        return metadata.enumChoices;
    }
    if (role == design::ChoiceNullableRole && column < static_cast<int>(cellMetadata_.size()))
        return cellMetadata_[column].nullable == true;
    if (role == design::ForeignKeyLinkLabelRole) {
        if (!linkable(row, column))
            return {};
        const auto& linked = cellMetadata_[column];
        return tr("Open referenced row in %1 (%2)")
            .arg(linked.targetQualifiedName, linked.targetColumn);
    }
    if (role != Qt::DisplayRole && role != Qt::EditRole)
        return {};
    if (inserted_[row] && !staged)
        return QString{};
    if (role == Qt::EditRole)
        return valueText(cell);
    if (const auto* value = edit(row, column))
        return value->display;
    return display_[static_cast<std::size_t>(row) * columns_.size() +
                    static_cast<std::size_t>(column)];
}
void ResultTableModel::setSortRanks(const QHash<int, int>& ranks) {
    if (ranks == sortRanks_)
        return;
    sortRanks_ = ranks;
    if (columnCount() > 0)
        emit headerDataChanged(Qt::Horizontal, 0, columnCount() - 1);
}
QVariant ResultTableModel::headerData(int section, Qt::Orientation orientation, int role) const {
    if (section < 0)
        return {};
    if (orientation == Qt::Vertical) {
        if (role != Qt::DisplayRole)
            return {};
        return section < rowCount()
                   ? QVariant::fromValue(firstRow_ + static_cast<quint64>(section) + 1)
                   : QVariant();
    }
    if (section >= columnCount())
        return {};
    const auto& column = columns_[section];
    if (role == HeaderNameRole)
        return column.name;
    if (role == HeaderKeyRole)
        return section < static_cast<int>(keyColumns_.size()) && keyColumns_[section];
    if (role == HeaderTypeRole)
        return headerTypes_[section];
    if (role == HeaderSortRole)
        return sortRanks_.value(section);
    if (role == Qt::DisplayRole) {
        const auto& type = headerTypes_[section];
        return type.isEmpty() ? column.name : column.name + " · " + type;
    }
    if (role != Qt::ToolTipRole && role != Qt::AccessibleDescriptionRole)
        return {};
    const auto known = [](const auto& value) {
        return value ? QString::number(*value) : QStringLiteral("Unknown");
    };
    const auto nullable = !column.nullable   ? tr("Unknown")
                          : *column.nullable ? tr("Nullable")
                                             : tr("Not nullable");
    return tr("Name: %1\nDatabase type: %2\nPrecision: %3\nScale: %4\nTimezone: "
              "%5\nNullability: %6")
        .arg(column.name, column.databaseType.isEmpty() ? tr("Unknown") : column.databaseType,
             known(column.precision), known(column.scale),
             column.timezone.isEmpty() ? tr("Unknown") : column.timezone, nullable);
}
ResultTableModel::PreparedPage ResultTableModel::preparePage(std::vector<ResultColumn> columns,
                                                             std::vector<Row> rows,
                                                             std::vector<bool> filterable,
                                                             quint64 firstRow) {
    PreparedPage page{std::move(columns), std::move(rows), {}, std::move(filterable), {},
                      firstRow,           std::nullopt};
    const auto cells = page.rows.size() * page.columns.size();
    if (page.columns.size() > std::numeric_limits<int>::max() ||
        firstRow > std::numeric_limits<quint64>::max() - page.rows.size() ||
        std::any_of(page.rows.begin(), page.rows.end(),
                    [&](const auto& row) { return row.size() != page.columns.size(); }) ||
        (!page.filterable.empty() && page.filterable.size() != cells))
        return page;
    page.filterable.resize(cells, false);
    page.display.reserve(cells);
    for (const auto& row : page.rows)
        for (const auto& cell : row)
            page.display.push_back(displayText(cell));
    page.headerTypes.reserve(page.columns.size());
    for (const auto& column : page.columns)
        page.headerTypes.push_back(headerType(column));

    AllocationCounter count{std::numeric_limits<std::size_t>::max()};
    count.add(page.columns.capacity(), sizeof(ResultColumn));
    count.add(page.rows.capacity(), sizeof(Row));
    for (const auto& column : page.columns) {
        count.string(column.name);
        count.string(column.databaseType);
        count.string(column.timezone);
    }
    for (const auto& row : page.rows) {
        count.add(row.capacity(), sizeof(Cell));
        for (const auto& cell : row)
            result_model_detail::countCell(count, cell);
    }
    count.add(page.display.capacity(), sizeof(QString));
    for (std::size_t cell = 0; cell < cells; ++cell)
        if (!sharesText(page.display[cell],
                        page.rows[cell / page.columns.size()][cell % page.columns.size()]))
            count.string(page.display[cell]);
    count.add(page.headerTypes.capacity(), sizeof(QString));
    for (const auto& type : page.headerTypes)
        count.string(type);
    count.add((cells + 7) / 8);
    count.add(page.rows.size() * 2 + page.columns.size() * 5);
    count.add(page.rows.size(), sizeof(Row));
    for (const auto& row : page.rows)
        count.add(row.size(), sizeof(Cell));
    page.bytes = count.bytes;
    return page;
}
bool ResultTableModel::setPage(PreparedPage page, std::vector<ResultCellMetadata> metadata) {
    if (!page.bytes || *page.bytes > byteBudget_ ||
        (!metadata.empty() && metadata.size() != page.columns.size()))
        return false;
    beginResetModel();
    std::vector<ResultColumn>().swap(columns_);
    std::vector<ResultCellMetadata>().swap(cellMetadata_);
    std::vector<Row>().swap(rows_);
    std::vector<QString>().swap(display_);
    columns_ = std::move(page.columns);
    rows_ = std::move(page.rows);
    display_ = std::move(page.display);
    filterable_ = std::move(page.filterable);
    headerTypes_ = std::move(page.headerTypes);
    resetPendingCounts();
    clearHistory();
    linkColumns_.assign(columns_.size(), false);
    inserted_.assign(rows_.size(), false);
    deleted_.assign(rows_.size(), false);
    editable_.assign(columns_.size(), false);
    insertEditable_.assign(columns_.size(), false);
    keyColumns_.assign(columns_.size(), false);
    canInsert_ = canDelete_ = false;
    firstRow_ = page.firstRow;
    residentBytes_ = *page.bytes;
    stagedBytes_ = 0;
    if (!metadata.empty())
        applyCellMetadata(std::move(metadata));
    endResetModel();
    emit pendingEditsChanged(false);
    return true;
}
bool ResultTableModel::setPage(std::vector<ResultColumn> columns, std::vector<Row> rows,
                               quint64 firstRow, std::vector<ResultCellMetadata> metadata) {
    return setPage(preparePage(std::move(columns), std::move(rows), {}, firstRow),
                   std::move(metadata));
}
bool ResultTableModel::setCellMetadata(std::vector<ResultCellMetadata> metadata) {
    if (metadata.size() != columns_.size())
        return false;
    if (metadata == cellMetadata_)
        return true;
    applyCellMetadata(std::move(metadata));
    if (rowCount() && columnCount())
        emit dataChanged(index(0, 0), index(rowCount() - 1, columnCount() - 1),
                         {design::ChoiceLabelsRole, design::ChoiceNullableRole,
                          design::ForeignKeyLinkLabelRole, design::ForeignKeyLinkRole});
    return true;
}
void ResultTableModel::applyCellMetadata(std::vector<ResultCellMetadata> metadata) {
    cellMetadata_ = std::move(metadata);
    linkColumns_.assign(columns_.size(), false);
    for (std::size_t column = 0; column < cellMetadata_.size(); ++column) {
        const auto& item = cellMetadata_[column];
        linkColumns_[column] = !item.sourceColumn.isEmpty() && !item.sourceObject.isEmpty() &&
                               !item.targetObject.isEmpty() &&
                               !item.targetQualifiedName.isEmpty() && !item.targetColumn.isEmpty();
    }
}
void ResultTableModel::setKeyColumns(std::vector<bool> keys) {
    if (keys.size() != columns_.size())
        return;
    keyColumns_ = std::move(keys);
    if (!keyColumns_.empty())
        emit headerDataChanged(Qt::Horizontal, 0, static_cast<int>(keyColumns_.size()) - 1);
}
void ResultTableModel::setEditableColumns(std::vector<bool> editable, bool canInsert,
                                          bool canDelete, std::vector<bool> insertEditable) {
    if (editable.size() != columns_.size())
        return;
    if (insertEditable.size() != columns_.size())
        insertEditable.assign(columns_.size(), canInsert);
    if (editable == editable_ && insertEditable == insertEditable_ && canInsert == canInsert_ &&
        canDelete == canDelete_)
        return;
    editable_ = std::move(editable);
    insertEditable_ = std::move(insertEditable);
    canInsert_ = canInsert;
    canDelete_ = canDelete;
    if (!rows_.empty() && !columns_.empty())
        emit dataChanged(index(0, 0), index(rowCount() - 1, columnCount() - 1));
}
bool ResultTableModel::hasEditableColumn() const {
    return std::ranges::any_of(editable_, std::identity{});
}
bool ResultTableModel::cellEditable(int row, int column) const {
    if (row < 0 || column < 0 || row >= rowCount() || column >= columnCount() || deleted_[row] ||
        !(inserted_[row] ? insertEditable_[column] : editable_[column]))
        return false;
    return cellPolicy(rows_[row][column]).inlineEditable;
}
Qt::ItemFlags ResultTableModel::flags(const QModelIndex& index) const {
    auto result = QAbstractTableModel::flags(index);
    if (index.isValid() && index.model() == this && cellEditable(index.row(), index.column()))
        result |= Qt::ItemIsEditable;
    return result;
}
void ResultTableModel::preserveOriginal(int row) {
    if (static_cast<std::size_t>(row) < originalRowCount_ && !inserted_[row])
        editedOriginals_.try_emplace(static_cast<std::size_t>(row), rows_[row]);
}
QString ResultTableModel::cellDisplay(const Cell& value) {
    return displayText(value);
}
std::size_t ResultTableModel::editCharge(const Cell& value, const QString& display) {
    AllocationCounter charge{std::numeric_limits<std::size_t>::max()};
    charge.add(sizeof(std::pair<const quint64, CellEdit>) + 2 * sizeof(void*));
    if (!sharesText(display, value))
        charge.string(display);
    return charge.bytes;
}
void ResultTableModel::stageValue(int row, int column, Cell value, QString display,
                                  std::size_t bytes) {
    preserveOriginal(row);
    recordCell(row, column, value);
    const bool filterable = EngineAdapter::foreignKeyValueFilterable(value);
    rows_[row][column] = std::move(value);
    auto& entry = edits_[cellKey(row, column)];
    stagedBytes_ = stagedBytes_ - entry.bytes + bytes;
    entry = {bytes, std::move(display), filterable, {}};
}
bool ResultTableModel::setData(const QModelIndex& index, const QVariant& value, int role) {
    if (role == design::TypedNullEditRole) {
        if (index.isValid() && index.column() < static_cast<int>(cellMetadata_.size()) &&
            cellMetadata_[index.column()].nullable == true) {
            if (setNull(index))
                return true;
            emit cellEditRejected(editBudgetError());
        }
        return false;
    }
    if (role != Qt::EditRole || !(flags(index) & Qt::ItemIsEditable))
        return false;
    const QString text = value.toString();
    if (text == data(index, Qt::EditRole).toString())
        return true;
    const auto result = stageCellEdit(index, evaluateCellEdit(cellEditSnapshot(index, text)));
    if (result.state == CellEditState::Ready)
        return true;
    emit cellEditRejected(result.error);
    return false;
}
ResultTableModel::CellEditSnapshot ResultTableModel::cellEditSnapshot(const QModelIndex& index,
                                                                      const QString& text) const {
    if (index.model() != this || !(flags(index) & Qt::ItemIsEditable))
        return {};
    return {driver_, columns_[index.column()].databaseType, text,
            byteBudget_ - residentBytes_ - (stagedBytes_ - editBytes(index.row(), index.column())),
            true};
}
ResultTableModel::CellEditEvaluation
ResultTableModel::evaluateCellEdit(const CellEditSnapshot& snapshot) {
    CellEditEvaluation result;
    if (!snapshot.eligible) {
        result.error =
            tr("This cell is no longer editable. Close the editor and reopen an eligible cell.");
        return result;
    }
    AllocationCounter preflight{snapshot.byteBudget};
    if (!preflight.add(sizeof(Cell)) || !preflight.add(QtHeaderBytes) ||
        !preflight.add(std::size_t(snapshot.text.size()) + 1, sizeof(QChar))) {
        result.state = CellEditState::ResourceRefused;
        result.error = editBudgetError();
        return result;
    }
    try {
        result.value = EngineAdapter::parseGridEditValue(snapshot.driver, snapshot.databaseType,
                                                         snapshot.text, &result.error);
    } catch (const std::bad_alloc&) {
        result.state = CellEditState::ResourceRefused;
        result.error =
            tr("There is not enough memory to edit this value. Shorten the value and try again.");
        return result;
    }
    result.state = result.value ? CellEditState::Ready : CellEditState::TypeRejected;
    result.bytes = preflight.bytes;
    return result;
}
ResultTableModel::CellEditEvaluation
ResultTableModel::stageCellEdit(const QModelIndex& index, CellEditEvaluation evaluation) {
    if (evaluation.state != CellEditState::Ready)
        return evaluation;
    if (!evaluation.value || index.model() != this || !(flags(index) & Qt::ItemIsEditable)) {
        evaluation.state = CellEditState::Ineligible;
        evaluation.error =
            tr("This cell is no longer editable. Close the editor and reopen an eligible cell.");
        return evaluation;
    }
    AllocationCounter charge{byteBudget_ - residentBytes_ -
                             (stagedBytes_ - editBytes(index.row(), index.column()))};
    auto display = displayText(*evaluation.value);
    const bool fits = charge.add(sizeof(Cell)) &&
                      charge.add(editCharge(*evaluation.value, display)) &&
                      std::visit(
                          [&](const auto& value) {
                              using T = std::decay_t<decltype(value)>;
                              if constexpr (std::is_same_v<T, QString>)
                                  return charge.string(value);
                              else if constexpr (std::is_same_v<T, DecimalValue>)
                                  return charge.string(value.text);
                              else
                                  return true;
                          },
                          *evaluation.value);
    if (!fits) {
        evaluation.state = CellEditState::ResourceRefused;
        evaluation.error = editBudgetError();
        return evaluation;
    }
    evaluation.bytes = charge.bytes;
    startStep();
    stageValue(index.row(), index.column(), std::move(*evaluation.value), std::move(display),
               evaluation.bytes);
    finishStep(GridHistoryAction::EditCell);
    emit dataChanged(index, index);
    emit pendingEditsChanged(hasPendingEdits());
    return evaluation;
}
bool ResultTableModel::stageNull(int row, int column) {
    return stageCellAt(row, column, Cell{}, {});
}
bool ResultTableModel::stageCellAt(int row, int column, Cell value, const QString& expression,
                                   const QString& shown) {
    auto display = expression.isEmpty() ? displayText(value) : shown;
    AllocationCounter charge{byteBudget_ - residentBytes_ -
                             (stagedBytes_ - editBytes(row, column))};
    const auto* bytes = std::get_if<QByteArray>(&value);
    if (!charge.add(editCharge(value, display)) || (bytes && !charge.binary(*bytes)))
        return false;
    stageValue(row, column, std::move(value), std::move(display), charge.bytes);
    edits_[cellKey(row, column)].expression = expression;
    return true;
}
bool ResultTableModel::setNull(const QModelIndex& index) {
    if (!(flags(index) & Qt::ItemIsEditable))
        return false;
    startStep();
    const bool staged = stageNull(index.row(), index.column());
    finishStep(GridHistoryAction::SetNull);
    if (!staged)
        return false;
    emit dataChanged(index, index);
    emit pendingEditsChanged(hasPendingEdits());
    return true;
}
bool ResultTableModel::setNull(const QItemSelection& selection) {
    const Cell null;
    const auto charge = editCharge(null, displayText(null));
    std::size_t needed = 0, released = 0;
    for (const auto& range : selection) {
        if (!range.isValid() || range.model() != this)
            continue;
        const int bottom = std::min(rowCount() - 1, range.bottom());
        const int right = std::min(columnCount() - 1, range.right());
        for (int column = std::max(0, range.left()); column <= right; ++column)
            for (int row = std::max(0, range.top()); row <= bottom; ++row)
                if (cellEditable(row, column)) {
                    needed += charge;
                    released += editBytes(row, column);
                }
    }
    if (needed > byteBudget_ - residentBytes_ - stagedBytes_ + released)
        return false;
    bool changed = false;
    startStep();
    for (const auto& range : selection) {
        if (!range.isValid() || range.model() != this)
            continue;
        const int top = std::max(0, range.top());
        const int bottom = std::min(rowCount() - 1, range.bottom());
        const int left = std::max(0, range.left());
        const int right = std::min(columnCount() - 1, range.right());
        int firstRow = bottom + 1, lastRow = -1, firstColumn = right + 1, lastColumn = -1;
        for (int column = left; column <= right; ++column) {
            if (!editable_[column] && !insertEditable_[column])
                continue;
            for (int row = top; row <= bottom; ++row) {
                if (!cellEditable(row, column) || !stageNull(row, column))
                    continue;
                firstRow = std::min(firstRow, row);
                lastRow = std::max(lastRow, row);
                firstColumn = std::min(firstColumn, column);
                lastColumn = std::max(lastColumn, column);
            }
        }
        if (lastRow < 0)
            continue;
        changed = true;
        emit dataChanged(index(firstRow, firstColumn), index(lastRow, lastColumn));
    }
    finishStep(GridHistoryAction::SetNull);
    if (changed)
        emit pendingEditsChanged(hasPendingEdits());
    return changed;
}
bool ResultTableModel::hasEditableCell(const QItemSelection& selection) const {
    for (const auto& range : selection) {
        if (!range.isValid() || range.model() != this)
            continue;
        const int top = std::max(0, range.top());
        const int bottom = std::min(rowCount() - 1, range.bottom());
        const int right = std::min(columnCount() - 1, range.right());
        for (int column = std::max(0, range.left()); column <= right; ++column) {
            if (!editable_[column] && !insertEditable_[column])
                continue;
            for (int row = top; row <= bottom; ++row)
                if (cellEditable(row, column))
                    return true;
        }
    }
    return false;
}
std::vector<int> ResultTableModel::selectedRows(const QItemSelection& selection) const {
    std::vector<bool> selected(rows_.size(), false);
    for (const auto& range : selection) {
        if (!range.isValid() || range.model() != this || range.left() >= columnCount() ||
            range.right() < 0)
            continue;
        const int bottom = std::min(rowCount() - 1, range.bottom());
        for (int row = std::max(0, range.top()); row <= bottom; ++row)
            selected[row] = true;
    }
    std::vector<int> rows;
    for (std::size_t row = 0; row < selected.size(); ++row)
        if (selected[row])
            rows.push_back(static_cast<int>(row));
    return rows;
}
bool ResultTableModel::addRow() {
    const auto bytes = insertedRowBytes(columns_.size());
    if (!canInsert_ || !EngineAdapter::gridRowInsertError(qsizetype(rows_.size())).isEmpty() ||
        bytes > byteBudget_ - residentBytes_ - stagedBytes_)
        return false;
    beginInsertRows({}, rowCount(), rowCount());
    rows_.emplace_back(columns_.size());
    inserted_.push_back(true);
    deleted_.push_back(false);
    ++insertedCount_;
    stagedBytes_ += bytes;
    endInsertRows();
    startStep();
    recordAddedRow();
    finishStep(GridHistoryAction::AddRow);
    emit pendingEditsChanged(true);
    return true;
}
bool ResultTableModel::duplicateRow(int row, QString* error) {
    return duplicateRow(row, insertEditable_, error);
}
bool ResultTableModel::duplicateRow(int row, const std::vector<bool>& copyable, QString* error) {
    if (error)
        error->clear();
    const auto fail = [error](const QString& message) {
        if (error)
            *error = message;
        return false;
    };
    if (!canInsert_ || row < 0 || row >= rowCount() || copyable.size() != columns_.size())
        return fail(tr("This result cannot insert a duplicate row."));
    if (const auto full = EngineAdapter::gridRowInsertError(qsizetype(rows_.size()));
        !full.isEmpty())
        return fail(full);
    if (std::any_of(rows_[row].begin(), rows_[row].end(),
                    [this](const Cell& value) { return cellPolicy(value).blocksRowDuplicate; }))
        return fail(tr("Rows with fallback or unavailable values cannot be duplicated."));
    Row duplicate(columns_.size());
    std::vector<std::pair<std::size_t, CellEdit>> copied;
    auto bytes = insertedRowBytes(columns_.size());
    for (size_t column = 0; column < columns_.size(); ++column) {
        if (!insertEditable_[column] || !copyable[column])
            continue;
        if (cellPolicy(rows_[row][column]).duplicateRequiresLoad)
            return fail(tr("Load a complete value before duplicating this row."));
        duplicate[column] = rows_[row][column];
        const auto* source = edit(row, column);
        auto expression = source ? source->expression : QString();
        auto display = expression.isEmpty() ? displayText(duplicate[column]) : expression;
        const auto charge = editCharge(duplicate[column], display);
        bytes += charge;
        copied.emplace_back(column, CellEdit{charge, std::move(display),
                                             cellFilterable(row, static_cast<int>(column)),
                                             std::move(expression)});
    }
    if (bytes > byteBudget_ - residentBytes_ - stagedBytes_)
        return fail(tr("Duplicating this row would exceed the result grid memory limit."));
    beginInsertRows({}, rowCount(), rowCount());
    for (auto& [column, edit] : copied)
        edits_.emplace(cellKey(rows_.size(), column), std::move(edit));
    rows_.push_back(std::move(duplicate));
    inserted_.push_back(true);
    deleted_.push_back(false);
    ++insertedCount_;
    stagedBytes_ += bytes;
    endInsertRows();
    startStep();
    recordAddedRow();
    finishStep(GridHistoryAction::DuplicateRow);
    emit pendingEditsChanged(true);
    return true;
}
void ResultTableModel::markDeleted(const QModelIndexList& selection, bool deleted) {
    std::vector<int> selectedRows;
    for (const auto& i : selection) {
        if (i.isValid() && i.model() == this && i.row() < rowCount())
            selectedRows.push_back(i.row());
    }
    markRowsDeleted(std::move(selectedRows), deleted);
}
void ResultTableModel::markRowsDeleted(std::vector<int> selectedRows, bool deleted) {
    selectedRows.erase(std::remove_if(selectedRows.begin(), selectedRows.end(),
                                      [this](int row) { return row < 0 || row >= rowCount(); }),
                       selectedRows.end());
    std::sort(selectedRows.begin(), selectedRows.end(), std::greater<int>());
    selectedRows.erase(std::unique(selectedRows.begin(), selectedRows.end()), selectedRows.end());
    auto& step = startStep();
    for (const int row : selectedRows) {
        if (inserted_[row]) {
            if (!deleted)
                continue;
            step.bytes += sizeof(EditChange) + rowBytes(row);
            RowChange change{row, true, {}, {}};
            exchangeRow(change);
            step.changes.emplace_back(std::in_place_type<RowChange>, std::move(change));
        } else if (canDelete_ &&
                   (!deleted ||
                    std::none_of(rows_[row].begin(), rows_[row].end(), [this](const Cell& cell) {
                        return cellPolicy(cell).blocksRowDelete;
                    }))) {
            if (deleted_[row] == deleted)
                continue;
            exchangeDeleted(row);
            step.bytes += sizeof(EditChange);
            step.changes.emplace_back(std::in_place_type<DeletedChange>, row);
        }
    }
    finishStep(deleted ? GridHistoryAction::DeleteRows : GridHistoryAction::RestoreRows);
    emit pendingEditsChanged(hasPendingEdits());
}
ResultTableModel::PendingChanges ResultTableModel::pendingChanges() const {
    std::unordered_set<std::size_t> edited;
    for (const auto& [key, staged] : edits_)
        if (const auto row = cellKeyRow(key); !inserted_[row] && !deleted_[row])
            edited.insert(row);
    return {edited.size(), insertedCount_, deletedCount_};
}
bool ResultTableModel::hasPendingEdits() const {
    return !edits_.empty() || insertedCount_ != 0 || deletedCount_ != 0;
}

std::optional<ResultTableModel::CopyShape>
ResultTableModel::copyShape(const QItemSelection& selection, int scope) const {
    if (rows_.empty() || columns_.empty())
        return std::nullopt;
    CopyShape shape;
    shape.maxColumn = columnCount() - 1;
    if (scope == 2) {
        shape.rows.resize(rows_.size());
        std::iota(shape.rows.begin(), shape.rows.end(), 0);
        return shape;
    }
    std::vector<QRect> ranges;
    const QRect page(0, 0, columnCount(), rowCount());
    for (const auto& range : selection) {
        if (!range.isValid() || range.model() != this)
            continue;
        const QRect clipped =
            QRect(QPoint(range.left(), range.top()), QPoint(range.right(), range.bottom()))
                .intersected(page);
        if (!clipped.isEmpty())
            ranges.push_back(clipped);
    }
    if (ranges.empty())
        return std::nullopt;
    if (scope == 1) {
        std::vector<bool> selected(rows_.size(), false);
        for (const auto& range : ranges)
            std::fill(selected.begin() + range.top(), selected.begin() + range.bottom() + 1, true);
        for (std::size_t row = 0; row < selected.size(); ++row)
            if (selected[row])
                shape.rows.push_back(static_cast<int>(row));
        return shape;
    }
    QRect bounds = ranges.front();
    for (const auto& range : ranges)
        bounds = bounds.united(range);
    shape.minColumn = bounds.left();
    shape.maxColumn = bounds.right();
    shape.rows.resize(static_cast<std::size_t>(bounds.height()));
    std::iota(shape.rows.begin(), shape.rows.end(), bounds.top());
    const auto width = static_cast<std::size_t>(bounds.width());
    shape.selected.assign(shape.rows.size() * width, false);
    for (const auto& range : ranges)
        for (int row = range.top(); row <= range.bottom(); ++row) {
            const auto line = shape.selected.begin() +
                              std::ptrdiff_t(row - bounds.top()) * std::ptrdiff_t(bounds.width());
            std::fill(line + (range.left() - bounds.left()),
                      line + (range.right() - bounds.left()) + 1, true);
        }
    return shape;
}

std::vector<std::pair<int, int>>
ResultTableModel::copyDeferredCells(const QItemSelection& selection, int scope) const {
    std::vector<std::pair<int, int>> deferred;
    const auto shape = copyShape(selection, scope);
    if (!shape)
        return deferred;
    for (std::size_t line = 0; line < shape->rows.size(); ++line)
        for (int column = shape->minColumn; column <= shape->maxColumn; ++column)
            if (shape->contains(line, column) &&
                std::holds_alternative<DeferredValue>(rows_[shape->rows[line]][column]))
                deferred.emplace_back(shape->rows[line], column);
    return deferred;
}

std::optional<ResultTableModel::CopySnapshot>
ResultTableModel::copySnapshot(const QItemSelection& selection, int scope,
                               const ResolvedCells& resolved) const {
    const auto shape = copyShape(selection, scope);
    if (!shape)
        return std::nullopt;
    CopySnapshot snapshot;
    snapshot.byteBudget = byteBudget_;
    for (const auto& [position, value] : resolved) {
        const auto [row, column] = position;
        std::optional<Cell> original;
        if (row >= 0 && row < rowCount() && column >= 0 && column < columnCount())
            original = rows_[row][column];
        snapshot.resolutions.push_back({std::move(original), value});
    }
    for (int column = shape->minColumn; column <= shape->maxColumn; ++column) {
        snapshot.columns.append(columns_[static_cast<std::size_t>(column)].name);
        snapshot.sourceTables.append(
            column < static_cast<int>(cellMetadata_.size())
                ? cellMetadata_[static_cast<std::size_t>(column)].sourceQualifiedName
                : QString{});
    }
    snapshot.rows.reserve(shape->rows.size());
    for (std::size_t line = 0; line < shape->rows.size(); ++line) {
        const int row = shape->rows[line];
        auto& output = snapshot.rows.emplace_back();
        output.reserve(static_cast<std::size_t>(shape->maxColumn - shape->minColumn) + 1);
        for (int column = shape->minColumn; column <= shape->maxColumn; ++column) {
            if (!shape->contains(line, column)) {
                output.emplace_back(std::nullopt);
                continue;
            }
            const auto found = resolved.find({row, column});
            output.emplace_back(CopyCellSnapshot{
                rows_[row][column],
                found == resolved.end() ? std::nullopt : std::optional<Cell>(found->second),
                inserted_[row] && !touched(row, column)});
        }
    }
    return snapshot;
}
}
