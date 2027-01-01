#include "design_system/table/table_style.h"

#include "design_system/fonts/fonts.h"
#include "design_system/icons.h"
#include "design_system/metrics/metrics.h"
#include "design_system/theme.h"
#include "design_system/tooltip/tooltip.h"

#include <QAbstractItemView>
#include <QAction>
#include <QApplication>
#include <QComboBox>
#include <QHeaderView>
#include <QHelpEvent>
#include <QItemSelectionModel>
#include <QKeyEvent>
#include <QLineEdit>
#include <QMetaProperty>
#include <QMouseEvent>
#include <QPainter>
#include <QTableView>
#include <QTimer>
#include <utility>

namespace choscordb::design {
namespace {
QRect linkRect(const QRect& cell) {
    const int width = dimension(Dimension::IconSmall) + 2 * spacing(Spacing::Two);
    return QRect(cell.right() - width + 1, cell.top(), width, cell.height());
}

bool hasLink(const QModelIndex& index) {
    if (!index.isValid())
        return false;
    if (const auto link = index.data(ForeignKeyLinkRole); link.isValid())
        return link.toBool();
    return !index.data(ForeignKeyLinkLabelRole).toString().isEmpty();
}

class LinkCursor final : public QObject {
  public:
    explicit LinkCursor(QTableView& table) : QObject(&table), table_(table) {
        table.viewport()->installEventFilter(this);
    }

  protected:
    bool eventFilter(QObject*, QEvent* event) override {
        if (event->type() == QEvent::MouseMove) {
            const auto point = static_cast<QMouseEvent*>(event)->position().toPoint();
            const auto index = table_.indexAt(point);
            const bool overLink =
                hasLink(index) && linkRect(table_.visualRect(index)).contains(point);
            if (overLink)
                table_.viewport()->setCursor(Qt::PointingHandCursor);
            else
                table_.viewport()->unsetCursor();
        } else if (event->type() == QEvent::Leave) {
            table_.viewport()->unsetCursor();
        }
        return false;
    }

  private:
    QTableView& table_;
};

QStringList choices(const QModelIndex& index) {
    if (!(index.flags() & Qt::ItemIsEditable))
        return {};
    return index.data(ChoiceLabelsRole).toStringList();
}
}

ResultTableDelegate::ResultTableDelegate(QTableView& table)
    : QStyledItemDelegate(&table), table_(table) {
    linkAction_ = new QAction(tr("Open referenced row"), &table);
    linkAction_->setObjectName(QStringLiteral("resultCellOpenReference"));
    linkAction_->setShortcut(QKeySequence(OpenReferenceKey));
    linkAction_->setShortcutContext(Qt::WidgetWithChildrenShortcut);
    table.addAction(linkAction_);
    connect(linkAction_, &QAction::triggered, this, [this] {
        const auto index = table_.currentIndex();
        if (hasLink(index))
            emit linkActivated(index);
    });
    table.installEventFilter(this);
    table.viewport()->installEventFilter(this);
    bindSelectionModel();
}

void ResultTableDelegate::bindSelectionModel() {
    auto* current = table_.selectionModel();
    if (current == selectionModel_ && table_.model() == model_)
        return;
    if (selectionModel_)
        disconnect(selectionModel_, nullptr, this, nullptr);
    selectionModel_ = current;
    if (current)
        connect(current, &QItemSelectionModel::currentChanged, this,
                [this] { updateLinkAction(); });
    if (model_)
        disconnect(model_, nullptr, this, nullptr);
    model_ = table_.model();
    if (model_) {
        connect(model_, &QAbstractItemModel::dataChanged, this, [this] { updateLinkAction(); });
        connect(model_, &QAbstractItemModel::modelReset, this, [this] { updateLinkAction(); });
    }
    updateLinkAction();
}

void ResultTableDelegate::updateLinkAction() {
    const auto label = table_.currentIndex().data(ForeignKeyLinkLabelRole).toString();
    linkAction_->setEnabled(!label.isEmpty());
    linkAction_->setText(label.isEmpty() ? tr("Open referenced row") : label);
    linkAction_->setToolTip(label);
}

const ResolvedTheme& ResultTableDelegate::theme(const QWidget& widget) const {
    const auto palette = widget.palette().cacheKey();
    if (!theme_ || themePalette_ != palette) {
        theme_ = resolvedThemeForWidget(widget);
        themePalette_ = palette;
        linkPixmaps_.clear();
    }
    return *theme_;
}

QPixmap ResultTableDelegate::linkPixmap(const QColor& color, int size, qreal ratio) const {
    for (const auto& cached : linkPixmaps_)
        if (cached.color == color.rgba() && cached.size == size &&
            qFuzzyCompare(cached.ratio, ratio))
            return cached.pixmap;
    if (linkPixmaps_.size() >= 4)
        linkPixmaps_.clear();
    auto pixmap = themedIcon(Icon::Link, color, size).pixmap(QSize(size, size), ratio);
    linkPixmaps_.push_back({color.rgba(), size, ratio, pixmap});
    return pixmap;
}

bool ResultTableDelegate::eventFilter(QObject* watched, QEvent* event) {
    if (watched == &table_ &&
        (event->type() == QEvent::PaletteChange || event->type() == QEvent::StyleChange)) {
        theme_.reset();
        linkPixmaps_.clear();
    }
    if (watched == &table_ && event->type() == QEvent::ChildAdded)
        QTimer::singleShot(0, this, [this] { bindSelectionModel(); });
    if (watched == table_.viewport() &&
        (event->type() == QEvent::MouseButtonRelease || event->type() == QEvent::KeyRelease))
        QTimer::singleShot(0, this, [this] { updateLinkAction(); });
    if (!table_.tabKeyNavigation() && (watched == &table_ || watched == table_.viewport()))
        return false;
    if (auto* editor = qobject_cast<QLineEdit*>(watched);
        editor && event->type() == QEvent::KeyPress &&
        commitFromKey(*editor, *static_cast<QKeyEvent*>(event)))
        return true;
    return QStyledItemDelegate::eventFilter(watched, event);
}

bool ResultTableDelegate::commitFromKey(QWidget& editor, const QKeyEvent& key) {
    if (key.key() == Qt::Key_Escape) {
        settleRefusal();
        return false;
    }
    const auto hint = key.key() == Qt::Key_Tab       ? EditNextItem
                      : key.key() == Qt::Key_Backtab ? EditPreviousItem
                                                     : SubmitModelCache;
    if (hint == SubmitModelCache && key.key() != Qt::Key_Return && key.key() != Qt::Key_Enter)
        return false;
    emit commitData(&editor);
    if (!refusedIndex_.isValid())
        emit closeEditor(&editor, hint);
    return true;
}

void ResultTableDelegate::settleRefusal() const {
    const bool refused = refusedIndex_.isValid();
    refusedIndex_ = QPersistentModelIndex();
    refusedDraft_.clear();
    if (refused)
        emit const_cast<ResultTableDelegate*>(this)->refusalSettled();
}

void paintCellChangeTint(QPainter& painter, QStyleOptionViewItem& option, const QModelIndex& index,
                         const Colors& colors) {
    const auto change = index.data(CellChangeRole).toInt();
    if (change == int(CellChange::None))
        return;
    const auto [tint, tone] =
        change == int(CellChange::Deleted)    ? std::pair(colors.dangerTint, colors.textDanger)
        : change == int(CellChange::Inserted) ? std::pair(colors.successTint, colors.textSuccess)
                                              : std::pair(colors.warningTint, colors.textWarning);
    constexpr auto active = QStyle::State_Selected | QStyle::State_MouseOver;
    const auto fill = composite(tint, colors.base);
    painter.fillRect(option.rect,
                     option.state & active ? composite(withOpacity(tone, 0.12), fill) : fill);
    option.state &= ~active;
}

void paintCellChangeMark(QPainter& painter, const QRect& cell, const QModelIndex& index,
                         const Colors& colors) {
    if (index.data(CellChangeRole).toInt() == int(CellChange::Deleted))
        painter.fillRect(cell.left(), cell.center().y(), cell.width(), focusSpec().borderWidth,
                         colors.textDanger);
}

void ResultTableDelegate::paint(QPainter* painter, const QStyleOptionViewItem& option,
                                const QModelIndex& index) const {
    QStyleOptionViewItem rowOption(option);
    initStyleOption(&rowOption, index);
    auto* style = rowOption.widget ? rowOption.widget->style() : QApplication::style();
    if (option.widget)
        paintCellChangeTint(*painter, rowOption, index, theme(*option.widget).colors);
    const bool link = hasLink(index);
    if (link) {
        auto strip = rowOption;
        strip.rect.setLeft(linkRect(option.rect).left());
        style->drawPrimitive(QStyle::PE_PanelItemViewItem, &strip, painter, strip.widget);
        rowOption.rect.setRight(strip.rect.left() - 1);
    }
    style->drawControl(QStyle::CE_ItemViewItem, &rowOption, painter, rowOption.widget);
    if (option.widget)
        paintCellChangeMark(*painter, option.rect, index, theme(*option.widget).colors);
    if (!link || !option.widget)
        return;
    const QRect hit = linkRect(option.rect);
    const int iconSize = dimension(Dimension::IconSmall);
    const QRect iconRect(hit.center().x() - iconSize / 2, hit.center().y() - iconSize / 2, iconSize,
                         iconSize);
    const auto& colors = theme(*option.widget).colors;
    painter->drawPixmap(
        iconRect,
        linkPixmap(option.state & QStyle::State_Selected
                       ? colors.textDefault
                       : readableColor(colors.brand, colors.base, colors.textDefault),
                   iconSize, painter->device() ? painter->device()->devicePixelRatioF() : 1.0));
}

QWidget* ResultTableDelegate::createEditor(QWidget* parent, const QStyleOptionViewItem& option,
                                           const QModelIndex& index) const {
    const auto labels = choices(index);
    if (labels.isEmpty())
        return QStyledItemDelegate::createEditor(parent, option, index);
    auto* combo = new QComboBox(parent);
    combo->setEditable(false);
    combo->setObjectName(QStringLiteral("resultCellChoiceEditor"));
    combo->setAccessibleName(tr("Cell choices"));
    combo->addItems(labels);
    if (index.data(ChoiceNullableRole).toBool())
        combo->addItem(tr("NULL"), true);
    connect(combo, &QComboBox::activated, combo,
            [delegate = const_cast<ResultTableDelegate*>(this), combo](int) {
                emit delegate->commitData(combo);
                emit delegate->closeEditor(combo);
            });
    return combo;
}

void ResultTableDelegate::updateEditorGeometry(QWidget* editor, const QStyleOptionViewItem& option,
                                               const QModelIndex& index) const {
    QStyledItemDelegate::updateEditorGeometry(editor, option, index);
    auto place = editor->geometry();
    place.moveTop(option.rect.center().y() - place.height() / 2);
    if (const auto* area = editor->parentWidget())
        place.moveTop(qMax(0, qMin(place.top(), area->height() - place.height())));
    editor->setGeometry(place);
}

void ResultTableDelegate::setEditorData(QWidget* editor, const QModelIndex& index) const {
    auto* combo = qobject_cast<QComboBox*>(editor);
    if (!combo) {
        QStyledItemDelegate::setEditorData(editor, index);
        if (auto* line = qobject_cast<QLineEdit*>(editor); line && refusedIndex_ == index)
            line->setText(refusedDraft_);
        return;
    }
    const QString value = index.data(Qt::EditRole).toString();
    int selected = combo->findText(value);
    if (index.data(CellNullRole).toBool() && index.data(ChoiceNullableRole).toBool())
        selected = combo->count() - 1;
    combo->setCurrentIndex(selected);
}

void ResultTableDelegate::setModelData(QWidget* editor, QAbstractItemModel* model,
                                       const QModelIndex& index) const {
    auto* combo = qobject_cast<QComboBox*>(editor);
    if (!combo) {
        const auto draft = editor->metaObject()->userProperty().read(editor);
        if (model->setData(index, draft, Qt::EditRole)) {
            settleRefusal();
        } else {
            refusedIndex_ = index;
            refusedDraft_ = draft.toString();
        }
        return;
    }
    if (combo->currentIndex() < 0)
        return;
    if (combo->currentData().toBool())
        model->setData(index, {}, TypedNullEditRole);
    else
        model->setData(index, combo->currentText(), Qt::EditRole);
}

bool ResultTableDelegate::editorEvent(QEvent* event, QAbstractItemModel* model,
                                      const QStyleOptionViewItem& option,
                                      const QModelIndex& index) {
    if (hasLink(index) &&
        (event->type() == QEvent::MouseButtonPress || event->type() == QEvent::MouseButtonRelease ||
         event->type() == QEvent::MouseButtonDblClick)) {
        auto* mouse = static_cast<QMouseEvent*>(event);
        if (mouse->button() == Qt::LeftButton && linkRect(option.rect).contains(mouse->pos())) {
            if (event->type() == QEvent::MouseButtonRelease)
                emit linkActivated(index);
            return true;
        }
    }
    return QStyledItemDelegate::editorEvent(event, model, option, index);
}

bool ResultTableDelegate::helpEvent(QHelpEvent* event, QAbstractItemView* view,
                                    const QStyleOptionViewItem& option, const QModelIndex& index) {
    if (hasLink(index) && linkRect(option.rect).contains(event->pos())) {
        detail::showTooltip(view->viewport(), linkRect(option.rect),
                            index.data(ForeignKeyLinkLabelRole).toString());
        return true;
    }
    return QStyledItemDelegate::helpEvent(event, view, option, index);
}

const QFont& nullValueFont() {
    static const auto font = [] {
        auto italic = resolveTypography(TextStyle::Callout);
        italic.setItalic(true);
        return italic;
    }();
    return font;
}

bool commitCellEditor(QTableView& table, RejectedDraft rejected) {
    const QPersistentModelIndex index = table.currentIndex();
    auto* editor = index.isValid() ? table.indexWidget(index) : nullptr;
    if (!editor)
        return false;
    const auto draft = editor->metaObject()->userProperty().read(editor).toString();
    bool staged = draft == index.data(Qt::EditRole).toString();
    const auto watch =
        QObject::connect(table.model(), &QAbstractItemModel::dataChanged, editor,
                         [&staged, index](const QModelIndex& first, const QModelIndex& last) {
                             staged = staged || QItemSelectionRange(first, last).contains(index);
                         });
    auto* delegate = table.itemDelegateForIndex(index);
    emit delegate->commitData(editor);
    QObject::disconnect(watch);
    if (staged || rejected == RejectedDraft::Close)
        emit delegate->closeEditor(editor, QAbstractItemDelegate::NoHint);
    return staged;
}

void configureDataTable(QTableView& table) {
    table.setShowGrid(false);
    table.setAlternatingRowColors(true);
    table.horizontalHeader()->setDefaultAlignment(Qt::AlignLeft | Qt::AlignVCenter);
    table.verticalHeader()->setDefaultAlignment(Qt::AlignCenter);
}

void fitColumnsToContents(QTableView& table) {
    if (!table.model())
        return;
    // perf-ok: configureDataTable callers limit the content sample to 50 rows.
    table.resizeColumnsToContents();
    for (int column = 0; column < table.model()->columnCount(); ++column)
        table.setColumnWidth(
            column, qMax(table.horizontalHeader()->sectionSizeHint(column),
                         qBound(dimension(Dimension::TableColumnMin), table.columnWidth(column),
                                dimension(Dimension::TableColumnMax))));
}

ResultTableDelegate* configureResultTable(QTableView& table) {
    configureDataTable(table);
    table.horizontalHeader()->setSectionResizeMode(QHeaderView::Interactive);
    table.verticalHeader()->setResizeContentsPrecision(50);
    auto* delegate = new ResultTableDelegate(table);
    table.setItemDelegate(delegate);
    table.setMouseTracking(true);
    new LinkCursor(table);
    return delegate;
}
}
