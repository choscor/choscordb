#include "widgets/row_panel/related_rows_view.h"
#include "design_system/metrics/metrics.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "models/related_rows_model.h"
#include "widgets/row_panel/field_table.h"
#include "widgets/screen_state/screen_state.h"
#include <QFrame>
#include <QHeaderView>
#include <QTableView>
#include <QVBoxLayout>

namespace choscordb {
RelatedRowsView::RelatedRowsView(const QString& name, QWidget* parent)
    : QWidget(parent), model_(new RelatedRowsModel(this)), list_(new QTableView(this)),
      status_(design::createPanelStateText({}, this)) {
    setObjectName(name);
    setAccessibleName(tr("Related rows"));
    setFocusProxy(list_);
    status_->setObjectName(name + "Status");
    list_->setObjectName(name + "Tables");
    list_->setAccessibleName(tr("Tables with related rows"));
    list_->setEditTriggers(QAbstractItemView::NoEditTriggers);
    auto* delegate = configureFieldTable(*list_);
    list_->setModel(model_);
    auto* title = new design::Text(tr("Related rows"), this);
    title->setObjectName(name + "Title");
    title->setTextStyle(design::TextStyle::Headline);
    const int inset = design::spacing(design::Spacing::Two);
    auto* heading = new QVBoxLayout;
    heading->setContentsMargins(inset, inset, inset, inset);
    heading->addWidget(title);
    heading->addWidget(status_);
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, design::spacing(design::Spacing::One));
    layout->setSpacing(0);
    auto* line = new QFrame(this);
    line->setFrameShape(QFrame::HLine);
    layout->addWidget(line);
    layout->addLayout(heading);
    layout->addWidget(list_);
    connect(delegate, &design::ResultTableDelegate::linkActivated, this,
            &RelatedRowsView::activate);
    connect(list_, &QTableView::activated, this, &RelatedRowsView::activate);
    hide();
}
void RelatedRowsView::showTables(const QList<RelatedTable>& tables, PanelState state,
                                 const QString& detail) {
    model_->setTables(tables);
    list_->setVisible(!tables.isEmpty());
    if (state == PanelState::Incomplete)
        design::showPanelState(status_, design::PanelStateKind::Empty, detail);
    else
        presentPanel(status_, PanelKind::RelatedRows, state, detail);
    show();
    emit tablesChanged();
}
void RelatedRowsView::showRows(const QList<RelatedRows>& rows) {
    model_->setRows(rows);
}
int RelatedRowsView::headerHint() const {
    return model_->rowCount() ? list_->verticalHeader()->sizeHint().width() : 0;
}
void RelatedRowsView::fit(int headerWidth, int listHeight) {
    list_->verticalHeader()->setFixedWidth(headerWidth);
    const int row = design::dimension(design::Dimension::TableRow);
    const int rows = qMin(model_->rowCount(), qMax(1, listHeight / row));
    list_->setFixedHeight(rows * row);
}
const QList<RelatedTable>& RelatedRowsView::tables() const {
    return model_->tables();
}
void RelatedRowsView::activate(const QModelIndex& index) {
    if (const auto filter = model_->filter(index); !filter.isEmpty())
        emit rowsRequested(model_->tables()[index.row()], filter);
}
}
