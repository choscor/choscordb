#pragma once

#include "bridge/grid_edit_types.h"
#include "bridge/related_rows.h"
#include "bridge/result_cell.h"
#include <QAbstractTableModel>
#include <QByteArray>
#include <QHash>
#include <QItemSelection>
#include <QString>
#include <QStringList>
#include <array>
#include <cstddef>
#include <cstdint>
#include <map>
#include <memory>
#include <optional>
#include <unordered_map>
#include <variant>
#include <vector>
namespace choscordb {
class GridEditHistory;
struct ResultCellMetadata {
    QString sourceColumn;
    QString sourceObject;
    QString sourceQualifiedName;
    std::optional<bool> nullable;
    bool boolean = false;
    QStringList enumChoices;
    QString targetObject;
    QString targetQualifiedName;
    QString targetColumn;
    bool operator==(const ResultCellMetadata&) const = default;
};
class ResultTableModel final : public QAbstractTableModel {
    Q_OBJECT
  public:
    static constexpr int HeaderTypeRole = Qt::UserRole + 1;
    static constexpr int HeaderKeyRole = Qt::UserRole + 2;
    static constexpr int HeaderNameRole = Qt::UserRole + 3;
    static constexpr int ResultValueKindRole = Qt::UserRole + 4;
    static constexpr int HeaderSortRole = Qt::UserRole + 5;
    static constexpr qsizetype DisplayPreviewChars = 512;
    void setSortRanks(const QHash<int, int>& ranks);
    using Row = std::vector<Cell>;
    using ResolvedCells = std::map<std::pair<int, int>, Cell>;
    enum class JsonViewScope { Cell, Row, Page };
    enum class JsonViewState { Ready, NeedsDeferred, Invalid, Unavailable };
    struct JsonViewSnapshot {
        JsonViewScope scope = JsonViewScope::Row;
        std::vector<ResultColumn> columns;
        std::vector<Row> rows;
        std::vector<std::vector<bool>> touched;
        std::vector<bool> inserted;
        ResolvedCells resolved;
        std::size_t byteBudget = 0;
        int column = 0;
    };
    struct JsonViewEvaluation {
        JsonViewState state = JsonViewState::Invalid;
        QString json;
        QString error;
    };
    struct CopyCellSnapshot {
        Cell original;
        std::optional<Cell> resolved;
        bool insertedOmitted = false;
    };
    struct CopyResolutionSnapshot {
        std::optional<Cell> original;
        Cell resolved;
    };
    struct CopySnapshot {
        std::vector<std::vector<std::optional<CopyCellSnapshot>>> rows;
        std::vector<CopyResolutionSnapshot> resolutions;
        std::size_t byteBudget = 0;
        QString format = QStringLiteral("tsv");
        QString driver;
        QStringList columns;
        QStringList sourceTables;
    };
    struct CopyEvaluation {
        QString text;
        QString error;
    };
    enum class CellEditState { Ready, TypeRejected, ResourceRefused, Ineligible };
    struct CellEditSnapshot {
        QString driver;
        QString databaseType;
        QString text;
        std::size_t byteBudget = 0;
        bool eligible = false;
    };
    struct CellEditEvaluation {
        CellEditState state = CellEditState::Ineligible;
        std::optional<Cell> value;
        QString error;
        std::size_t bytes = 0;
    };
    static std::size_t defaultBytes();
    explicit ResultTableModel(QObject* parent = nullptr, std::size_t byteBudget = defaultBytes());
    ~ResultTableModel() override;
    std::size_t residentBytes() const { return residentBytes_; }
    std::size_t byteBudget() const { return byteBudget_; }
    bool setByteBudget(std::size_t bytes);
    struct PreparedPage {
        std::vector<ResultColumn> columns;
        std::vector<Row> rows;
        std::vector<QString> display;
        std::vector<bool> filterable;
        std::vector<QString> headerTypes;
        quint64 firstRow = 0;
        std::optional<std::size_t> bytes;
    };
    static PreparedPage preparePage(std::vector<ResultColumn> columns, std::vector<Row> rows,
                                    std::vector<bool> filterable, quint64 firstRow);
    std::optional<DeferredValue> deferredValue(const QModelIndex& index) const;
    int rowCount(const QModelIndex& parent = {}) const override;
    int columnCount(const QModelIndex& parent = {}) const override;
    QVariant data(const QModelIndex& index, int role = Qt::DisplayRole) const override;
    void multiData(const QModelIndex& index, QModelRoleDataSpan roleDataSpan) const override;
    QVariant headerData(int section, Qt::Orientation orientation,
                        int role = Qt::DisplayRole) const override;
    bool setPage(PreparedPage page, std::vector<ResultCellMetadata> metadata = {});
    bool setPage(std::vector<ResultColumn> columns, std::vector<Row> rows, quint64 firstRow,
                 std::vector<ResultCellMetadata> metadata = {});
    bool setCellMetadata(std::vector<ResultCellMetadata> metadata);
    struct RowIdentity {
        QStringList columns;
        std::vector<int> fields;
        std::vector<std::optional<QString>> values;
        int row = 0, column = 0;
    };
    RowIdentity rowIdentity(int row, int column) const;
    std::optional<int> findRow(const RowIdentity& identity) const;
    QString sourceObject(int column) const;
    SourceRow sourceRow(int row, const QString& object, const QStringList& columns) const;
    std::optional<ResultCellMetadata> linkedColumn(const QModelIndex& index) const;
    std::optional<Cell> cellValue(const QModelIndex& index) const;
    void setEditableColumns(std::vector<bool> editable, bool canInsert, bool canDelete,
                            std::vector<bool> insertEditable = {});
    void setKeyColumns(std::vector<bool> keys);
    Qt::ItemFlags flags(const QModelIndex& index) const override;
    bool setData(const QModelIndex& index, const QVariant& value, int role = Qt::EditRole) override;
    void setDriver(const QString& driver) { driver_ = driver; }
    CellEditSnapshot cellEditSnapshot(const QModelIndex& index, const QString& text) const;
    static CellEditEvaluation evaluateCellEdit(const CellEditSnapshot& snapshot);
    CellEditEvaluation stageCellEdit(const QModelIndex& index, CellEditEvaluation evaluation);
    bool setNull(const QModelIndex& index);
    bool setNull(const QItemSelection& selection);
    bool hasEditableCell(const QItemSelection& selection) const;
    std::vector<int> selectedRows(const QItemSelection& selection) const;
    bool addRow();
    bool duplicateRow(int row, QString* error = nullptr);
    bool duplicateRow(int row, const std::vector<bool>& copyable, QString* error = nullptr);
    void markDeleted(const QModelIndexList& selection, bool deleted);
    void markRowsDeleted(std::vector<int> rows, bool deleted);
    void discardEdits();
    void clearAppliedEdits();
    QString undoLabel() const;
    QString redoLabel() const;
    QModelIndex undoEdit();
    QModelIndex redoEdit();
    bool hasPendingEdits() const;
    struct PendingChanges {
        quint64 edited = 0, added = 0, deleted = 0;
    };
    PendingChanges pendingChanges() const;
    bool canInsert() const { return canInsert_; }
    bool canDelete() const { return canDelete_; }
    bool hasEditableColumn() const;
    bool hasInsertedRows() const { return insertedCount_ != 0; }
    bool hasDeletedRows() const { return deletedCount_ != 0; }
    const std::vector<ResultColumn>& columns() const { return columns_; }
    std::size_t originalRowCount() const { return originalRowCount_; }
    const Row& originalRow(std::size_t row) const;
    const std::vector<Row>& rows() const { return rows_; }
    bool touched(std::size_t row, std::size_t column) const;
    std::vector<bool> touchedRow(std::size_t row) const;
    std::vector<QString> expressionRow(std::size_t row) const;
    bool cellWritable(int row, int column) const;
    std::optional<bool> columnNullable(int column) const;
    bool stageCell(const QModelIndex& index, Cell value, const QString& expression = {},
                   const QString& shown = {});
    struct StagedCell {
        int row = 0, column = 0;
        Cell value;
    };
    QString stageCells(std::vector<StagedCell> cells,
                       GridHistoryAction action = GridHistoryAction::EditCell);
    bool omitInsertedCell(const QModelIndex& index);
    const std::vector<bool>& inserted() const { return inserted_; }
    const std::vector<bool>& deleted() const { return deleted_; }
    std::optional<CopySnapshot> copySnapshot(const QItemSelection& selection, int scope,
                                             const ResolvedCells& resolved = {}) const;
    std::vector<std::pair<int, int>> copyDeferredCells(const QItemSelection& selection,
                                                       int scope) const;
    static CopyEvaluation evaluateCopy(CopySnapshot snapshot);
    std::optional<JsonViewSnapshot> jsonViewSnapshot(JsonViewScope scope, int row, int column,
                                                     const ResolvedCells& resolved = {}) const;
    static JsonViewEvaluation evaluateJsonView(JsonViewSnapshot snapshot);

  signals:
    void pendingEditsChanged(bool pending);
    void cellEditRejected(const QString& reason);

  private:
    struct CopyShape {
        std::vector<int> rows;
        int minColumn = 0;
        int maxColumn = -1;
        std::vector<bool> selected;
        bool contains(std::size_t line, int column) const {
            return selected.empty() ||
                   selected[line * static_cast<std::size_t>(maxColumn - minColumn + 1) +
                            static_cast<std::size_t>(column - minColumn)];
        }
    };
    std::optional<CopyShape> copyShape(const QItemSelection& selection, int scope) const;
    struct CellEdit {
        std::size_t bytes = 0;
        QString display;
        bool filterable = false;
        QString expression;
    };
    static quint64 cellKey(std::size_t row, std::size_t column) {
        return (quint64(row) << 32) | quint64(column);
    }
    static std::size_t cellKeyRow(quint64 key) { return std::size_t(key >> 32); }
    const CellEdit* edit(std::size_t row, std::size_t column) const;
    std::size_t editBytes(int row, int column) const;
    static std::size_t editCharge(const Cell& value, const QString& display);
    static QString cellDisplay(const Cell& value);
    std::optional<QString> identityValue(int row, int column) const;
    bool validIndex(const QModelIndex& index) const;
    QVariant cellData(int row, int column, int role) const;
    const GridCellPolicy& cellPolicy(const Cell& cell) const;
    bool cellEditable(int row, int column) const;
    bool cellFilterable(int row, int column) const;
    void stageValue(int row, int column, Cell value, QString display, std::size_t bytes);
    bool stageNull(int row, int column);
    bool stageCellAt(int row, int column, Cell value, const QString& expression,
                     const QString& shown = {});
    struct CellChange {
        int row = 0, column = 0;
        Cell value;
        std::optional<CellEdit> edit;
    };
    struct RowChange {
        int row = 0;
        bool present = false;
        Row cells;
        std::vector<std::pair<std::size_t, CellEdit>> edits;
    };
    struct DeletedChange {
        int row = 0;
    };
    struct StagedChange {
        bool discarded = false;
        std::map<std::size_t, Row> changedRows;
        std::vector<Row> addedRows;
        std::unordered_map<quint64, CellEdit> edits;
        std::vector<bool> deleted;
        std::size_t insertedCount = 0, deletedCount = 0, stagedBytes = 0;
    };
    using EditChange = std::variant<CellChange, RowChange, DeletedChange, StagedChange>;
    struct EditStep {
        std::vector<EditChange> changes;
        std::size_t bytes = 0;
    };
    EditStep& startStep();
    void finishStep(GridHistoryAction action);
    void recordCell(int row, int column, const Cell& next);
    void recordAddedRow();
    std::size_t rowBytes(int row) const;
    void exchangeCell(CellChange& change);
    void exchangeRow(RowChange& change);
    void exchangeDeleted(int row);
    void exchangeStaged(StagedChange& change);
    void shiftEdits(std::size_t from, bool down);
    QModelIndex replayStep(quint64 id, bool backward);
    QModelIndex replayChanges(std::vector<EditChange>& changes, bool backward);
    void clearHistory();
    void preserveOriginal(int row);
    bool linkable(int row, int column) const;
    void applyCellMetadata(std::vector<ResultCellMetadata> metadata);
    void resetPendingCounts();
    std::vector<ResultColumn> columns_;
    QString driver_;
    std::vector<ResultCellMetadata> cellMetadata_;
    std::vector<Row> rows_;
    std::map<std::size_t, Row> editedOriginals_;
    std::size_t originalRowCount_ = 0;
    std::size_t insertedCount_ = 0, deletedCount_ = 0;
    std::vector<QString> display_;
    std::vector<bool> filterable_;
    std::vector<QString> headerTypes_;
    std::unordered_map<quint64, CellEdit> edits_;
    std::vector<bool> linkColumns_;
    std::array<GridCellPolicy, GridCellKinds> cellPolicies_;
    std::vector<bool> inserted_, deleted_, editable_;
    std::vector<bool> insertEditable_;
    std::vector<bool> keyColumns_;
    QHash<int, int> sortRanks_;
    bool canInsert_ = false, canDelete_ = false;
    quint64 firstRow_ = 0;
    std::unique_ptr<GridEditHistory> history_;
    std::unordered_map<quint64, std::vector<EditChange>> steps_;
    std::optional<EditStep> recording_;
    std::size_t byteBudget_;
    std::size_t residentBytes_ = 0;
    std::size_t stagedBytes_ = 0;
};
}
