#include "widgets/data_search_dialog/data_search_dialog.h"
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/panel_state/panel_state.h"
#include "design_system/switch/switch.h"
#include "design_system/table/table_style.h"
#include "design_system/tabs/segmented_control.h"
#include "design_system/theme.h"
#include "models/data_search_model.h"
#include "widgets/screen_state/screen_state.h"
#include <QButtonGroup>
#include <QCheckBox>
#include <QComboBox>
#include <QFormLayout>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QStackedWidget>
#include <QTableView>
#include <QVBoxLayout>
#include <utility>

namespace choscordb {
using bridge_detail::fromRust;
namespace {
constexpr int UsesCaseRole = Qt::UserRole + 1;
constexpr int RowColumn = 3;
}
DataSearchDialog::DataSearchDialog(EngineAdapter* adapter, DataSearchTarget target, QWidget* parent)
    : DialogShell(parent), adapter_(adapter), target_(std::move(target)),
      text_(new QLineEdit(this)), mode_(new QComboBox(this)), scope_(new QComboBox(this)),
      timeLimit_(codeLabelChoices(EngineAdapter::dataSearchTimeLimits(), this)),
      matchCase_(design::createSwitch(tr("Match case"), this)),
      includeViews_(design::createSwitch(tr("Include views and external tables"), this)),
      matches_(new DataSearchModel({tr("Table"), tr("Column"), tr("Value"), tr("Row")}, this)),
      gaps_(new DataSearchModel({tr("Table"), tr("Reason")}, this)) {
    setObjectName("dataSearchDialog");
    setWindowTitle(tr("Search data"));
    setAppModal();
    resize(design::dialogInitialSize(design::DialogSize::Results));
    auto* sections = createSections();
    auto* heading = new design::Text(tr("Search data"), sections->headerLayout()->parentWidget());
    heading->setTextStyle(design::TextStyle::Headline);
    sections->headerLayout()->addWidget(heading);
    auto* dismiss = sections->addDismissButton(tr("Close data search"));
    dismiss->setObjectName("dataSearchDismiss");
    connect(dismiss, &QPushButton::clicked, this, &DataSearchDialog::reject);
    auto* body = sections->bodyLayout()->parentWidget();
    body->setProperty("designSurface", "panel");
    body->setAttribute(Qt::WA_StyledBackground);
    createForm(*sections);
    createResults(*sections);
    createFooter(*sections);
    connect(adapter, &EngineAdapter::eventReady, this, &DataSearchDialog::handleEvent);
    updateResults();
    updateActions();
}
DataSearchDialog::~DataSearchDialog() {
    if (search_ && adapter_)
        adapter_->cancelExport(*search_);
}
void DataSearchDialog::createForm(design::DialogSections& sections) {
    auto* body = sections.bodyLayout()->parentWidget();
    auto* description = createDescription(
        tr("Find a text in the tables of %1. The search has its own session and reads one table "
           "at a time.")
            .arg(target_.name),
        body);
    description->setObjectName("dataSearchDescription");
    sections.bodyLayout()->addWidget(description);
    text_->setObjectName("dataSearchText");
    mode_->setObjectName("dataSearchMode");
    scope_->setObjectName("dataSearchScope");
    timeLimit_->setObjectName("dataSearchTimeLimit");
    matchCase_->setObjectName("dataSearchMatchCase");
    includeViews_->setObjectName("dataSearchIncludeViews");
    for (const auto& mode : EngineAdapter::dataSearchModes()) {
        mode_->addItem(mode.label, mode.code);
        mode_->setItemData(mode_->count() - 1, mode.usesCase, UsesCaseRole);
    }
    validation_ = new design::FieldValidation(text_, body);
    auto* columns = new QHBoxLayout;
    columns->setSpacing(design::spacing(design::Spacing::Six));
    sections.bodyLayout()->addLayout(columns);
    auto* left = new QVBoxLayout;
    auto* right = new QVBoxLayout;
    columns->addLayout(left, 1);
    columns->addLayout(right, 1);
    auto* what = sections.addForm(left);
    sections.addFormRow(what, tr("Find"), validation_);
    sections.addFormRow(what, tr("Compare"), mode_);
    what->addRow(QString(), matchCase_);
    auto* where = sections.addForm(right);
    sections.addFormRow(where, tr("Search in"), scope_);
    sections.addFormRow(where, tr("Time limit for each table"), timeLimit_);
    where->addRow(QString(), includeViews_);
    connect(text_, &QLineEdit::textChanged, this, [this] { validation_->setError({}); });
    connect(text_, &QLineEdit::returnPressed, this, &DataSearchDialog::start);
    connect(mode_, &QComboBox::currentIndexChanged, this, &DataSearchDialog::updateActions);
}
QTableView* DataSearchDialog::createTable(DataSearchModel* model, const QString& name,
                                          const QString& label, int stretchColumn) {
    auto* table = new QTableView(results_);
    table->setObjectName(name);
    table->setAccessibleName(label);
    table->setModel(model);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setSelectionMode(QAbstractItemView::SingleSelection);
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setWordWrap(false);
    table->setTabKeyNavigation(false);
    table->verticalHeader()->hide();
    table->verticalHeader()->setSectionResizeMode(QHeaderView::Fixed);
    design::configureDataTable(*table);
    for (int column = 0; column < model->columnCount(); ++column)
        table->setColumnWidth(column, design::dimension(design::Dimension::TableColumnMin) *
                                          (column == RowColumn ? 3 : 2));
    table->horizontalHeader()->setSectionResizeMode(stretchColumn, QHeaderView::Stretch);
    results_->addWidget(table);
    return table;
}
void DataSearchDialog::createResults(design::DialogSections& sections) {
    auto* body = sections.bodyLayout()->parentWidget();
    auto* tabs = new design::SegmentedControl(body);
    tabs->setObjectName("dataSearchPages");
    pages_ = new QButtonGroup(this);
    for (const auto page : {Page::Matches, Page::Gaps}) {
        auto* button = new design::Button({}, tabs);
        button->setObjectName(page == Page::Matches ? "dataSearchMatchesTab" : "dataSearchGapsTab");
        tabs->addTextSegment(button);
        pages_->addButton(button, int(page));
        connect(button, &QPushButton::clicked, this, &DataSearchDialog::updateResults);
    }
    pages_->button(int(Page::Matches))->setChecked(true);
    sections.bodyLayout()->addWidget(tabs);
    results_ = new QStackedWidget(body);
    results_->setObjectName("dataSearchResults");
    matchTable_ = createTable(matches_, "dataSearchMatches", tr("Matches"), 2);
    gapTable_ = createTable(gaps_, "dataSearchGaps", tr("Not searched"), 1);
    placeholder_ = design::createPanelStateText({}, results_);
    placeholder_->setObjectName("dataSearchPlaceholder");
    results_->addWidget(placeholder_);
    sections.bodyLayout()->addWidget(results_, 1);
    connect(matchTable_, &QTableView::activated, this, &DataSearchDialog::openMatch);
    connect(matchTable_->selectionModel(), &QItemSelectionModel::selectionChanged, this,
            &DataSearchDialog::updateActions);
}
void DataSearchDialog::createFooter(design::DialogSections& sections) {
    status_ = sections.addStatusLine();
    status_->setObjectName("dataSearchStatus");
    status_->hide();
    open_ = sections.addAction(design::DialogActionRole::Utility, tr("Open row"));
    open_->setObjectName("dataSearchOpen");
    close_ = sections.addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    close_->setObjectName("dataSearchCancel");
    start_ = sections.addAction(design::DialogActionRole::Primary, tr("Search"));
    start_->setObjectName("dataSearchStart");
    connect(open_, &QPushButton::clicked, this, &DataSearchDialog::openMatch);
    connect(close_, &QPushButton::clicked, this, [this] { search_ ? cancel() : reject(); });
    connect(start_, &QPushButton::clicked, this, &DataSearchDialog::start);
}
void DataSearchDialog::showScopes(const QList<DataSearchScope>& scopes) {
    if (!search_ && (scopes_.isEmpty() || scopes.size() > 1)) {
        scopes_ = scopes;
        scope_->clear();
        for (const auto& scope : scopes_)
            scope_->addItem(scope.label);
        clearResults();
        status_->hide();
        updateResults();
        updateActions();
    }
    open();
    text_->setFocus();
    text_->selectAll();
}
DataSearchRequest DataSearchDialog::request() const {
    return {text_->text(),
            mode_->currentData().toString(),
            matchCase_->isChecked(),
            scopes_.value(scope_->currentIndex()),
            includeViews_->isChecked(),
            timeLimit_->currentData().toString()};
}
void DataSearchDialog::clearResults() {
    matches_->clear();
    gaps_->clear();
    pages_->button(int(Page::Matches))->setChecked(true);
}
void DataSearchDialog::start() {
    if (search_ || !adapter_)
        return;
    const auto wanted = request();
    if (const auto error = EngineAdapter::dataSearchError(wanted); !error.isEmpty()) {
        validation_->setError(error);
        text_->setFocus();
        return;
    }
    clearResults();
    QString error;
    search_ = adapter_->startDataSearch(target_.connection, wanted, &error);
    status_->setBusy(search_.has_value());
    status_->setState(search_ ? design::StatusLine::State::Neutral
                              : design::StatusLine::State::Error);
    status_->setMessage(error);
    status_->setVisible(true);
    if (search_)
        pages_->button(int(Page::Matches))->setFocus();
    updateResults();
    updateActions();
}
void DataSearchDialog::cancel() {
    if (search_ && adapter_)
        adapter_->cancelExport(*search_);
}
void DataSearchDialog::reject() {
    cancel();
    DialogShell::reject();
}
void DataSearchDialog::openMatch() {
    const int row = matchTable_->currentIndex().row();
    const auto sql = matches_->sql(row);
    if (sql.isEmpty())
        return;
    hide();
    emit openRequested(
        target_.connection, sql,
        QStringLiteral("%1 · %2").arg(matches_->index(row, 0).data().toString(),
                                      matches_->index(row, RowColumn).data().toString()));
}
void DataSearchDialog::handleEvent(const BridgeEvent& event) {
    if (!search_ || *search_ != event.id || event.kind != "data_search")
        return;
    QList<DataSearchModel::Row> matches, gaps;
    for (const auto& match : event.search.matches)
        matches.append({{fromRust(match.table), fromRust(match.column), fromRust(match.value),
                         fromRust(match.row)},
                        fromRust(match.sql)});
    for (const auto& gap : event.search.gaps)
        gaps.append({{fromRust(gap.table), fromRust(gap.reason)}, {}});
    matches_->append(matches);
    gaps_->append(gaps);
    status_->setMessage(fromRust(event.search.text));
    if (!event.search.running)
        finish(event);
    updateResults();
}
void DataSearchDialog::finish(const BridgeEvent& event) {
    search_.reset();
    status_->setBusy(false);
    status_->setState(statusLineState(Tone(int(event.search.tone))));
    updateActions();
    if (isVisible())
        return;
    if (auto* toast = windowToast(this))
        toast->showToast(fromRust(event.search.title), fromRust(event.search.text),
                         event.search.tone == ToneDto::Error     ? ToastVariant::Danger
                         : event.search.tone == ToneDto::Success ? ToastVariant::Success
                                                                 : ToastVariant::Warning);
}
void DataSearchDialog::updateResults() {
    pages_->button(int(Page::Matches))->setText(tr("Matches (%L1)").arg(matches_->rowCount()));
    pages_->button(int(Page::Gaps))->setText(tr("Not searched (%L1)").arg(gaps_->rowCount()));
    const bool gaps = pages_->checkedId() == int(Page::Gaps);
    const auto* model = gaps ? gaps_ : matches_;
    if (model->rowCount() > 0) {
        results_->setCurrentWidget(gaps ? gapTable_ : matchTable_);
        return;
    }
    const auto text = !status_ || status_->isHidden() ? tr("Enter a text and start the search.")
                      : gaps                          ? tr("No table was left out.")
                      : search_                       ? tr("No matches yet.")
                                : tr("No matches in the tables that were searched.");
    design::showPanelState(placeholder_, design::PanelStateKind::Empty, text);
    results_->setCurrentWidget(placeholder_);
}
void DataSearchDialog::updateActions() {
    const bool idle = !search_;
    for (auto* field : QList<QWidget*>{text_, mode_, scope_, timeLimit_, includeViews_})
        field->setEnabled(idle);
    matchCase_->setEnabled(idle && mode_->currentData(UsesCaseRole).toBool());
    start_->setEnabled(idle);
    close_->setText(idle ? tr("Close") : tr("Cancel"));
    open_->setEnabled(matchTable_->selectionModel()->hasSelection());
}
}
