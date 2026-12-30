#include "widgets/row_panel/field_table.h"
#include "design_system/metrics/metrics.h"
#include "design_system/table/table_style.h"
#include "widgets/result_column_header/result_column_header.h"
#include <QHeaderView>
#include <QTableView>

namespace choscordb {
design::ResultTableDelegate* configureFieldTable(QTableView& table) {
    table.setFrameShape(QFrame::NoFrame);
    table.setWordWrap(false);
    table.setTabKeyNavigation(false);
    table.setSelectionMode(QAbstractItemView::SingleSelection);
    table.setVerticalHeader(new ResultColumnHeader(&table, Qt::Vertical));
    auto* delegate = design::configureResultTable(table);
    table.setAlternatingRowColors(false);
    table.verticalHeader()->setDefaultSectionSize(design::dimension(design::Dimension::TableRow));
    table.horizontalHeader()->hide();
    table.horizontalHeader()->setStretchLastSection(true);
    return delegate;
}
}
