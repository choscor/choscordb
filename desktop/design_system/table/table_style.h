#pragma once

#include "design_system/theme.h"

#include <QModelIndex>
#include <QPixmap>
#include <QPointer>
#include <QString>
#include <QStyledItemDelegate>
#include <optional>
#include <vector>
class QFont;
class QTableView;
class QAction;
class QItemSelectionModel;
class QAbstractItemModel;

namespace choscordb::design {
inline constexpr int ChoiceLabelsRole = Qt::UserRole + 20;
inline constexpr int ChoiceNullableRole = Qt::UserRole + 21;
inline constexpr int ForeignKeyLinkLabelRole = Qt::UserRole + 22;
inline constexpr int TypedNullEditRole = Qt::UserRole + 23;
inline constexpr int CellNullRole = Qt::UserRole + 24;
inline constexpr int ForeignKeyLinkRole = Qt::UserRole + 25;
inline constexpr int CellChangeRole = Qt::UserRole + 26;
inline constexpr QKeyCombination OpenReferenceKey = Qt::CTRL | Qt::ALT | Qt::Key_Return;
enum class CellChange { None, Changed, Inserted, Deleted };

class ResultTableDelegate final : public QStyledItemDelegate {
    Q_OBJECT
  public:
    explicit ResultTableDelegate(QTableView& table);
    void paint(QPainter* painter, const QStyleOptionViewItem& option,
               const QModelIndex& index) const override;
    QWidget* createEditor(QWidget* parent, const QStyleOptionViewItem& option,
                          const QModelIndex& index) const override;
    void updateEditorGeometry(QWidget* editor, const QStyleOptionViewItem& option,
                              const QModelIndex& index) const override;
    void setEditorData(QWidget* editor, const QModelIndex& index) const override;
    void setModelData(QWidget* editor, QAbstractItemModel* model,
                      const QModelIndex& index) const override;
    bool editorEvent(QEvent* event, QAbstractItemModel* model, const QStyleOptionViewItem& option,
                     const QModelIndex& index) override;
    bool helpEvent(QHelpEvent* event, QAbstractItemView* view, const QStyleOptionViewItem& option,
                   const QModelIndex& index) override;

  signals:
    void linkActivated(const QModelIndex& index);
    void refusalSettled();

  private:
    bool eventFilter(QObject* watched, QEvent* event) override;
    bool commitFromKey(QWidget& editor, const QKeyEvent& key);
    void settleRefusal() const;
    void bindSelectionModel();
    void updateLinkAction();
    const ResolvedTheme& theme(const QWidget& widget) const;
    QPixmap linkPixmap(const QColor& color, int size, qreal ratio) const;
    struct LinkPixmap {
        QRgb color;
        int size;
        qreal ratio;
        QPixmap pixmap;
    };
    mutable std::optional<ResolvedTheme> theme_;
    mutable qint64 themePalette_ = 0;
    mutable std::vector<LinkPixmap> linkPixmaps_;
    QTableView& table_;
    QAction* linkAction_ = nullptr;
    QPointer<QItemSelectionModel> selectionModel_;
    QPointer<QAbstractItemModel> model_;
    mutable QPersistentModelIndex refusedIndex_;
    mutable QString refusedDraft_;
};

void paintCellChangeTint(QPainter& painter, QStyleOptionViewItem& option, const QModelIndex& index,
                         const Colors& colors);
void paintCellChangeMark(QPainter& painter, const QRect& cell, const QModelIndex& index,
                         const Colors& colors);
enum class RejectedDraft { KeepOpen, Close };
const QFont& nullValueFont();
bool commitCellEditor(QTableView& table, RejectedDraft rejected);
void configureDataTable(QTableView& table);
void fitColumnsToContents(QTableView& table);
ResultTableDelegate* configureResultTable(QTableView& table);
}
