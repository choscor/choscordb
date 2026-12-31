#include "tools/preview/preview_window.h"
#include "design_system/button/button.h"
#include "design_system/button_group/button_group.h"
#include "design_system/column_row/column_row.h"
#include "design_system/confirmation_dialog/confirmation_dialog.h"
#include "design_system/dialog_sections/dialog_sections.h"
#include "design_system/dialog_shell/dialog_shell.h"
#include "design_system/dock/dock_style.h"
#include "design_system/field/field.h"
#include "design_system/history_row/history_row.h"
#include "design_system/icons.h"
#include "design_system/json_text_view/json_text_view.h"
#include "design_system/kbd/key_hints.h"
#include "design_system/menu/menu.h"
#include "design_system/metrics/metrics.h"
#include "design_system/modal_panel/modal_panel.h"
#include "design_system/navigation_profile_row/navigation_profile_row.h"
#include "design_system/quick_search/quick_search_dialog.h"
#include "design_system/right_sheet/right_sheet.h"
#include "design_system/table/table_style.h"
#include "design_system/tabs/segmented_control.h"
#include "design_system/text/text.h"
#include "design_system/text_area/text_area_style.h"
#include "design_system/theme_manager.h"
#include "design_system/toast_region/toast_region.h"
#include "design_system/tree/navigation_tree_view.h"
#include "tools/preview/preview_dialogs.h"
#include "tools/preview/preview_standard.h"
#include <QApplication>
#include <QCheckBox>
#include <QClipboard>
#include <QComboBox>
#include <QDialogButtonBox>
#include <QDockWidget>
#include <QDoubleSpinBox>
#include <QEvent>
#include <QEventLoop>
#include <QFileDialog>
#include <QFormLayout>
#include <QFrame>
#include <QGridLayout>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QHelpEvent>
#include <QImage>
#include <QKeySequenceEdit>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMainWindow>
#include <QMenu>
#include <QPainter>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QRadioButton>
#include <QScopeGuard>
#include <QScrollArea>
#include <QSignalBlocker>
#include <QSpinBox>
#include <QSplitter>
#include <QStandardItemModel>
#include <QSysInfo>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTableWidget>
#include <QTextEdit>
#include <QToolBar>
#include <QToolButton>
#include <QToolTip>
#include <QTreeView>
#include <QVBoxLayout>

namespace choscordb::design {
void applySpecimenTheme(QWidget& host);
namespace {
using preview_detail::applyHostTheme;
using preview_detail::populateDialogSections;
struct Specimen {
    QString section;
    QString id;
    QString title;
    QString source;
};
QList<Specimen> foundationSpecimens() {
    return {
        {"Tokens", "tokens", "Semantic colors and geometry",
         "desktop/design_system/tokens/tokens.cpp"},
        {"Typography", "typography", "Type roles and Unicode",
         "desktop/design_system/text/text.cpp"},
        {"Icons", "icons", "Phosphor names, sizes and alignment",
         "desktop/design_system/icons.cpp"},
    };
}
QList<Specimen> controlSpecimens() {
    return {
        {"Components", "buttons", "Buttons: variants, sizes and states",
         "desktop/design_system/button/button.cpp"},
        {"Components", "tool-buttons", "Tool buttons and dropdowns",
         "desktop/design_system/tool_button/tool_button_style.cpp"},
        {"Components", "button-groups", "Button groups",
         "desktop/design_system/button_group/button_group.cpp"},
        {"Components", "fields", "Text and password fields",
         "desktop/design_system/field/field_style.cpp"},
        {"Components", "numeric-fields", "Numeric fields",
         "desktop/design_system/spin_box/spin_box_style.cpp"},
        {"Components", "textareas", "Text areas and diagnostics",
         "desktop/design_system/text_area/text_area_style.cpp"},
        {"Components", "selects", "Selects and fitted popup rows",
         "desktop/design_system/select/select_popup.cpp"},
        {"Components", "checks-toggles", "Checks and toggles",
         "desktop/design_system/checkbox/checkbox_indicator.cpp"},
        {"Components", "switches", "Switches", "desktop/design_system/switch/switch_indicator.cpp"},
        {"Components", "shortcuts", "Shortcut entry",
         "desktop/design_system/field/field_style.cpp"},
        {"Components", "interaction-states", "Hover, pressed, selected and focus states",
         "desktop/design_system/item_view/item_view_state_style_sheet.qss"},
        {"Components", "lists-navigation", "Lists and navigation",
         "desktop/design_system/tree/tree_style.cpp"},
        {"Components", "column-row", "Columns with types",
         "desktop/design_system/column_row/column_row.cpp"},
        {"Components", "meter-cell", "Shares of a total in a table",
         "desktop/design_system/meter_cell/meter_cell.cpp"},
        {"Components", "navigation-profile-row", "Selected and unselected saved connections",
         "desktop/design_system/navigation_profile_row/navigation_profile_row.cpp"},
        {"Components", "recent-history-row", "Recent query history rows",
         "desktop/design_system/history_row/history_row.cpp"},
    };
}
QList<Specimen> containerSpecimens() {
    return {
        {"Components", "dock", "Dock panel", "desktop/design_system/dock/dock_style.cpp"},
        {"Components", "tabs", "Compact document tabs with close and overflow",
         "desktop/design_system/tabs/tabs_style.cpp"},
        {"Components", "toolbar", "Workspace toolbar",
         "desktop/design_system/toolbar/toolbar_style.cpp"},
        {"Components", "scrolling", "Scroll areas and scrollbars",
         "desktop/design_system/scrollbar/scrollbar_style.cpp"},
        {"Components", "separators-splitters", "Separators and splitters",
         "desktop/design_system/splitter/splitter_style.cpp"},
        {"Components", "tables", "Table headers, cells and selection",
         "desktop/design_system/table/table_style.cpp"},
        {"Components", "tooltip-popover", "Tooltips and popovers",
         "desktop/design_system/tooltip/tooltip.cpp"},
        {"Components", "dialog-sections", "Dialog header, body and footer",
         "desktop/design_system/dialog_sections/dialog_sections.cpp"},
        {"Components", "dialogs", "Modal dialog",
         "desktop/design_system/modal_panel/modal_panel.cpp"},
        {"Components", "right-sheet", "Right sheet",
         "desktop/design_system/right_sheet/right_sheet.cpp"},
        {"Components", "quick-search", "Quick search overlay",
         "desktop/design_system/quick_search/quick_search_dialog.cpp"},
        {"Components", "status-line", "Workspace status line with loading indicator",
         "desktop/design_system/status_line/status_line.cpp"},
        {"Components", "panel-state", "Empty, no-match and failed panel states",
         "desktop/design_system/panel_state/panel_state.cpp"},
        {"Components", "nonmodal", "Nonmodal content",
         "desktop/design_system/dialog_shell/dialog_shell.cpp"},
        {"Components", "confirmations", "Destructive confirmations",
         "desktop/design_system/confirmation_dialog/confirmation_dialog.cpp"},
        {"Components", "menus", "Menus and submenus", "desktop/design_system/menu/menu.cpp"},
        {"Components", "feedback", "Badges, toasts, pinned failures, and dismiss buttons",
         "desktop/design_system/toast_region/toast_region.cpp"},
    };
}
QList<Specimen> specimens() {
    return foundationSpecimens() + controlSpecimens() + containerSpecimens();
}
class StateButton final : public Button {
  public:
    using Button::Button;
    QStyle::State forcedState;

  protected:
    QStyle::State visualState() const override { return Button::visualState() | forcedState; }
};
class IconDisplay final : public QLabel {
  public:
    IconDisplay(Icon role, int size, bool dimmed, QWidget* parent)
        : QLabel(parent), role_(role), size_(size), dimmed_(dimmed) {
        setMinimumSize(size, size);
    }
    QSize sizeHint() const override { return {size_, size_}; }
    QSize minimumSizeHint() const override { return sizeHint(); }

  protected:
    void paintEvent(QPaintEvent*) override {
        const auto colors = resolvedThemeForWidget(*this).colors;
        const auto color = dimmed_ ? colors.textInactive : colors.textDefault;
        if (icon_.isNull() || color_ != color) {
            icon_ = themedIcon(role_, color, size_);
            color_ = color;
        }
        QPainter painter(this);
        icon_.paint(&painter, QRect(0, (height() - size_) / 2, size_, size_));
    }

  private:
    Icon role_;
    int size_;
    bool dimmed_;
    QIcon icon_;
    QColor color_;
};
void populateIcons(QWidget* host, QVBoxLayout* layout) {
    auto* grid = new QGridLayout;
    int row = 0;
    QStringList shown;
    for (const auto& entry : iconCatalog()) {
        if (shown.contains(entry.name))
            continue;
        shown.append(entry.name);
        auto* name = new QLabel(entry.name, host);
        name->setTextInteractionFlags(Qt::TextSelectableByMouse);
        name->setToolTip(entry.source);
        grid->addWidget(name, row, 0);
        int column = 1;
        for (int size : {dimension(Dimension::IconSmall), dimension(Dimension::Icon)}) {
            auto* icon = new IconDisplay(entry.role, size, false, host);
            icon->setObjectName(QString("icon-%1-%2").arg(entry.name).arg(size));
            icon->setAccessibleName(QString("%1 · %2 pixels").arg(entry.name).arg(size));
            grid->addWidget(icon, row, column++);
        }
        auto* disabled = new IconDisplay(entry.role, dimension(Dimension::Icon), true, host);
        grid->addWidget(disabled, row++, column);
    }
    layout->addWidget(new QLabel(QString("Phosphor name · %1 / %2 logical pixels · disabled")
                                     .arg(dimension(Dimension::IconSmall))
                                     .arg(dimension(Dimension::Icon)),
                                 host));
    layout->addLayout(grid);
    layout->addStretch();
}
void populateTypography(QWidget* host, QVBoxLayout* layout) {
    QList<std::pair<TextStyle, FontDesign>> specimens;
    for (int style = 0; style <= static_cast<int>(TextStyle::Caption); ++style)
        specimens.append({static_cast<TextStyle>(style), FontDesign::Default});
    specimens.append({TextStyle::Body, FontDesign::Monospaced});
    specimens.append({TextStyle::Callout, FontDesign::Monospaced});
    for (const auto& [style, design] : specimens) {
        const auto spec = typographySpec(style, design);
        auto* text = new Text("ChoscorDB · Truy vấn dữ liệu · 日本語 · Ελληνικά · 🙂", host);
        text->setTextStyle(style, design);
        text->setWordWrap(true);
        layout->addWidget(text);
        layout->addWidget(new QLabel(QString("%1 · %2 px / %3 px line height · weight %4")
                                         .arg(spec.family)
                                         .arg(spec.pixelSize)
                                         .arg(spec.lineHeight)
                                         .arg(spec.weight),
                                     host));
    }
    for (const auto weight : {QFont::Normal, QFont::Medium, QFont::DemiBold, QFont::Bold}) {
        auto* weighted = new Text(
            QString("Platform weight %1 · Regular / Medium / Semibold / Bold").arg(weight), host);
        weighted->setWeight(weight);
        layout->addWidget(weighted);
    }
    auto* lineHeight =
        new Text("First body line\nSecond body line at the shared baseline interval", host);
    lineHeight->setWordWrap(true);
    layout->addWidget(lineHeight);
    auto* constrained = new Text("Long descriptions wrap within a constrained width. Unicode "
                                 "fallback follows the operating system for unsupported glyphs.",
                                 host);
    constrained->setWordWrap(true);
    constrained->setMaximumWidth(dimension(Dimension::MenuWidth));
    layout->addWidget(constrained);
    auto* sectionLabel = new Text("Schema & objects", host);
    sectionLabel->setObjectName("previewSectionLabel");
    sectionLabel->setSectionLabel();
    layout->addWidget(sectionLabel);
    auto* keyboardHint = new KeyHints({{"Ctrl / ⌘ + Enter", "Run"}}, host);
    keyboardHint->setObjectName("previewKeyHints");
    layout->addWidget(keyboardHint);
    layout->addStretch();
}
void populateRightSheet(QWidget* host, QVBoxLayout* layout) {
    auto* description = new Text("Open a reusable right sheet with synthetic details.", host);
    description->setWordWrap(true);
    layout->addWidget(description);
    auto* open = new Button("Open right sheet", host);
    open->setObjectName("previewOpenRightSheet");
    layout->addWidget(open);
    auto* sheet = new RightSheet(host);
    sheet->setObjectName("previewRightSheet");
    applyHostTheme(*sheet, *host);
    sheet->setTitle("Example details");
    auto* body = new JsonTextView(sheet);
    body->setObjectName("previewRightSheetContent");
    body->setAccessibleName("Example details");
    body->setPlainText(
        "{\n  \"key\": \"value\",\n  \"count\": 42,\n  \"active\": true,\n  \"missing\": null\n}");
    sheet->setBody(body);
    auto* done = sheet->sections()->addAction(DialogActionRole::Primary, "Done");
    done->setObjectName("previewRightSheetDone");
    QObject::connect(done, &QPushButton::clicked, sheet, &QDialog::accept);
    open->setProperty("previewSurface", QVariant::fromValue<QObject*>(sheet));
    QObject::connect(open, &QPushButton::clicked, sheet, &QDialog::open);
    layout->addStretch();
}

void populateQuickSearch(QWidget* host, QVBoxLayout* layout) {
    layout->addWidget(new Text("A compact switcher for destinations and SQL matches.", host));
    auto* open = new Button("Open quick search", host);
    open->setObjectName("previewOpenQuickSearch");
    layout->addWidget(open);
    auto* dialog = new QuickSearchDialog(host);
    dialog->setObjectName("previewQuickSearchDialog");
    applyHostTheme(*dialog, *host);
    open->setProperty("previewSurface", QVariant::fromValue<QObject*>(dialog));
    QObject::connect(dialog, &QuickSearchDialog::queryChanged, dialog, [dialog](const QString&) {
        dialog->setResults(
            {{"Screen", "Query", "Open the SQL workspace", "screen:query", Icon::Square},
             {"Tab", "Untitled query 1", "Workspace tab 1", "tab:query-1", Icon::File},
             {"Object", "customers", "Example Postgres · public · table", "object:customers",
              Icon::Table},
             {"SQL text", "SELECT * FROM customers", "Query 1 · line 4", "sql:query-1:4",
              Icon::Code}});
        dialog->setStatus("4 destinations");
    });
    QObject::connect(open, &QPushButton::clicked, dialog, &QuickSearchDialog::openSearch);
    layout->addStretch();
}

void populateDialog(QWidget* host, QVBoxLayout* layout, bool modeless, bool destructive) {
    layout->addWidget(new QLabel("Overlays stay inside this window. Check Tab/Shift+Tab, Escape, "
                                 "backdrop and focus restoration.",
                                 host));
    auto* open = new Button(modeless ? "Open nonmodal window" : "Open modal panel", host);
    open->setObjectName("previewOpenDialog");
    layout->addWidget(open);
    auto* status = new QLabel("No action taken.", host);
    layout->addWidget(status);
    if (destructive) {
        status->setObjectName("previewConfirmationStatus");
        auto* confirmation = new choscordb::ConfirmationDialog(
            QMessageBox::Warning, "Delete synthetic record?",
            "This preview records your choice only. No data is changed.", QMessageBox::Cancel,
            host);
        confirmation->setObjectName("previewActualDialog");
        open->setProperty("previewSurface", QVariant::fromValue<QObject*>(confirmation));
        applyHostTheme(*confirmation, *host);
        auto* affirmative = confirmation->addActionButton(
            "Delete", choscordb::ConfirmationDialog::Consequence::Destructive);
        confirmation->setEscapeButton(QMessageBox::Cancel);
        QObject::connect(confirmation, &QDialog::finished, status,
                         [status, confirmation, affirmative](int) {
                             status->setText(confirmation->clickedButton() == affirmative
                                                 ? "Synthetic action accepted."
                                                 : "Cancelled.");
                         });
        QObject::connect(open, &QPushButton::clicked, confirmation,
                         [confirmation] { confirmation->open(); });
        return;
    }
    QDialog* dialog = nullptr;
    DialogSections* sections = nullptr;
    if (modeless) {
        auto* shell = new choscordb::DialogShell(host);
        sections = shell->createSections();
        dialog = shell;
    } else {
        auto* modal = new ModalDialog(host);
        sections = modal->createSections();
        dialog = modal;
    }
    dialog->setAttribute(Qt::WA_WindowPropagation);
    applyHostTheme(*dialog, *host);
    dialog->setObjectName("previewActualDialog");
    open->setProperty("previewSurface", QVariant::fromValue<QObject*>(dialog));
    dialog->setWindowTitle("Synthetic component preview");
    auto* heading = new Text("Panel details", sections);
    heading->setTextStyle(TextStyle::Headline);
    sections->headerLayout()->addWidget(heading);
    auto* dismiss = sections->addDismissButton("Close panel");
    dismiss->setObjectName("previewDialogDismiss");
    QObject::connect(dismiss, &QPushButton::clicked, dialog, &QDialog::reject);
    auto* content = sections->bodyLayout();
    content->setSpacing(spacing(Spacing::Two));
    auto* description = new Text("A reusable panel with a real keyboard focus boundary.", sections);
    description->setObjectName("previewDialogDescription");
    description->setWordWrap(true);
    content->addWidget(description);
    auto* input = new QLineEdit(sections);
    input->setPlaceholderText("Synthetic label");
    input->setAccessibleName("Synthetic label");
    content->addWidget(input);
    auto* cancel = sections->addAction(DialogActionRole::Dismiss, "Cancel");
    auto* confirm = sections->addAction(DialogActionRole::Primary, "Save");
    QObject::connect(cancel, &QPushButton::clicked, dialog, &QDialog::reject);
    QObject::connect(confirm, &QPushButton::clicked, dialog, &QDialog::accept);
    QObject::connect(dialog, &QDialog::finished, status, [status](int result) {
        status->setText(result == QDialog::Accepted ? "Synthetic action accepted." : "Cancelled.");
    });
    QObject::connect(open, &QPushButton::clicked, dialog, [dialog, modeless] {
        if (modeless)
            dialog->show();
        else
            dialog->open();
    });
    layout->addStretch();
}
void populateMenu(QWidget* host, QVBoxLayout* layout) {
    layout->addWidget(new QLabel("Right-click this specimen to open a menu at the pointer.", host));
    auto* open = new Button("Open menu", host);
    open->setObjectName("previewOpenMenu");
    auto* menu = new QMenu(host);
    menu->setObjectName("previewActualMenu");
    host->setContextMenuPolicy(Qt::CustomContextMenu);
    QObject::connect(
        host, &QWidget::customContextMenuRequested, menu,
        [host, menu](const QPoint& point) { popupContextMenu(*menu, host->mapToGlobal(point)); });
    open->setProperty("previewSurface", QVariant::fromValue<QObject*>(menu));
    menu->addAction(themedIcon(Icon::Run, resolvedThemeForWidget(*host).colors.textDefault,
                               dimension(Dimension::Icon)),
                    "Primary action")
        ->setShortcut(QKeySequence("Ctrl+Return"));
    auto* toggle = menu->addAction("Wrap text");
    toggle->setCheckable(true);
    toggle->setChecked(true);
    menu->addAction("Unavailable action")->setEnabled(false);
    menu->addSeparator();
    menu->addMenu("Export format")
        ->addActions({new QAction("CSV", menu), new QAction("JSON", menu)});
    auto* status = new QLabel("No menu action selected.", host);
    QObject::connect(menu, &QMenu::triggered, status,
                     [status](QAction* action) { status->setText(action->text()); });
    QObject::connect(open, &QPushButton::clicked, menu,
                     [open, menu] { menu->popup(open->mapToGlobal(QPoint(0, open->height()))); });
    layout->addWidget(open);
    layout->addWidget(status);
    layout->addStretch();
}
class PasswordLineEdit final : public QLineEdit {
  public:
    using QLineEdit::QLineEdit;

    void centerTrailingAction() {
        if (auto* button = findChild<QToolButton*>())
            button->move(button->x(), (height() - button->height()) / 2);
    }

  protected:
    void resizeEvent(QResizeEvent* event) override {
        QLineEdit::resizeEvent(event);
        centerTrailingAction();
    }
};

void populateFields(QWidget* host, QVBoxLayout* layout) {
    auto* form = new QFormLayout;
    const QStringList states{"editable", "password", "selected", "disabled",
                             "readonly", "invalid",  "small"};
    for (const auto& state : states) {
        QLineEdit* field = state == "password" ? new PasswordLineEdit(host) : new QLineEdit(host);
        field->setObjectName("field-" + state);
        field->setAccessibleName(state + " input");
        field->setPlaceholderText("warehouse_01");
        if (state == "password") {
            field->setEchoMode(QLineEdit::Password);
            field->setText("synthetic-password");
            const auto iconColor = resolvedThemeForWidget(*host).colors.textDefault;
            auto* toggle =
                field->addAction(themedIcon(Icon::Eye, iconColor, dimension(Dimension::Icon)),
                                 QLineEdit::TrailingPosition);
            toggle->setObjectName("field-password-toggle");
            toggle->setText("Show password");
            static_cast<PasswordLineEdit*>(field)->centerTrailingAction();
            QObject::connect(toggle, &QAction::triggered, field, [field, toggle, iconColor] {
                const bool show = field->echoMode() == QLineEdit::Password;
                field->setEchoMode(show ? QLineEdit::Normal : QLineEdit::Password);
                toggle->setIcon(themedIcon(show ? Icon::EyeSlash : Icon::Eye, iconColor,
                                           dimension(Dimension::Icon)));
                toggle->setText(show ? "Hide password" : "Show password");
            });
        }
        if (state == "selected") {
            field->setText("Selected text · Việt Nam");
            field->selectAll();
        }
        if (state == "small")
            setFieldSize(*field, FieldSize::Small);
        if (state == "disabled")
            field->setEnabled(false);
        if (state == "readonly") {
            field->setText("Read-only value");
            field->setReadOnly(true);
        }
        if (state == "invalid") {
            auto* validated = new FieldValidation(field, host);
            validated->setObjectName("field-validation");
            validated->setError("A value is required.");
            form->addRow(state, validated);
        } else {
            form->addRow(state, field);
        }
    }
    auto* smallSelect = new QComboBox(host);
    smallSelect->setObjectName("select-small");
    smallSelect->setAccessibleName("Small select");
    smallSelect->addItems({"Current", "As of…"});
    setFieldSize(*smallSelect, FieldSize::Small);
    form->addRow("small select", smallSelect);
    layout->addLayout(form);
    layout->addStretch();
}
void populateButtons(QWidget* host, QVBoxLayout* layout) {
    auto* navigator = new QWidget(host);
    navigator->setObjectName("navigatorBody");
    navigator->setProperty("designSurface", "sidebar");
    navigator->setAttribute(Qt::WA_StyledBackground);
    auto* navigatorLayout = new QVBoxLayout(navigator);
    auto* sidebarTabs = new SegmentedControl(navigator);
    sidebarTabs->setObjectName("previewSidebarTabs");
    auto* sidebarTab = new Button({}, sidebarTabs);
    sidebarTab->setObjectName("previewSidebarTab");
    sidebarTab->setAccessibleName("Connections");
    sidebarTab->setDesignIcon(Icon::Database);
    sidebarTab->setToolTip("Tab to show keyboard focus; switching windows preserves focus style.");
    sidebarTabs->addSegment(sidebarTab);
    auto* savedTab = new Button({}, sidebarTabs);
    savedTab->setAccessibleName("Saved queries");
    savedTab->setDesignIcon(Icon::File);
    sidebarTabs->addSegment(savedTab);
    sidebarTab->setChecked(true);
    navigatorLayout->addWidget(sidebarTabs);
    auto* profiles = new QListWidget(navigator);
    profiles->setObjectName("savedConnections");
    profiles->setProperty("designSurface", "sidebar");
    profiles->setItemDelegate(new NavigationProfileDelegate(profiles));
    auto* profile = new QListWidgetItem("Example Postgres", profiles);
    profile->setData(NavigationProfileDelegate::DriverRole, "postgres");
    profiles->setCurrentItem(profile);
    profiles->setFixedHeight(dimension(Dimension::Row) + 2 * spacing(Spacing::Two));
    navigatorLayout->addWidget(profiles);
    layout->addWidget(navigator);

    const QList<QPair<QString, ButtonVariant>> variants = {
        {"default", ButtonVariant::Default},         {"secondary", ButtonVariant::Secondary},
        {"outline", ButtonVariant::Outline},         {"ghost", ButtonVariant::Ghost},
        {"destructive", ButtonVariant::Destructive}, {"link", ButtonVariant::Link}};
    const QStringList states{"normal", "hover", "pressed", "focus", "disabled", "loading"};
    auto* referenceActions = new QHBoxLayout;
    auto* save = new Button("Save", host);
    save->setObjectName("previewReferenceSave");
    save->setVariant(ButtonVariant::Outline);
    save->setButtonSize(ButtonSize::Small);
    auto* run = new Button("Run", host);
    run->setObjectName("previewReferenceRun");
    run->setDesignIcon(Icon::Run);
    run->setButtonSize(ButtonSize::Small);
    referenceActions->addStretch();
    referenceActions->addWidget(save);
    referenceActions->addWidget(run);
    layout->addLayout(referenceActions);
    auto* grid = new QGridLayout;
    for (int row = 0; row < states.size(); ++row) {
        grid->addWidget(new QLabel(states[row], host), row * 3, 0, 1, 3);
        for (int column = 0; column < variants.size(); ++column) {
            const auto& variant = variants[column];
            auto* button = new StateButton(variant.first, host);
            button->setObjectName("button-" + states[row] + "-" + variant.first);
            button->setAccessibleName(states[row] + " " + variant.first);
            button->setVariant(variant.second);
            button->setButtonSize(ButtonSize::Default);
            if (states[row] == "hover")
                button->forcedState = QStyle::State_MouseOver;
            if (states[row] == "focus")
                button->forcedState = QStyle::State_HasFocus;
            if (states[row] == "pressed")
                button->setDown(true);
            if (states[row] == "disabled")
                button->setEnabled(false);
            if (states[row] == "loading")
                button->setLoading(true);
            grid->addWidget(button, row * 3 + 1 + column / 3, column % 3);
        }
    }
    layout->addLayout(grid);
    layout->addWidget(new QLabel("Reference text and icon sizes", host));
    const QList<QPair<QString, ButtonSize>> sizes = {
        {"xs", ButtonSize::ExtraSmall},     {"sm", ButtonSize::Small},
        {"default", ButtonSize::Default},   {"icon-xs", ButtonSize::IconExtraSmall},
        {"icon-sm", ButtonSize::IconSmall}, {"icon", ButtonSize::Icon}};
    auto* sizeGrid = new QGridLayout;
    for (int i = 0; i < sizes.size(); ++i) {
        const auto& size = sizes[i];
        auto* button = new Button(size.first.startsWith("icon") ? QString{} : size.first, host);
        button->setObjectName("button-size-" + size.first);
        button->setAccessibleName("Add · " + size.first);
        button->setCustomIcon(themedIcon(Icon::Add, resolvedThemeForWidget(*host).colors.white,
                                         dimension(Dimension::Icon)));
        button->setButtonSize(size.second);
        sizeGrid->addWidget(button, i / 3, i % 3);
    }
    layout->addLayout(sizeGrid);
    auto* longLabel = new Button("Truy vấn dữ liệu · 日本語 · Long constrained label", host);
    longLabel->setVariant(ButtonVariant::Outline);
    longLabel->setMaximumWidth(dimension(Dimension::MenuWidth));
    layout->addWidget(longLabel);
    layout->addStretch();
}
void populateTokens(QWidget* host, QVBoxLayout* layout, ResolvedAppearance appearance) {
    auto* table = new QTableWidget(host);
    table->setObjectName("previewTokens");
    table->setColumnCount(3);
    table->setHorizontalHeaderLabels({"Token", "Value", "Source"});
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    const auto tokens = designTokens(appearance);
    table->setRowCount(static_cast<int>(tokens.size()));
    for (int row = 0; row < tokens.size(); ++row) {
        const auto& token = tokens[row];
        table->setItem(row, 0, new QTableWidgetItem(token.name));
        auto* value = new QTableWidgetItem(token.value);
        value->setToolTip(token.value);
        const QColor color(token.value);
        if (color.isValid()) {
            value->setData(Qt::DecorationRole, color);
        }
        table->setItem(row, 1, value);
        auto* source = new QTableWidgetItem(token.source);
        source->setToolTip(token.source);
        table->setItem(row, 2, source);
    }
    table->setTextElideMode(Qt::ElideMiddle);
    table->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
    table->horizontalHeader()->setSectionResizeMode(1, QHeaderView::Stretch);
    table->horizontalHeader()->setSectionResizeMode(2, QHeaderView::Stretch);
    table->setCurrentCell(0, 0);
    layout->addWidget(table, 1);
    auto* copy = new Button(QObject::tr("Copy selected token and source"), host);
    copy->setObjectName("previewCopyToken");
    copy->setVariant(ButtonVariant::Outline);
    QObject::connect(copy, &QPushButton::clicked, table, [table] {
        const int row = table->currentRow();
        if (row >= 0) {
            QApplication::clipboard()->setText(table->item(row, 0)->text() + " = " +
                                               table->item(row, 1)->text() + "\n" +
                                               table->item(row, 2)->text());
        }
    });
    layout->addWidget(copy);
}
}
PreviewWindow::PreviewWindow(QWidget* parent) : QMainWindow(parent) {
    auto* chrome = new ThemeManager(this);
    chrome->setMode(ThemeMode::Light);
    chrome->applyTo(*this);
    setWindowTitle(tr("ChoscorDB · Design system preview"));
    auto* body = new QWidget(this);
    auto* root = new QHBoxLayout(body);
    auto* controls = new QWidget(body);
    controls->setFixedWidth(dimension(Dimension::MenuWidth));
    auto* layout = new QVBoxLayout(controls);
    layout->setContentsMargins(0, 0, 0, 0);
    root->addWidget(controls);
    search_ = new QLineEdit(body);
    search_->setObjectName("previewSearch");
    search_->setPlaceholderText(tr("Search specimens…"));
    search_->setAccessibleName(tr("Search specimens"));
    layout->addWidget(search_);
    navigation_ = new QListWidget(body);
    navigation_->setObjectName("previewNavigation");
    navigation_->addItems({"Tokens", "Typography", "Icons", "Components"});
    navigation_->setMaximumHeight(6 * dimension(Dimension::Row));
    layout->addWidget(navigation_);
    specimen_ = new QComboBox(body);
    specimen_->setObjectName("previewSpecimen");
    specimen_->setAccessibleName(tr("Specimen"));
    layout->addWidget(specimen_);
    source_ = new QLabel(body);
    source_->setObjectName("previewSource");
    source_->setWordWrap(true);
    source_->setTextInteractionFlags(Qt::TextSelectableByMouse | Qt::TextSelectableByKeyboard);
    layout->addWidget(source_);
    auto* copySource = new Button(tr("Copy source location"), body);
    copySource->setObjectName("previewCopySource");
    copySource->setVariant(ButtonVariant::Outline);
    connect(copySource, &QPushButton::clicked, this,
            [this] { QApplication::clipboard()->setText(source_->text()); });
    layout->addWidget(copySource);
    comparison_ = new QWidget(body);
    auto* panes = new QHBoxLayout(comparison_);
    panes->setContentsMargins(0, 0, 0, 0);
    panes->setSpacing(0);
    light_ = new QWidget(comparison_);
    light_->setObjectName("previewLight");
    dark_ = new QWidget(comparison_);
    dark_->setObjectName("previewDark");
    for (auto* host : {light_, dark_}) {
        host->setAutoFillBackground(true);
        auto* theme = new ThemeManager(host);
        theme->setMode(host == light_ ? ThemeMode::Light : ThemeMode::Dark);
        theme->setReducedMotion(true);
        theme->applyTo(*host);
        host->setFont(resolveTypography(TextStyle::Body));
        (void)new QVBoxLayout(host);
        panes->addWidget(host);
    }
    root->addWidget(comparison_, 1);
    layout->addStretch();
    status_ = new QLabel(body);
    status_->setObjectName("previewExportStatus");
    status_->setTextFormat(Qt::PlainText);
    status_->setWordWrap(true);
    layout->addWidget(status_);
    auto* exportButton = new Button(tr("Export comparison…"), body);
    exportButton->setObjectName("previewExport");
    exportButton->setVariant(ButtonVariant::Outline);
    layout->addWidget(exportButton);
    connect(exportButton, &QPushButton::clicked, this, [this] {
        const auto path = QFileDialog::getSaveFileName(this, tr("Export comparison"), {},
                                                       tr("PNG image (*.png)"));
        if (!path.isEmpty()) {
            (void)exportCapture(path);
        }
    });
    connect(specimen_, &QComboBox::currentIndexChanged, this, [this] { rebuildSpecimens(); });
    connect(navigation_, &QListWidget::currentTextChanged, this, [this](const QString& section) {
        const QSignalBlocker blocker(specimen_);
        specimen_->clear();
        for (const auto& entry : specimens()) {
            if (entry.section == section) {
                specimen_->addItem(entry.title, entry.id);
            }
        }
        rebuildSpecimens();
    });
    navigation_->setCurrentRow(0);
    resize(1280, 900); // ui-ok: the gallery window matches the 1280x900 capture baseline
    setCentralWidget(body);
    connect(search_, &QLineEdit::textChanged, this, [this](const QString& query) {
        for (int i = 0; i < navigation_->count(); ++i) {
            auto* item = navigation_->item(i);
            bool matches = item->text().contains(query, Qt::CaseInsensitive);
            for (const auto& entry : specimens()) {
                if (entry.section == item->text() &&
                    (entry.title + " " + entry.id).contains(query, Qt::CaseInsensitive)) {
                    matches = true;
                }
            }
            item->setHidden(!matches);
        }
    });
}
QStringList PreviewWindow::visibleSections() const {
    QStringList result;
    for (int i = 0; i < navigation_->count(); ++i) {
        if (!navigation_->item(i)->isHidden()) {
            result.append(navigation_->item(i)->text());
        }
    }
    return result;
}
bool PreviewWindow::selectSection(const QString& section) {
    for (int i = 0; i < navigation_->count(); ++i) {
        if (navigation_->item(i)->text() == section) {
            navigation_->setCurrentRow(i);
            return true;
        }
    }
    return false;
}
QStringList PreviewWindow::specimenIds() const {
    QStringList ids;
    for (const auto& entry : specimens()) {
        ids.append(entry.id);
    }
    return ids;
}
bool PreviewWindow::selectSpecimen(const QString& id) {
    for (const auto& entry : specimens()) {
        if (entry.id == id) {
            search_->clear();
            (void)selectSection(entry.section);
            specimen_->setCurrentIndex(specimen_->findData(id));
            return true;
        }
    }
    return false;
}
void PreviewWindow::rebuildSpecimens() {
    const auto id = specimen_->currentData().toString();
    for (const auto& entry : specimens()) {
        if (entry.id == id) {
            source_->setText(entry.source);
            break;
        }
    }
    for (auto* host : {light_, dark_}) {
        auto* layout = qobject_cast<QVBoxLayout*>(host->layout());
        while (auto* item = layout->takeAt(0)) {
            delete item->widget();
            delete item;
        }
        layout->addWidget(new QLabel(host == light_ ? "Light" : "Dark", host));
        auto* title = new QLabel(specimen_->currentText(), host);
        title->setObjectName("previewSectionHeading");
        title->setWordWrap(true);
        layout->addWidget(title);
        auto* content = new QWidget(host);
        content->setObjectName("previewContent");
        auto* contentLayout = new QVBoxLayout(content);
        contentLayout->setContentsMargins(0, 0, 0, 0);
        auto* scroll = new QScrollArea(host);
        scroll->setObjectName("previewContentScroll");
        scroll->setFrameShape(QFrame::NoFrame);
        scroll->setWidgetResizable(true);
        scroll->setWidget(content);
        scroll->setSizeAdjustPolicy(QAbstractScrollArea::AdjustIgnored);
        layout->addWidget(scroll, 1);
        if (id == "tokens") {
            populateTokens(content, contentLayout,
                           host == light_ ? ResolvedAppearance::Light : ResolvedAppearance::Dark);
        } else if (id == "icons") {
            populateIcons(content, contentLayout);
        } else if (id == "column-row") {
            constexpr int detailRole = Qt::UserRole + 1;
            auto* tree = new QTreeView(content);
            tree->setObjectName("previewColumnRows");
            auto* model = new QStandardItemModel(tree);
            for (const auto& [name, type] :
                 {std::pair{"id", "bigint"}, std::pair{"name", "text"},
                  std::pair{"customer_id", "INTEGER"},
                  std::pair{"very_long_descriptive_column_name", "VARCHAR(255)"},
                  std::pair{"measurement", "timestamp(6) with time zone and extended suffix"},
                  std::pair{"untyped_column", ""},
                  std::pair{"created_at", "timestamp with time zone"}}) {
                auto* item = new QStandardItem(QString::fromLatin1(name));
                item->setData(QString::fromLatin1(type), detailRole);
                model->appendRow(item);
            }
            tree->setModel(model);
            tree->setItemDelegate(new ColumnRowDelegate(detailRole, tree));
            tree->setHeaderHidden(true);
            tree->setFixedSize(dimension(Dimension::MenuWidth), 10 * dimension(Dimension::Row));
            contentLayout->addWidget(tree);
            auto* pinnedSurface = new QWidget(content);
            pinnedSurface->setProperty("designSurface", "muted");
            auto* pinnedLayout = new QVBoxLayout(pinnedSurface);
            auto* pinnedTree = new NavigationTreeView(pinnedSurface);
            pinnedTree->setObjectName("pinnedList");
            auto* pinnedModel = new QStandardItemModel(pinnedTree);
            auto* pinnedColumn = new QStandardItem("id");
            pinnedColumn->setData("bigint", detailRole);
            pinnedModel->appendRow(pinnedColumn);
            auto* pinnedSchema = new QStandardItem("public");
            auto* pinnedTable = new QStandardItem("customers");
            auto* nestedColumn = new QStandardItem("created_at");
            nestedColumn->setData("timestamp with time zone", detailRole);
            pinnedTable->appendRow(nestedColumn);
            pinnedSchema->appendRow(pinnedTable);
            pinnedModel->appendRow(pinnedSchema);
            pinnedTree->setModel(pinnedModel);
            pinnedTree->setItemDelegate(new ColumnRowDelegate(detailRole, pinnedTree));
            pinnedTree->setHeaderHidden(true);
            pinnedTree->expandAll();
            pinnedTree->setFixedSize(dimension(Dimension::MenuWidth),
                                     8 * dimension(Dimension::Row));
            pinnedLayout->addWidget(pinnedTree);
            pinnedSurface->setFixedHeight(9 * dimension(Dimension::Row));
            contentLayout->addWidget(pinnedSurface);
            constexpr int markRole = Qt::UserRole + 2;
            auto* statusTree = new NavigationTreeView(content);
            statusTree->setObjectName("previewStatusRows");
            auto* statusModel = new QStandardItemModel(statusTree);
            for (const auto& [name, mark] :
                 {std::pair{"orders", RowMark::Failed}, std::pair{"customers", RowMark::Loading},
                  std::pair{"archive", RowMark::Unavailable},
                  std::pair{"invoices", RowMark::None}}) {
                auto* item = new QStandardItem(QString::fromLatin1(name));
                item->setData(int(mark), markRole);
                statusModel->appendRow(item);
            }
            statusTree->setModel(statusModel);
            statusTree->setItemDelegate(new ColumnRowDelegate(detailRole, statusTree, markRole));
            statusTree->setHeaderHidden(true);
            statusTree->setFixedSize(dimension(Dimension::MenuWidth),
                                     5 * dimension(Dimension::Row));
            contentLayout->addWidget(statusTree);
            contentLayout->addStretch();
        } else if (id == "typography") {
            populateTypography(content, contentLayout);
        } else if (id == "tables") {
            auto* table = new QTableWidget(content);
            table->setObjectName("previewResultTable");
            configureResultTable(*table);
            table->setColumnCount(2);
            table->setHorizontalHeaderLabels({"Name", "Value"});
            table->setRowCount(3);
            table->setItem(0, 0, new QTableWidgetItem("Active"));
            auto* boolean = new QTableWidgetItem("true");
            boolean->setData(ChoiceLabelsRole, QStringList{"true", "false"});
            boolean->setData(ChoiceNullableRole, true);
            table->setItem(0, 1, boolean);
            table->setItem(1, 0, new QTableWidgetItem("Customer ID"));
            auto* reference = new QTableWidgetItem("42");
            reference->setData(ForeignKeyLinkLabelRole, "Open customers.id");
            reference->setFlags(reference->flags() & ~Qt::ItemIsEditable);
            table->setItem(1, 1, reference);
            table->setItem(2, 0, new QTableWidgetItem("Status"));
            auto* enumeration = new QTableWidgetItem("ready");
            enumeration->setData(ChoiceLabelsRole, QStringList{"ready", "pending", "done"});
            table->setItem(2, 1, enumeration);
            table->horizontalHeader()->resizeSection(0, dimension(Dimension::TableColumn));
            contentLayout->addWidget(table, 1);
            auto* choiceTable = new QTableWidget(content);
            choiceTable->setObjectName("previewChoiceEditorTable");
            configureResultTable(*choiceTable);
            choiceTable->setColumnCount(2);
            choiceTable->setHorizontalHeaderLabels({"Choice editor", "Boolean"});
            choiceTable->setRowCount(1);
            choiceTable->setItem(0, 0, new QTableWidgetItem("Active"));
            auto* choice = new QTableWidgetItem("true");
            choice->setData(ChoiceLabelsRole, QStringList{"true", "false"});
            choiceTable->setItem(0, 1, choice);
            choiceTable->openPersistentEditor(choice);
            choiceTable->setFixedHeight(3 * dimension(Dimension::Row));
            contentLayout->addWidget(choiceTable);
        } else if (id == "right-sheet") {
            populateRightSheet(content, contentLayout);
        } else if (id == "quick-search") {
            populateQuickSearch(content, contentLayout);
        } else if (id == "dialog-sections") {
            populateDialogSections(content, contentLayout);
        } else if (id == "dialogs" || id == "nonmodal" || id == "confirmations") {
            populateDialog(content, contentLayout, id == "nonmodal", id == "confirmations");
        } else if (id == "menus") {
            populateMenu(content, contentLayout);
        } else if (id == "fields") {
            populateFields(content, contentLayout);
        } else if (id == "buttons") {
            populateButtons(content, contentLayout);
        } else if (id == "recent-history-row") {
            auto* list = new QListWidget(content);
            list->setObjectName("previewRecentHistoryRows");
            list->setAccessibleName(tr("Recent query history"));
            list->setItemDelegate(new RecentHistoryRowDelegate(list));
            list->setMouseTracking(true);
            struct Example {
                const char* sql;
                const char *connection, *when, *status, *label;
                const char* driver;
            };
            const Example examples[] = {
                {"SELECT *\nFROM customers\nWHERE id = 6;", "Example Postgres", "Sep 26, 14:24",
                 "completed", "Completed", "postgres"},
                {"SELECT id, email\nFROM customers WHERE id = 6;", "Example Postgres",
                 "Sep 23, 22:32", "failed", "Failed", "postgres"},
                {"PRAGMA table_info(customers);", "Local SQLite", "Sep 22, 14:53", "cancelled",
                 "Cancelled", "sqlite"},
            };
            for (const auto& example : examples) {
                auto* item = new QListWidgetItem(example.sql, list);
                item->setData(RecentHistoryRowDelegate::SqlRole, example.sql);
                item->setData(RecentHistoryRowDelegate::ConnectionRole, example.connection);
                item->setData(RecentHistoryRowDelegate::WhenRole, example.when);
                item->setData(RecentHistoryRowDelegate::StatusRole, example.status);
                item->setData(RecentHistoryRowDelegate::StatusLabelRole, example.label);
                item->setData(RecentHistoryRowDelegate::DriverRole, example.driver);
            }
            list->setFixedHeight(8 * dimension(Dimension::Row));
            contentLayout->addWidget(list);
            contentLayout->addStretch();
        } else {
            preview_detail::populateStandard(id, content, contentLayout);
        }
        applySpecimenTheme(*host);
    }
}
}
