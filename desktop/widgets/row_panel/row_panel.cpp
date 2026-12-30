#include "widgets/row_panel/row_panel.h"
#include "design_system/button/button.h"
#include "design_system/metrics/metrics.h"
#include "design_system/panel_state/panel_state.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "models/row_field_model.h"
#include "widgets/filter_field/filter_field.h"
#include "widgets/result_column_header/result_column_header.h"
#include <QHBoxLayout>
#include <QHeaderView>
#include <QTableView>
#include <QVBoxLayout>

namespace choscordb {
class RowPanel::FieldView final : public QTableView {
  public:
    explicit FieldView(RowPanel& panel) : QTableView(&panel), panel_(panel) {}

  protected:
    bool edit(const QModelIndex& index, EditTrigger trigger, QEvent* event) override {
        const bool editing = state() == EditingState;
        const bool handled = QTableView::edit(index, trigger, event);
        if (!editing && state() == EditingState)
            panel_.step(RowPanelState::Event::EditStarted);
        return handled;
    }
    void closeEditor(QWidget* editor, QAbstractItemDelegate::EndEditHint hint) override {
        panel_.step(RowPanelState::Event::EditEnded);
        QTableView::closeEditor(editor, hint);
    }
    void currentChanged(const QModelIndex& current, const QModelIndex& previous) override {
        QTableView::currentChanged(current, previous);
        if (const auto source = panel_.sourceIndex(current); source.isValid()) {
            panel_.column_ = source.column();
            emit panel_.fieldChosen(source);
        }
    }

  private:
    RowPanel& panel_;
};

RowPanel::RowPanel(const QString& name, QWidget* parent)
    : QWidget(parent), model_(new RowFieldModel(this)), title_(new design::Text({}, this)),
      filter_(new FilterField(this)), fields_(new FieldView(*this)) {
    setObjectName(name);
    setAccessibleName(tr("Row panel"));
    setProperty("designSurface", "panel");
    setMinimumWidth(design::layoutMetrics().minimumRowPanelWidth);
    title_->setObjectName(name + "Title");
    title_->setTextStyle(design::TextStyle::Headline);
    auto* dismiss = design::createDismissButton(tr("Close row panel"), this);
    dismiss->setObjectName(name + "Close");
    connect(dismiss, &QPushButton::clicked, this, &RowPanel::closeRequested);
    filter_->setObjectName(name + "Filter");
    filter_->setPlaceholderText(tr("Filter fields…"));
    filter_->setAccessibleName(tr("Filter fields"));
    placeholder_ = design::createPanelStateText({}, fields_->viewport());
    placeholder_->setObjectName(name + "Placeholder");
    fields_->setObjectName(name + "Fields");
    fields_->setAccessibleName(tr("Row fields"));
    fields_->setFrameShape(QFrame::NoFrame);
    fields_->setWordWrap(false);
    fields_->setTabKeyNavigation(false);
    fields_->setSelectionMode(QAbstractItemView::SingleSelection);
    fields_->setVerticalHeader(new ResultColumnHeader(fields_, Qt::Vertical));
    auto* delegate = design::configureResultTable(*fields_);
    fields_->setAlternatingRowColors(false);
    fields_->verticalHeader()->setDefaultSectionSize(
        design::dimension(design::Dimension::TableRow));
    fields_->horizontalHeader()->hide();
    fields_->horizontalHeader()->setStretchLastSection(true);
    fields_->setModel(model_);
    auto* header = new QHBoxLayout;
    header->setSpacing(design::spacing(design::Spacing::Two));
    header->addWidget(title_, 1);
    header->addWidget(dismiss);
    auto* controls = new QVBoxLayout;
    const int inset = design::spacing(design::Spacing::Two);
    controls->setContentsMargins(inset, design::spacing(design::Spacing::One), inset, inset);
    controls->setSpacing(design::spacing(design::Spacing::One));
    controls->addLayout(header);
    controls->addWidget(filter_);
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    layout->addLayout(controls);
    layout->addWidget(fields_, 1);
    auto* overlay = new QVBoxLayout(fields_->viewport());
    overlay->setContentsMargins(inset, inset, inset, inset);
    overlay->addWidget(placeholder_);
    connect(delegate, &design::ResultTableDelegate::linkActivated, this,
            [this](const QModelIndex& field) { emit linkActivated(sourceIndex(field)); });
    connect(filter_, &FilterField::filterChanged, this, [this](const QString& text) {
        model_->setFilter(text);
        selectField(column_);
        updateContent();
    });
    connect(model_, &RowFieldModel::rowLost, this, [this] { step(RowPanelState::Event::RowLost); });
    hide();
}
RowPanel::~RowPanel() = default;
QTableView* RowPanel::fields() const {
    return fields_;
}
QModelIndex RowPanel::sourceIndex(const QModelIndex& field) const {
    return model_->sourceIndex(field);
}
QSize RowPanel::sizeHint() const {
    return {design::layoutMetrics().initialRowPanelWidth, QWidget::sizeHint().height()};
}
void RowPanel::setSource(QAbstractItemModel* source) {
    model_->setSource(source);
}
void RowPanel::open(const QModelIndex& current) {
    step(current.isValid() ? RowPanelState::Event::OpenWithRow
                           : RowPanelState::Event::OpenWithoutRow,
         current);
}
void RowPanel::close() {
    step(RowPanelState::Event::Close);
}
void RowPanel::choose(const QModelIndex& current) {
    if (!open_)
        return;
    if (current.isValid() && current.row() == model_->sourceRow())
        selectField(current.column());
    else
        step(current.isValid() ? RowPanelState::Event::RowChosen : RowPanelState::Event::RowLost,
             current);
}
void RowPanel::setAvailable(bool available) {
    available_ = available;
    setVisible(open_ && available_);
}
void RowPanel::step(RowPanelState::Event event, const QModelIndex& current) {
    using Effect = RowPanelState::Effect;
    switch (state_.step(event)) {
    case Effect::SaveDraftThenShowRow:
        saveDraft();
        [[fallthrough]];
    case Effect::ShowRow:
        showRow(current);
        showOpen(true);
        break;
    case Effect::DropDraftThenShowEmpty:
    case Effect::ShowEmpty:
        showRow({});
        showOpen(true);
        break;
    case Effect::SaveDraftThenHide:
        saveDraft();
        [[fallthrough]];
    case Effect::Hide:
        showOpen(false);
        showRow({});
        break;
    case Effect::None:
        break;
    }
}
void RowPanel::saveDraft() {
    design::commitCellEditor(*fields_, design::RejectedDraft::Close);
}
void RowPanel::showRow(const QModelIndex& current) {
    model_->setRow(current);
    if (current.isValid())
        selectField(current.column());
    updateContent();
}
void RowPanel::selectField(int sourceColumn) {
    column_ = sourceColumn;
    if (const auto field = model_->fieldIndex(sourceColumn); field != fields_->currentIndex())
        fields_->setCurrentIndex(field);
}
void RowPanel::updateContent() {
    const int row = model_->sourceRow();
    const bool shown = model_->rowCount() > 0;
    title_->setText(model_->rowTitle());
    design::showPanelState(placeholder_,
                           shown     ? design::PanelStateKind::Hidden
                           : row < 0 ? design::PanelStateKind::Empty
                                     : design::PanelStateKind::NoMatch,
                           shown     ? QString()
                           : row < 0 ? tr("Select a row to see its fields.")
                                     : tr("No fields match the filter."));
}
void RowPanel::showOpen(bool open) {
    open_ = open;
    setVisible(open_ && available_);
}
void RowPanel::resizeEvent(QResizeEvent* event) {
    QWidget::resizeEvent(event);
    fields_->verticalHeader()->setMaximumWidth(width() * 2 / 5);
}
}
