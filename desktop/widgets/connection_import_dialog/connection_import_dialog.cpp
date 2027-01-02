#include "widgets/connection_import_dialog/connection_import_dialog.h"
#include "bridge/request_token.h"
#include "design_system/button/button.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/field/field.h"
#include "design_system/field/path_row.h"
#include "design_system/metrics/metrics.h"
#include "design_system/status_line/status_line.h"
#include "design_system/switch/switch.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include <QCheckBox>
#include <QComboBox>
#include <QFileDialog>
#include <QFormLayout>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QStandardItemModel>
#include <QTableView>
#include <QVBoxLayout>

namespace choscordb {
namespace {
enum Column { Name, Type, Address, Folder, Status, ColumnCount };
constexpr int StatusWidth = 220;
}
ConnectionImportDialog::ConnectionImportDialog(EngineAdapter* adapter, QWidget* parent)
    : DialogShell(parent), adapter_(adapter), source_(new QComboBox(this)),
      path_(new QLineEdit(this)), filePassword_(new QLineEdit(this)),
      rows_(new QStandardItemModel(this)), table_(new QTableView(this)),
      passwords_(design::createSwitch(tr("Import saved passwords"), this)) {
    setObjectName("connectionImportDialog");
    setWindowTitle(tr("Import connections"));
    setAppModal();
    resize(design::dialogInitialSize(design::DialogSize::Results));
    auto* sections = createSections();
    sections->addHeader(windowTitle(), tr("Close import"), "connectionImportDismiss");
    buildSource(sections);
    buildReview(sections);
    buildFooter(sections);

    readTimer_.setSingleShot(true);
    readTimer_.setInterval(EngineAdapter::filterDelayMs());
    connect(&readTimer_, &QTimer::timeout, this, &ConnectionImportDialog::readFile);
    connect(source_, &QComboBox::currentIndexChanged, this, &ConnectionImportDialog::followSource);
    connect(path_, &QLineEdit::textChanged, this, [this] {
        const auto known = source_->findData(path_->text());
        const QSignalBlocker blocker(source_);
        source_->setCurrentIndex(known < 0 ? source_->count() - 1 : known);
        validation_->setError({});
        const QSignalBlocker passwordBlocker(filePassword_);
        filePassword_->clear();
        readTimer_.start();
    });
    connect(filePassword_, &QLineEdit::textChanged, &readTimer_, qOverload<>(&QTimer::start));
    connect(rows_, &QStandardItemModel::itemChanged, this, [this] {
        if (!changingAll_)
            updateActions();
    });
    followEngine();
    connect(this, &QDialog::finished, adapter_, &EngineAdapter::forgetConnectionImport);
    followSource();
    listToken_ = nextRequestToken();
    adapter_->listProfiles(listToken_);
}

void ConnectionImportDialog::followEngine() {
    connect(adapter_, &EngineAdapter::profilesReady, this,
            [this](quint64 token, const QList<SavedProfile>& profiles) {
                if (token != listToken_)
                    return;
                saved_ = profiles;
                listed_ = true;
                readFile();
                emit savedConnectionsListed();
            });
    connect(adapter_, &EngineAdapter::profilesImported, this,
            [this](quint64 token, const QStringList& profiles, const QStringList& folders) {
                if (token != importToken_)
                    return;
                emit imported(profiles, folders);
                accept();
            });
    connect(adapter_, &EngineAdapter::profileFailed, this,
            [this](quint64 token, const QString& error) {
                if (token != importToken_ && token != listToken_)
                    return;
                setBusy(false);
                listed_ = true;
                statusLine_->showError(error);
            });
}

void ConnectionImportDialog::buildSource(design::DialogSections* sections) {
    auto* body = sections->bodyLayout();
    const auto sources = EngineAdapter::connectionImportSources();
    auto* description = createDescription(
        sources.isEmpty() ? tr("ChoscorDB did not find TablePlus, DBeaver or DataGrip on this "
                               "computer. Choose a connection file from one of them.")
                          : tr("Choose the app to read. ChoscorDB does not change its files."),
        body->parentWidget());
    description->setObjectName("connectionImportDescription");
    description->setWordWrap(true);
    body->addWidget(description);
    for (const auto& source : sources)
        source_->addItem(source.title, source.path);
    source_->addItem(tr("Another file"), QString());
    source_->setObjectName("connectionImportSource");
    path_->setObjectName("connectionImportPath");
    auto* pathRow = new design::PathRow(path_, this);
    pathRow->browse()->setObjectName("connectionImportBrowse");
    connect(pathRow->browse(), &QPushButton::clicked, this, &ConnectionImportDialog::browse);
    validation_ = pathRow->validation();
    pathRow->reviewBeforeAccept([this] { reviewFile(); });
    filePassword_->setObjectName("connectionImportFilePassword");
    filePassword_->setEchoMode(QLineEdit::Password);
    filePassword_->setMaxLength(EngineAdapter::profileSecretMaxBytes());
    passwordValidation_ = new design::FieldValidation(filePassword_, this);
    sourceForm_ = sections->addForm();
    sections->addFormRow(sourceForm_, tr("App"), source_);
    sourceForm_->setRowVisible(source_, !sources.isEmpty());
    sections->addFormRow(sourceForm_, tr("File"), pathRow);
    sections->addFormRow(sourceForm_, tr("File password"), passwordValidation_);
    sourceForm_->setRowVisible(passwordValidation_, false);
    sourceFields_ = pathRow;
}

void ConnectionImportDialog::buildReview(design::DialogSections* sections) {
    auto* body = sections->bodyLayout();
    rows_->setColumnCount(ColumnCount);
    table_->setObjectName("connectionImportRows");
    table_->setAccessibleName(tr("Connections in the file"));
    table_->setModel(rows_);
    table_->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table_->setSelectionBehavior(QAbstractItemView::SelectRows);
    table_->setSelectionMode(QAbstractItemView::SingleSelection);
    table_->setTextElideMode(Qt::ElideMiddle);
    table_->verticalHeader()->hide();
    table_->horizontalHeader()->setResizeContentsPrecision(50);
    design::configureDataTable(*table_);
    table_->verticalHeader()->setMinimumSectionSize(table_->verticalHeader()->defaultSectionSize());
    connect(table_->horizontalHeader(), &QHeaderView::sectionResized, this,
            &ConnectionImportDialog::fitRows, Qt::QueuedConnection);
    body->addWidget(table_, 1);
    notes_ = createDescription(QString(), body->parentWidget());
    notes_->setObjectName("connectionImportNotes");
    notes_->setWordWrap(true);
    body->addWidget(notes_);
    passwords_->setObjectName("connectionImportPasswords");
    passwords_->setChecked(true);
    body->addWidget(passwords_);
    passwordHelp_ =
        createDescription(tr("ChoscorDB keeps passwords in the credential store of this computer."),
                          body->parentWidget());
    passwordHelp_->setWordWrap(true);
    body->addWidget(passwordHelp_);
    passwordNote_ = new design::Text(QString(), body->parentWidget());
    passwordNote_->setObjectName("connectionImportPasswordNote");
    passwordNote_->setWordWrap(true);
    body->addWidget(passwordNote_);
}

void ConnectionImportDialog::buildFooter(design::DialogSections* sections) {
    statusLine_ = sections->addStatusLine();
    statusLine_->setObjectName("connectionImportStatusLine");
    selectAll_ = sections->addAction(design::DialogActionRole::Utility, tr("Select all"));
    selectAll_->setObjectName("connectionImportSelectAll");
    cancel_ = sections->addAction(design::DialogActionRole::Dismiss, tr("Cancel"));
    cancel_->setObjectName("connectionImportCancel");
    import_ = sections->addAction(design::DialogActionRole::Primary, tr("Import"));
    import_->setObjectName("connectionImportStart");
    connect(selectAll_, &QPushButton::clicked, this,
            [this] { selectAll(selectedRows().isEmpty()); });
    connect(cancel_, &QPushButton::clicked, this, &QDialog::reject);
    connect(import_, &QPushButton::clicked, this, &ConnectionImportDialog::start);
}

void ConnectionImportDialog::followSource() {
    path_->setText(source_->currentData().toString());
    readFile();
}

void ConnectionImportDialog::browse() {
    const auto path = QFileDialog::getOpenFileName(
        this, tr("Choose a connection file"), path_->text(),
        tr("Connection files (*.plist *.json *.xml *.tableplusconnection);;All files (*)"));
    if (!path.isEmpty())
        path_->setText(path);
}

void ConnectionImportDialog::readFile() {
    readTimer_.stop();
    if (!listed_)
        return;
    showRows(path_->text().isEmpty()
                 ? ConnectionImport{}
                 : adapter_->readConnectionImport(path_->text(), filePassword_->text(), saved_));
}

void ConnectionImportDialog::reviewFile() {
    if (!listed_) {
        connect(this, &ConnectionImportDialog::savedConnectionsListed, this,
                &ConnectionImportDialog::reviewFile, Qt::SingleShotConnection);
        return;
    }
    readFile();
    if (rows_->rowCount() > 0)
        table_->setFocus();
}

void ConnectionImportDialog::showRows(const ConnectionImport& import) {
    rows_->clear();
    rows_->setHorizontalHeaderLabels(
        {tr("Name"), tr("Type"), tr("Address"), tr("Folder"), tr("Status")});
    for (const auto& row : import.rows) {
        QList<QStandardItem*> items;
        for (const auto& text : {row.name, row.driver, row.address, row.folder, row.status}) {
            auto* item = new QStandardItem(text);
            item->setToolTip(text);
            items.append(item);
        }
        if (row.available) {
            items.constFirst()->setCheckable(true);
            items.constFirst()->setCheckState(row.selected ? Qt::Checked : Qt::Unchecked);
        }
        rows_->appendRow(items);
    }
    sourceForm_->setRowVisible(passwordValidation_, import.locked);
    validation_->setError(import.locked ? QString() : import.error);
    passwordValidation_->setError(import.locked ? import.error : QString());
    passwordNote_->setText(import.passwordNote);
    passwordNote_->setVisible(!import.passwordNote.isEmpty());
    notes_->setText(import.notes);
    notes_->setVisible(!import.notes.isEmpty());
    passwords_->setVisible(import.hasPasswords);
    passwordHelp_->setVisible(import.hasPasswords);
    design::fitColumnsToContents(*table_);
    keepRoomForStatus();
    table_->horizontalHeader()->setSectionResizeMode(Status, QHeaderView::Stretch);
    fitRows();
    updateActions();
}

void ConnectionImportDialog::keepRoomForStatus() {
    int excess = StatusWidth - table_->viewport()->width();
    int widest = 0;
    for (int column = Name; column < Status; ++column) {
        excess += table_->columnWidth(column);
        widest = qMax(widest, table_->columnWidth(column));
    }
    while (excess > 0 && --widest > 0)
        for (int column = Name; column < Status; ++column)
            if (excess > 0 && table_->columnWidth(column) > widest) {
                table_->setColumnWidth(column, widest);
                --excess;
            }
}

void ConnectionImportDialog::fitRows() {
    const int single = table_->verticalHeader()->defaultSectionSize();
    const int checkbox = design::dimension(design::Dimension::Checkbox);
    const QFontMetrics metrics(table_->font());
    // perf-ok: the engine refuses a file with more than 1000 connections
    for (int row = 0; row < rows_->rowCount(); ++row) {
        int text = 0;
        for (const int column : {Name, Folder, Status}) {
            const int taken =
                design::spacing(design::Spacing::Six) +
                (column == Name ? checkbox + design::spacing(design::Spacing::Two) : 0);
            const QRect space(0, 0, table_->columnWidth(column) - taken, QWIDGETSIZE_MAX);
            text =
                qMax(text,
                     metrics.boundingRect(space, Qt::TextWordWrap, rows_->item(row, column)->text())
                         .height());
        }
        table_->setRowHeight(row,
                             text <= metrics.height()
                                 ? single
                                 : qMax(single, text + 4 * design::spacing(design::Spacing::Two)));
    }
}

QList<quint32> ConnectionImportDialog::selectedRows() const {
    QList<quint32> selected;
    for (int row = 0; row < rows_->rowCount(); ++row)
        if (rows_->item(row, Name)->checkState() == Qt::Checked)
            selected.append(quint32(row));
    return selected;
}

void ConnectionImportDialog::selectAll(bool selected) {
    changingAll_ = true;
    for (int row = 0; row < rows_->rowCount(); ++row)
        if (auto* item = rows_->item(row, Name); item->isCheckable())
            item->setCheckState(selected ? Qt::Checked : Qt::Unchecked);
    changingAll_ = false;
    updateActions();
}

void ConnectionImportDialog::updateActions() {
    const auto count = int(selectedRows().size());
    const bool busy = importToken_ != 0;
    import_->setText(
        count == 0 ? tr("Import")
                   : tr("Import %1").arg(EngineAdapter::counted(quint64(count), tr("connection"))));
    import_->setEnabled(count > 0 && !busy);
    selectAll_->setText(count == 0 ? tr("Select all") : tr("Select none"));
    selectAll_->setEnabled(rows_->rowCount() > 0 && !busy);
    for (QWidget* field :
         QList<QWidget*>{source_, sourceFields_, filePassword_, table_, passwords_})
        field->setEnabled(!busy);
}

void ConnectionImportDialog::setBusy(bool busy) {
    importToken_ = busy ? nextRequestToken() : 0;
    updateActions();
}

void ConnectionImportDialog::start() {
    const auto rows = selectedRows();
    if (rows.isEmpty() || importToken_ != 0)
        return;
    setBusy(true);
    statusLine_->showProgress(tr("Importing the connections…"));
    adapter_->importConnections(rows, passwords_->isChecked(), importToken_);
}
}
