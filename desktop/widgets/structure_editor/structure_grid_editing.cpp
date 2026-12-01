#include "widgets/structure_editor/structure_grid_editing.h"
#include "bridge/engine_adapter.h"
#include "design_system/table/table_style.h"
#include "design_system/theme.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/structure_editor/structure_editor.h"
#include <QAction>
#include <QComboBox>
#include <QHash>
#include <QKeyEvent>
#include <QLineEdit>
#include <QMenu>
#include <QStandardItemModel>
#include <QStyle>
#include <QTableView>

namespace choscordb {
namespace {
constexpr char kInitialValue[] = "structureGridInitialValue";
void put(QStandardItem* item, int role, const QVariant& value) {
    if (item->data(role) != value)
        item->setData(value, role);
}
QString editorValue(QWidget* editor) {
    if (auto* box = qobject_cast<QComboBox*>(editor))
        return box->isEditable() ? box->currentText() : box->currentData().toString();
    if (auto* line = qobject_cast<QLineEdit*>(editor))
        return line->text();
    return {};
}
}
StructureGridEditing::StructureGridEditing(QTableView* grid, QStandardItemModel* model,
                                           QObject* parent)
    : QObject(parent), grid_(grid), model_(model) {
    grid_->installEventFilter(this);
    connect(model_, &QAbstractItemModel::modelReset, this, [this] {
        baseRows_ = -1;
        rowLine_.clear();
    });
}
void StructureGridEditing::setEditor(StructureEditor* editor) {
    if (editor_)
        editor_->disconnect(this);
    editor_ = editor;
    if (editor_) {
        types_ = EngineAdapter::structureTypes(editor_->table().driver);
        connect(editor_, &StructureEditor::stateChanged, this, &StructureGridEditing::refresh);
    }
    refresh();
}
void StructureGridEditing::columnsRendered() {
    baseRows_ = model_->rowCount();
    for (int row = 0; row < baseRows_; ++row)
        for (int column = 0; column < model_->columnCount(); ++column)
            if (auto* item = model_->item(row, column))
                item->setData(item->text(), StructureBaseTextRole);
    refresh();
}
bool StructureGridEditing::active() const {
    return editor_ && baseRows_ >= 0 && !editor_->loading() && !editor_->isApplying();
}
void StructureGridEditing::refresh() {
    grid_->setEditTriggers(active()
                               ? QAbstractItemView::DoubleClicked | QAbstractItemView::AnyKeyPressed
                               : QAbstractItemView::NoEditTriggers);
    if (baseRows_ < 0)
        return;
    view_ = active() ? EngineAdapter::structureGrid(editor_->table(), editor_->changes())
                     : StructureGrid{};
    columnField_.fill(-1, model_->columnCount());
    for (int column = 0; column < model_->columnCount(); ++column) {
        const auto key = model_->headerData(column, Qt::Horizontal, StructurePropertyRole);
        for (qsizetype field = 0; field < view_.fields.size(); ++field)
            if (key.isValid() && view_.fields.at(field).property == key.toString())
                columnField_[column] = field;
    }
    QHash<QString, qsizetype> columnLines;
    QList<qsizetype> appended;
    for (qsizetype line = 0; line < view_.lines.size(); ++line) {
        const auto& row = view_.lines.at(line).row;
        if (row.kind == StructureGridRowKind::Column)
            columnLines.insert(row.column, line);
        else
            appended.push_back(line);
    }
    const int shownRows = model_->rowCount();
    const int rows = baseRows_ + int(appended.size());
    if (model_->rowCount() > rows)
        model_->removeRows(rows, model_->rowCount() - rows);
    while (model_->rowCount() < rows) {
        QList<QStandardItem*> items;
        for (int column = 0; column < model_->columnCount(); ++column) {
            auto* item = new QStandardItem;
            if (const auto* first = baseRows_ > 0 ? model_->item(0, column) : nullptr)
                item->setFont(first->font());
            items.push_back(item);
        }
        model_->appendRow(items);
    }
    rowLine_.fill(-1, model_->rowCount());
    const auto placeholder = design::resolvedThemeForWidget(*grid_).colors.textSubtle;
    for (int row = 0; row < model_->rowCount(); ++row) {
        const auto* name = row < baseRows_ ? model_->item(row, 0) : nullptr;
        rowLine_[row] = row >= baseRows_ ? appended.at(row - baseRows_)
                        : name ? columnLines.value(name->data(StructureBaseTextRole).toString(), -1)
                               : -1;
        show(row, placeholder);
    }
    if (model_->rowCount() != shownRows)
        design::fitColumnsToContents(*grid_);
}
const StructureGridLine* StructureGridEditing::lineAt(int row) const {
    const auto line = row >= 0 && row < rowLine_.size() ? rowLine_.at(row) : -1;
    return line >= 0 ? &view_.lines.at(line) : nullptr;
}
const StructureGridCell* StructureGridEditing::cellAt(const QModelIndex& index) const {
    const auto* line = lineAt(index.row());
    const auto field = index.column() >= 0 && index.column() < columnField_.size()
                           ? columnField_.at(index.column())
                           : -1;
    return line && field >= 0 && field < line->cells.size() ? &line->cells.at(field) : nullptr;
}
void StructureGridEditing::show(int row, const QColor& placeholderColor) {
    const auto* line = lineAt(row);
    const bool newRow = line && line->row.kind == StructureGridRowKind::New;
    for (int column = 0; column < model_->columnCount(); ++column) {
        auto* item = model_->item(row, column);
        if (!item)
            continue;
        const auto base = item->data(StructureBaseTextRole).toString();
        const auto* cell = cellAt(model_->index(row, column));
        const bool placeholder = newRow && column == 0;
        const auto text = placeholder             ? tr("New column")
                          : cell && cell->pending ? *cell->pending
                                                  : base;
        put(item, Qt::DisplayRole, text);
        put(item, Qt::ForegroundRole, placeholder ? QVariant(placeholderColor) : QVariant());
        const auto change =
            !line                                        ? design::CellChange::None
            : line->state == StructureGridState::Dropped ? design::CellChange::Deleted
            : line->state == StructureGridState::Added   ? design::CellChange::Inserted
            : cell && cell->pending                      ? design::CellChange::Changed
                                                         : design::CellChange::None;
        put(item, design::CellChangeRole,
            change == design::CellChange::None ? QVariant() : QVariant(int(change)));
        auto font = item->font();
        font.setStrikeOut(line && line->state == StructureGridState::Dropped);
        if (font != item->font())
            item->setFont(font);
        item->setEditable(cell && cell->unavailable.isEmpty());
        put(item, Qt::ToolTipRole,
            cell && !cell->unavailable.isEmpty() ? cell->unavailable
            : placeholder                        ? tr("Type a name to add a column.")
                                                 : text);
    }
}
QWidget* StructureGridEditing::createEditor(QWidget* parent, const QModelIndex& index) const {
    const auto* cell = cellAt(index);
    if (!active() || !cell || !cell->unavailable.isEmpty())
        return nullptr;
    const auto& field = view_.fields.at(columnField_.at(index.column()));
    QWidget* editor = nullptr;
    if (!field.choices.isEmpty()) {
        editor = codeLabelChoices(field.choices, parent);
    } else if (field.input == QStringLiteral("editable_choice")) {
        auto* box = new QComboBox(parent);
        box->setEditable(true);
        box->addItems(types_);
        editor = box;
    } else {
        editor = new QLineEdit(parent);
    }
    editor->setObjectName(QStringLiteral("structureGridEditor_") + field.code);
    editor->setAccessibleName(model_->headerData(index.column(), Qt::Horizontal).toString());
    return editor;
}
void StructureGridEditing::setEditorData(QWidget* editor, const QModelIndex& index) const {
    const auto* cell = cellAt(index);
    if (!cell)
        return;
    const auto value =
        cell->value ? *cell->value : model_->data(index, StructureBaseTextRole).toString();
    editor->setProperty(kInitialValue, value);
    if (auto* box = qobject_cast<QComboBox*>(editor); box && box->isEditable())
        box->setCurrentText(value);
    else if (box)
        box->setCurrentIndex(box->findData(value));
    else if (auto* line = qobject_cast<QLineEdit*>(editor))
        line->setText(value);
}
void StructureGridEditing::commit(QWidget* editor, const QModelIndex& index) {
    const auto* cell = cellAt(index);
    const auto value = editorValue(editor);
    if (!cell || value == editor->property(kInitialValue).toString())
        return;
    request(StructureGridAction::Set, index.row(),
            view_.fields.at(columnField_.at(index.column())).code, value);
}
void StructureGridEditing::request(StructureGridAction action, int row, const QString& field,
                                   const QString& value) {
    const auto* line = lineAt(row);
    if (!line)
        return;
    if (!active())
        return;
    QString error;
    const auto changes = EngineAdapter::editStructureGrid(
        editor_->table(), editor_->changes(), {action, line->row, field, value}, &error);
    if (!changes) {
        emit failed(error);
        return;
    }
    editor_->setChanges(*changes);
    emit edited();
}
bool StructureGridEditing::fillMenu(QMenu& menu, const QModelIndex& index) {
    const auto* line = active() ? lineAt(index.row()) : nullptr;
    if (!line || line->row.kind == StructureGridRowKind::New)
        return false;
    const int row = index.row();
    menu.setToolTipsVisible(true);
    auto* drop = menu.addAction(tr("Drop column"));
    drop->setObjectName("structureGridDrop");
    drop->setEnabled(line->dropUnavailable.isEmpty() && line->state != StructureGridState::Dropped);
    drop->setToolTip(line->dropUnavailable);
    connect(drop, &QAction::triggered, this,
            [this, row] { request(StructureGridAction::Drop, row); });
    auto* revert = menu.addAction(tr("Revert column changes"));
    revert->setObjectName("structureGridRevert");
    revert->setEnabled(line->state != StructureGridState::Unchanged);
    connect(revert, &QAction::triggered, this,
            [this, row] { request(StructureGridAction::Revert, row); });
    return true;
}
bool StructureGridEditing::eventFilter(QObject* watched, QEvent* event) {
    if (watched == grid_ && event->type() == QEvent::PaletteChange && active()) {
        refresh();
        design::fitColumnsToContents(*grid_);
    }
    if (watched != grid_ || event->type() != QEvent::KeyPress || !active())
        return QObject::eventFilter(watched, event);
    const auto key = static_cast<QKeyEvent*>(event)->key();
    const auto current = grid_->currentIndex();
    if (key == Qt::Key_Return || key == Qt::Key_Enter || key == Qt::Key_F2) {
        const auto* cell = cellAt(current);
        if (!cell)
            return QObject::eventFilter(watched, event);
        if (!cell->unavailable.isEmpty())
            emit failed(cell->unavailable);
        else
            grid_->edit(current);
        return true;
    }
    if (key == Qt::Key_Delete || key == Qt::Key_Backspace) {
        const auto* line = lineAt(current.row());
        if (!line || line->row.kind == StructureGridRowKind::New)
            return QObject::eventFilter(watched, event);
        if (!line->dropUnavailable.isEmpty())
            emit failed(line->dropUnavailable);
        else
            request(StructureGridAction::Drop, current.row());
        return true;
    }
    return QObject::eventFilter(watched, event);
}
StructureGridDelegate::StructureGridDelegate(StructureGridEditing* grid, QObject* parent)
    : QStyledItemDelegate(parent), grid_(grid) {}
void StructureGridDelegate::paint(QPainter* painter, const QStyleOptionViewItem& option,
                                  const QModelIndex& index) const {
    if (index.data(design::CellChangeRole).toInt() == int(design::CellChange::None) ||
        !option.widget) {
        QStyledItemDelegate::paint(painter, option, index);
        return;
    }
    QStyleOptionViewItem marked(option);
    initStyleOption(&marked, index);
    const auto colors = design::resolvedThemeForWidget(*option.widget).colors;
    design::paintCellChangeTint(*painter, marked, index, colors);
    option.widget->style()->drawControl(QStyle::CE_ItemViewItem, &marked, painter, option.widget);
    design::paintCellChangeEdge(*painter, option.rect, index, colors);
}
QWidget* StructureGridDelegate::createEditor(QWidget* parent, const QStyleOptionViewItem&,
                                             const QModelIndex& index) const {
    auto* editor = grid_->createEditor(parent, index);
    if (auto* box = qobject_cast<QComboBox*>(editor); box && !box->isEditable())
        connect(box, &QComboBox::activated, box,
                [delegate = const_cast<StructureGridDelegate*>(this), box](int) {
                    emit delegate->commitData(box);
                    emit delegate->closeEditor(box);
                });
    return editor;
}
void StructureGridDelegate::setEditorData(QWidget* editor, const QModelIndex& index) const {
    grid_->setEditorData(editor, index);
}
void StructureGridDelegate::setModelData(QWidget* editor, QAbstractItemModel*,
                                         const QModelIndex& index) const {
    grid_->commit(editor, index);
}
}
