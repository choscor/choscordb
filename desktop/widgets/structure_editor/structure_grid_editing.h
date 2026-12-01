#pragma once
#include "bridge/structure_types.h"
#include <QList>
#include <QObject>
#include <QPointer>
#include <QStringList>
#include <QStyledItemDelegate>

class QColor;
class QMenu;
class QModelIndex;
class QStandardItemModel;
class QTableView;
class QWidget;
namespace choscordb {
class StructureEditor;
inline constexpr int StructurePropertyRole = Qt::UserRole + 2;
inline constexpr int StructureBaseTextRole = Qt::UserRole + 3;
class StructureGridEditing final : public QObject {
    Q_OBJECT
  public:
    StructureGridEditing(QTableView* grid, QStandardItemModel* model, QObject* parent);
    void setEditor(StructureEditor* editor);
    void columnsRendered();
    void refresh();
    [[nodiscard]] QWidget* createEditor(QWidget* parent, const QModelIndex& index) const;
    void setEditorData(QWidget* editor, const QModelIndex& index) const;
    void commit(QWidget* editor, const QModelIndex& index);
    bool fillMenu(QMenu& menu, const QModelIndex& index);

  signals:
    void failed(const QString& message);
    void edited();

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

  private:
    [[nodiscard]] bool active() const;
    [[nodiscard]] const StructureGridLine* lineAt(int row) const;
    [[nodiscard]] const StructureGridCell* cellAt(const QModelIndex& index) const;
    void show(int row, const QColor& placeholderColor);
    void request(StructureGridAction action, int row, const QString& field = {},
                 const QString& value = {});
    QTableView* grid_;
    QStandardItemModel* model_;
    QPointer<StructureEditor> editor_;
    QStringList types_;
    StructureGrid view_;
    QList<qsizetype> rowLine_;
    QList<qsizetype> columnField_;
    int baseRows_ = -1;
};
class StructureGridDelegate : public QStyledItemDelegate {
  public:
    StructureGridDelegate(StructureGridEditing* grid, QObject* parent);
    void paint(QPainter* painter, const QStyleOptionViewItem& option,
               const QModelIndex& index) const override;
    QWidget* createEditor(QWidget* parent, const QStyleOptionViewItem& option,
                          const QModelIndex& index) const override;
    void setEditorData(QWidget* editor, const QModelIndex& index) const override;
    void setModelData(QWidget* editor, QAbstractItemModel* model,
                      const QModelIndex& index) const override;

  private:
    StructureGridEditing* grid_;
};
}
