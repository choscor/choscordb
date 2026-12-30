#include "app/object_explorer.h"
#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/object_kind_icon.h"
#include "app/object_pane_tabs.h"
#include "app/object_structure_mode.h"
#include "app/window_areas.h"
#include "bridge/engine_adapter.h"
#include "bridge/request_token.h"
#include "bridge/rust_text.h"
#include "bridge/sql_highlight.h"
#include "bridge/template_service.h"
#include "design_system/button/button.h"
#include "design_system/field/focus_indicator.h"
#include "design_system/menu/menu.h"
#include "design_system/panel_state/panel_state.h"
#include "design_system/pending_bar/pending_bar.h"
#include "design_system/status_line/status_line.h"
#include "design_system/table/table_style.h"
#include "design_system/text/text.h"
#include "design_system/text_area/text_area_style.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include "models/navigator_model.h"
#include "widgets/object_erd_widget.h"
#include "widgets/screen_state/screen_state.h"
#include "widgets/structure_editor/structure_grid_editing.h"
#include <QAction>
#include <QEvent>
#include <QHash>
#include <QHeaderView>
#include <QLabel>
#include <QMenu>
#include <QPaintEvent>
#include <QPainter>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSignalBlocker>
#include <QStackedWidget>
#include <QStandardItemModel>
#include <QStyle>
#include <QStyledItemDelegate>
#include <QSyntaxHighlighter>
#include <QTabBar>
#include <QTableView>
#include <QTextBlock>
#include <QTimer>
#include <QVBoxLayout>
#include <algorithm>
namespace choscordb {
namespace {
bool basicObject(const QString& kind) {
    const auto traits = EngineAdapter::objectKindTraits(kind);
    return (traits.opensObjectTab || traits.schemaDiagram) && !traits.relation;
}
bool paneVisible(const QString& kind, int pane) {
    const auto traits = EngineAdapter::objectKindTraits(kind);
    if (pane == 4)
        return traits.diagram || traits.schemaDiagram;
    return !basicObject(kind) || pane == 3;
}
constexpr int objectIconRole = Qt::UserRole + 1;
class DdlEditor final : public QPlainTextEdit {
  public:
    explicit DdlEditor(QWidget* parent) : QPlainTextEdit(parent), gutter_(new QWidget(this)) {
        gutter_->setObjectName("objectDdlLineNumbers");
        gutter_->setAccessibleName(tr("DDL line numbers"));
        gutter_->installEventFilter(this);
        setLineWrapMode(QPlainTextEdit::NoWrap);
        document()->setDocumentMargin(design::spacing(design::Spacing::Two));
        connect(this, &QPlainTextEdit::blockCountChanged, this, [this] { updateGutterWidth(); });
        connect(this, &QPlainTextEdit::updateRequest, this, [this](const QRect& rect, int dy) {
            if (dy)
                gutter_->scroll(0, dy);
            else
                gutter_->update(0, rect.y(), gutter_->width(), rect.height());
        });
        updateGutterWidth();
    }

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override {
        if (watched == gutter_ && event->type() == QEvent::Paint) {
            paintGutter(static_cast<QPaintEvent*>(event));
            return true;
        }
        return QPlainTextEdit::eventFilter(watched, event);
    }
    void resizeEvent(QResizeEvent* event) override {
        QPlainTextEdit::resizeEvent(event);
        const auto area = contentsRect();
        gutter_->setGeometry(area.left(), area.top(), gutterWidth(), area.height());
    }
    void changeEvent(QEvent* event) override {
        QPlainTextEdit::changeEvent(event);
        if (event->type() == QEvent::FontChange)
            updateGutterWidth();
        if (event->type() == QEvent::PaletteChange)
            gutter_->update();
    }

  private:
    int gutterWidth() const {
        const int digits = qMax(3, int(QString::number(blockCount()).size()));
        return fontMetrics().horizontalAdvance(QString(digits, QLatin1Char('0'))) +
               design::spacing(design::Spacing::Three);
    }
    void updateGutterWidth() {
        gutter_->setFont(font());
        setViewportMargins(gutterWidth(), 0, 0, 0);
        const auto area = contentsRect();
        gutter_->setGeometry(area.left(), area.top(), gutterWidth(), area.height());
        gutter_->update();
    }
    void paintGutter(QPaintEvent* event) {
        QPainter painter(gutter_);
        painter.fillRect(event->rect(), design::resolvedThemeForWidget(*this).colors.elevated);
        painter.setPen(palette().color(QPalette::Text));
        painter.setFont(font());
        auto block = firstVisibleBlock();
        auto top = blockBoundingGeometry(block).translated(contentOffset()).top();
        while (block.isValid() && top <= event->rect().bottom()) {
            const auto height = blockBoundingRect(block).height();
            if (block.isVisible() && top + height >= event->rect().top())
                painter.drawText(QRect(0, qRound(top), gutter_->width() - 6, qRound(height)),
                                 Qt::AlignRight | Qt::AlignVCenter,
                                 QString::number(block.blockNumber() + 1));
            top += height;
            block = block.next();
        }
    }
    QWidget* gutter_;
};
class DdlHighlighter final : public QSyntaxHighlighter {
  public:
    DdlHighlighter(QPlainTextEdit* editor, std::function<QString()> driver)
        : QSyntaxHighlighter(editor->document()), editor_(editor), driver_(std::move(driver)) {
        editor_->installEventFilter(this);
        connect(editor_->document(), &QTextDocument::contentsChange, this,
                [this](int, int removed, int added) {
                    if (updating_ || (!removed && !added))
                        return;
                    spans_ = sqlHighlightSpans(editor_->toPlainText(), driver_());
                    updating_ = true;
                    rehighlight();
                    updating_ = false;
                });
    }

  protected:
    bool eventFilter(QObject* watched, QEvent* event) override {
        if (watched == editor_ && event->type() == QEvent::PaletteChange)
            rehighlight();
        return QSyntaxHighlighter::eventFilter(watched, event);
    }

    void highlightBlock(const QString& text) override {
        const auto colors = design::resolvedThemeForWidget(*editor_).colors;
        const auto base = editor_->palette().color(QPalette::Base);
        const auto foreground = editor_->palette().color(QPalette::Text);
        const auto readable = [&](const QColor& color) {
            return design::contrastRatio(color, base) >= 4.5 ? color : foreground;
        };
        QTextCharFormat keyword;
        keyword.setForeground(readable(colors.codeKeyword));
        keyword.setFontWeight(QFont::DemiBold);
        QTextCharFormat literal;
        literal.setForeground(readable(colors.codeString));
        QTextCharFormat identifier;
        identifier.setForeground(foreground);
        QTextCharFormat comment;
        comment.setForeground(readable(colors.codeComment));
        QTextCharFormat number;
        number.setForeground(readable(colors.codeNumber));
        const int blockStart = currentBlock().position();
        const int blockEnd = blockStart + static_cast<int>(text.size());
        auto span = std::lower_bound(spans_.begin(), spans_.end(), blockStart,
                                     [](const SqlHighlightSpan& candidate, int position) {
                                         return candidate.start + candidate.length <= position;
                                     });
        for (; span != spans_.end() && span->start < blockEnd; ++span) {
            const int start = std::max(span->start, blockStart);
            const int end = std::min(span->start + span->length, blockEnd);
            const auto& format = span->kind == SqlHighlight::Keyword      ? keyword
                                 : span->kind == SqlHighlight::String     ? literal
                                 : span->kind == SqlHighlight::Identifier ? identifier
                                 : span->kind == SqlHighlight::Comment    ? comment
                                                                          : number;
            setFormat(start - blockStart, end - start, format);
        }
    }

  private:
    QPlainTextEdit* editor_;
    std::function<QString()> driver_;
    std::vector<SqlHighlightSpan> spans_;
    bool updating_ = false;
};
class ObjectColumnDelegate final : public StructureGridDelegate {
  public:
    using StructureGridDelegate::StructureGridDelegate;
    void initStyleOption(QStyleOptionViewItem* option, const QModelIndex& index) const override {
        QStyledItemDelegate::initStyleOption(option, index);
        const auto role = index.data(objectIconRole);
        if (role.isValid() && option->widget) {
            option->icon = design::themedIcon(
                static_cast<design::Icon>(role.toInt()),
                design::resolvedThemeForWidget(*option->widget).colors.textSubtle,
                objectIconSize());
            option->features |= QStyleOptionViewItem::HasDecoration;
            option->decorationSize = QSize(objectIconSize(), objectIconSize());
        }
    }
};
}
ObjectExplorer::ObjectExplorer(EngineAdapter* adapter, QWidget* parent)
    : QWidget(parent), adapter_(adapter) {
    setObjectName("objectScreen");
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(0);
    tabs_ = new ObjectPaneTabs(this);
    pages_ = new QStackedWidget(this);
    table_ = new QTableView(pages_);
    table_->setObjectName("objectMetadata");
    table_->setAccessibleName(tr("Object metadata"));
    model_ = new QStandardItemModel(this);
    table_->setModel(model_);
    table_->verticalHeader()->hide();
    table_->setEditTriggers(QAbstractItemView::NoEditTriggers);
    design::configureDataTable(*table_);
    table_->setWordWrap(false);
    table_->setFrameShape(QFrame::NoFrame);
    table_->horizontalHeader()->setResizeContentsPrecision(50);
    table_->verticalHeader()->setResizeContentsPrecision(50);
    table_->setSelectionBehavior(QAbstractItemView::SelectRows);
    table_->horizontalHeader()->setSectionResizeMode(QHeaderView::Interactive);
    design::moveLostFocus(this, [pages = pages_] { return pages->currentWidget(); });
    pages_->addWidget(table_);
    table_->setContextMenuPolicy(Qt::CustomContextMenu);
    connect(table_, &QWidget::customContextMenuRequested, this, [this](const QPoint& position) {
        QMenu menu(table_);
        if (tabs_->currentIndex() == int(ObjectInspectionPane::Triggers))
            fillTriggerMenu(menu, table_->indexAt(position).row());
        else if (!structure_->grid()->fillMenu(menu, table_->indexAt(position)))
            return;
        design::execContextMenu(menu, table_->viewport()->mapToGlobal(position));
    });
    ddl_ = new DdlEditor(pages_);
    ddl_->setObjectName("objectDdl");
    ddl_->setAccessibleName(tr("Object DDL"));
    design::configureCodePreview(*ddl_);
    new DdlHighlighter(
        ddl_, [this] { return connection_ ? structure_->driver(*connection_) : QString{}; });
    pages_->addWidget(ddl_);
    erd_ = new ObjectErdWidget(pages_);
    pages_->addWidget(erd_);
    pages_->addWidget(new QWidget(pages_));
    connect(erd_, &ObjectErdWidget::tableActivated, this,
            [this](const QString& id, const QString& qualifiedName) {
                if (connection_ && !operationBusy_)
                    emit relatedTableActivated(*connection_, id, qualifiedName);
            });
    placeholder_ = design::createPanelStateText({}, this);
    placeholder_->setObjectName("objectPlaceholder");
    layout->addWidget(placeholder_);
    layout->addWidget(pages_, 1);
    structure_ = new ObjectStructureMode(adapter_, tabs_, table_, model_, this);
    table_->setItemDelegate(new ObjectColumnDelegate(structure_->grid(), table_));
    layout->addWidget(structure_, 1);
    auto* headerBody = new QWidget(this);
    headerBody->setObjectName("objectHeader");
    auto* header = new QHBoxLayout(headerBody);
    header_ = header;
    header->setContentsMargins(
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One),
        design::spacing(design::Spacing::Two), design::spacing(design::Spacing::One));
    layout->insertWidget(0, headerBody);
    header->setSpacing(design::spacing(design::Spacing::Two));
    header->addWidget(tabs_->viewTabs());
    header->addWidget(tabs_->structureTabs());
    header->addWidget(erd_->searchBar(), 1);
    header->addSpacerItem(new QSpacerItem(0, 0, QSizePolicy::Expanding));
    auto* footerBody = new design::StatusLine(this);
    footerBody->setObjectName("objectFooter");
    footer_ = footerBody;
    status_ = new design::Text(tr("Select a table or view in the sidebar."), this);
    status_->setObjectName("objectStatus");
    footer_->configure({nullptr, status_});
    footer_->setPendingWidget(structure_->pendingBar());
    footer_->setContent({{}, tr("Select a table or view in the sidebar."), {}, {}, {}, {}},
                        design::StatusLine::State::Neutral);
    setContextMenuPolicy(Qt::CustomContextMenu);
    connect(this, &QWidget::customContextMenuRequested, this, [this](const QPoint& position) {
        QMenu menu(this);
        menu.addActions(actions());
        design::execContextMenu(menu, mapToGlobal(position));
    });
    refreshAction_ = new QAction(tr("Refresh"), this);
    refreshAction_->setObjectName("objectRefreshAction");
    refreshAction_->setEnabled(false);
    addAction(refreshAction_);
    reconnect_ = new QAction(tr("Reconnect…"), this);
    reconnect_->setObjectName("objectReconnect");
    reconnect_->setEnabled(false);
    addAction(reconnect_);
    connect(reconnect_, &QAction::triggered, this, &ObjectExplorer::reconnectRequested);
    reconnectButton_ = new design::Button(reconnect_->text(), this);
    reconnectButton_->setObjectName("objectReconnectButton");
    reconnectButton_->setVariant(design::ButtonVariant::Outline);
    reconnectButton_->setButtonSize(design::ButtonSize::Small);
    reconnectButton_->hide();
    layout->insertWidget(layout->indexOf(placeholder_) + 1, reconnectButton_, 0, Qt::AlignHCenter);
    layout->insertStretch(layout->indexOf(placeholder_));
    layout->insertStretch(layout->indexOf(reconnectButton_) + 1);
    connect(reconnectButton_, &QPushButton::clicked, reconnect_, &QAction::trigger);
    auto* refresh = new design::Button(tr("Refresh"), headerBody);
    refresh->setVariant(design::ButtonVariant::Outline);
    refresh->setButtonSize(design::ButtonSize::Small);
    refresh->setDesignIcon(design::Icon::Refresh);
    refresh_ = refresh;
    refresh_->setObjectName("objectRefresh");
    setRefreshEnabled(false);
    auto* open = new design::Button(tr("Open query"), headerBody);
    open->setVariant(design::ButtonVariant::Outline);
    open->setButtonSize(design::ButtonSize::Small);
    open_ = open;
    open_->setObjectName("objectOpenQuery");
    open_->hide();
    connect(open_, &QPushButton::clicked, this, [this] { generateSql("select"); });
    auto* generate = new design::Button(tr("Generate SQL"), headerBody);
    generate->setVariant(design::ButtonVariant::Outline);
    generate->setButtonSize(design::ButtonSize::Small);
    generate_ = generate;
    generate_->setObjectName("objectGenerateSql");
    auto* menu = new QMenu(generate_);
    generate_->setMenu(menu);
    for (const auto& kind :
         {QString("select"), QString("insert"), QString("update"), QString("delete")}) {
        auto* action = menu->addAction(kind.toUpper());
        action->setObjectName("objectGenerate_" + kind);
        generationActions_.insert(kind, action);
        connect(action, &QAction::triggered, this, [this, kind] { generateSql(kind); });
    }
    generate_->hide();
    auto* triggers = new design::Button(tr("Trigger SQL"), headerBody);
    triggers->setVariant(design::ButtonVariant::Outline);
    triggers_ = triggers;
    triggers_->setObjectName("objectTriggerSql");
    auto* triggerMenu = new QMenu(triggers_);
    triggers_->setMenu(triggerMenu);
    connect(triggerMenu, &QMenu::aboutToShow, this,
            [this, triggerMenu] { fillTriggerMenu(*triggerMenu, table_->currentIndex().row()); });
    triggers_->hide();
    header->addWidget(structure_->editButton());
    header->addWidget(triggers_);
    header->addWidget(refresh_);
    connect(structure_, &ObjectStructureMode::statusChanged, this,
            [this](const QString& message, bool error, bool busy) {
                if (message.isEmpty())
                    showStatus(paneStatus_.text, paneStatus_.tone, paneStatus_.busy);
                else
                    showStatus(message, error ? Tone::Error : Tone::Neutral, busy);
            });
    connect(structure_, &ObjectStructureMode::structureChanged, this, [this](quint64 connection) {
        graphLoaded_ = false;
        requestPane();
        emit objectChanged();
        emit structureChanged(connection, object_);
    });
    for (auto* button : {refresh_, open_, generate_, triggers_}) {
        button->setAccessibleName(button->text());
        button->setToolTip(button->text());
        button->setText({});
        auto* iconButton = qobject_cast<design::Button*>(button);
        iconButton->setButtonSize(design::ButtonSize::IconSmall);
        iconButton->setDesignIcon(button == open_       ? design::Icon::File
                                  : button == generate_ ? design::Icon::Code
                                  : button == triggers_ ? design::Icon::Add
                                                        : design::Icon::Refresh);
    }
    QWidget* previous = tabs_->viewTabs();
    for (QWidget* next : {static_cast<QWidget*>(tabs_->structureTabs()), erd_->searchBar(),
                          static_cast<QWidget*>(structure_->editButton()),
                          static_cast<QWidget*>(triggers_), static_cast<QWidget*>(refresh_)}) {
        setTabOrder(previous, next);
        previous = next;
    }
    updateActions();
    connect(refresh_, &QPushButton::clicked, refreshAction_, &QAction::trigger);
    layout->addWidget(footerBody);
    connect(tabs_, &ObjectPaneTabs::currentChanged, this, [this](int index) {
        if (operationBusy_ && index != activePane_) {
            const QSignalBlocker blocker(tabs_);
            tabs_->setCurrentIndex(activePane_);
            showOperationNotice(
                tr("Finish or cancel the active Data operation before changing panes."));
            return;
        }
        activePane_ = index;
        updateFooter();
        emit paneChanged(index);
        if (panelState_ == PanelState::Disconnected)
            setStatus(PanelState::Disconnected, {});
        else if (!restoredInert_)
            requestPane();
    });
    connect(refreshAction_, &QAction::triggered, this, [this] {
        if (tabs_->currentIndex() == 4)
            graphLoaded_ = false;
        requestPane();
    });
    connect(
        adapter_, &EngineAdapter::eventReady, this,
        [this](const BridgeEvent& event) {
            if (event.kind != "disconnected" || connection_ != event.id)
                return;
            setDisconnected();
        },
        Qt::DirectConnection);
    connect(adapter_, &EngineAdapter::objectInspectionReady, this,
            [this](quint64 connection, const QString& object, quint64 token,
                   const ObjectInspection& inspection) {
                if (connection_ != connection || object_ != object || !requestToken_ ||
                    requestToken_ != token)
                    return;
                requestToken_ = 0;
                setRefreshEnabled(refreshAllowed());
                render(inspection);
            });
    connect(adapter_, &EngineAdapter::objectInspectionFailed, this,
            [this](quint64 connection, const QString& object, quint64 token, const QString& error) {
                if (connection_ != connection || object_ != object || !requestToken_ ||
                    requestToken_ != token)
                    return;
                requestToken_ = 0;
                model_->clear();
                applyPanelEvent(PanelEvent::LoadFailed, error);
                setRefreshEnabled(refreshAllowed());
            });
    connect(
        adapter_, &EngineAdapter::objectGraphReady, this,
        [this](quint64 connection, const QString& object, quint64 token, const ObjectGraph& graph) {
            if (connection_ != connection || object_ != object || !requestToken_ ||
                requestToken_ != token)
                return;
            requestToken_ = 0;
            graphLoaded_ = true;
            setRefreshEnabled(refreshAllowed());
            renderGraph(graph);
        });
    connect(adapter_, &EngineAdapter::objectGraphFailed, this,
            [this](quint64 connection, const QString& object, quint64 token, const QString& error) {
                if (connection_ != connection || object_ != object || !requestToken_ ||
                    requestToken_ != token)
                    return;
                requestToken_ = 0;
                erd_->clearGraph();
                applyPanelEvent(PanelEvent::LoadFailed, error);
                setRefreshEnabled(refreshAllowed());
            });
}
void ObjectExplorer::openObject(quint64 connection, const QString& object, const QString& label,
                                const QString& kind, const QVariantList& properties) {
    if (operationBusy_) {
        showOperationNotice(
            tr("Finish or cancel the active Data operation before changing objects."));
        return;
    }
    if (connection_ == connection && object_ == object && kind_ == kind) {
        label_ = label;
        properties_ = properties;
        activateRestoredObject();
        return;
    }
    if (!connection_ && restoredInert_ && object_ == object && kind_ == kind) {
        connection_ = connection;
        label_ = label;
        properties_ = properties;
        showPanes();
        reconnect_->setEnabled(false);
        updateActions();
        updateFooter();
        activateRestoredObject();
        return;
    }
    connection_ = connection;
    restoredInert_ = false;
    reconnect_->setEnabled(false);
    columns_.clear();
    columnsLoaded_ = false;
    graphLoaded_ = false;
    erd_->clearGraph();
    object_ = object;
    label_ = label;
    kind_ = kind;
    properties_ = properties;
    updateActions();
    showPanes();
    requestToken_ = 0;
    const QSignalBlocker blocker(tabs_);
    tabs_->setCurrentIndex(0);
    activePane_ = 0;
    updateFooter();
    emit objectChanged();
    requestPane();
}
void ObjectExplorer::restoreObject(std::optional<quint64> connection, const QString& object,
                                   const QString& label, const QString& kind,
                                   const QVariantList& properties) {
    if (operationBusy_)
        return;
    connection_ = connection;
    object_ = object;
    label_ = label;
    kind_ = kind;
    properties_ = properties;
    columns_.clear();
    columnsLoaded_ = false;
    graphLoaded_ = false;
    erd_->clearGraph();
    requestToken_ = 0;
    restoredInert_ = true;
    model_->clear();
    ddl_->clear();
    showPanes();
    reconnect_->setEnabled(!connection_);
    updateActions();
    updateFooter();
    setStatus(
        EngineAdapter::panelObservation(PanelKind::ObjectDetails, {.disconnected = !connection_})
            .state,
        connection_ ? tr("%1 · Select this tab to load fresh metadata.").arg(label_) : QString());
    setRefreshEnabled(false);
    emit objectChanged();
}
void ObjectExplorer::activateRestoredObject() {
    if (!restoredInert_ || !connection_)
        return;
    restoredInert_ = false;
    requestPane();
}
void ObjectExplorer::showPanes() {
    QList<bool> visible;
    for (int pane = 0; pane < tabs_->count(); ++pane)
        visible.append(pane == 0 || paneVisible(kind_, pane));
    if (connection_) {
        const auto driver = structure_->driver(*connection_);
        const auto workflow = EngineAdapter::driverWorkflow(driver);
        if (!EngineAdapter::hasTriggers(driver))
            visible[int(ObjectInspectionPane::Triggers)] = false;
        if (!workflow.hasKeys)
            visible[int(ObjectInspectionPane::Keys)] = false;
        if (!workflow.hasDiagram)
            visible[4] = false;
        tabs_->setColumnsLabel(workflow.columnsLabel);
    }
    tabs_->setPanes(visible, basicObject(kind_));
}
void ObjectExplorer::selectPane(int index) {
    tabs_->setCurrentIndex(index);
}
void ObjectExplorer::stepPane(int delta) {
    tabs_->step(delta);
}
void ObjectExplorer::saveChanges() {
    if (auto* rows = findChild<ObjectDataWorkspace*>(); rows && rows->isVisibleTo(this))
        rows->results()->reviewEdits();
    else
        structure_->reviewChanges();
}
QString ObjectExplorer::reload() {
    if (!connection_)
        return tr("Reconnect this tab before you reload it.");
    if (!refreshAllowed())
        return tr("The tab is still loading. Reload it when it is ready.");
    refreshAction_->trigger();
    return {};
}
void ObjectExplorer::setDisconnected() {
    connection_.reset();
    restoredInert_ = true;
    columns_.clear();
    columnsLoaded_ = false;
    graphLoaded_ = false;
    erd_->clearGraph();
    requestToken_ = 0;
    model_->clear();
    ddl_->clear();
    reconnect_->setEnabled(true);
    setRefreshEnabled(false);
    updateActions();
    updateFooter();
    applyPanelEvent(PanelEvent::Disconnect, {});
    emit objectChanged();
}
void ObjectExplorer::requestPane() {
    triggers_->setVisible(tabs_->currentIndex() == int(ObjectInspectionPane::Triggers));
    if (!connection_ || operationBusy_)
        return;
    requestToken_ = 0;
    if (tabs_->currentIndex() == 0) {
        columns_.clear();
        columnsLoaded_ = false;
        updateActions();
    }
    model_->clear();
    ddl_->clear();
    setRefreshEnabled(false);
    if (tabs_->currentIndex() == 0 && basicObject(kind_)) {
        pages_->setCurrentIndex(0);
        const auto idBytes = object_.toUtf8();
        const auto labelBytes = label_.toUtf8();
        const auto display = object_display_identity_policy(bridge_detail::utf8View(idBytes),
                                                            bridge_detail::utf8View(labelBytes));
        const auto name = bridge_detail::fromRust(display.name);
        const auto schema = display.has_schema
                                ? bridge_detail::fromRust(display.schema)
                                : tr("Unavailable: schema metadata was not provided");
        const QString title = objectKindTitle(kind_);
        model_->setHorizontalHeaderLabels({tr("Field"), tr("Value")});
        for (const auto& pair : {qMakePair(tr("Name"), name), qMakePair(tr("Kind"), title),
                                 qMakePair(tr("Schema"), schema)}) {
            model_->appendRow({new QStandardItem(pair.first), new QStandardItem(pair.second)});
        }
        if (properties_.isEmpty())
            model_->appendRow(
                {new QStandardItem(tr("Metadata")),
                 new QStandardItem(tr("Unavailable: no additional properties were provided"))});
        for (const auto& property : properties_) {
            const auto propertyData = property.toMap();
            const auto availability = propertyData.value("availability").toString();
            const auto value =
                availability == "unsupported"
                    ? tr("Unsupported: %1").arg(propertyData.value("reason").toString())
                : availability == "unavailable"
                    ? tr("Unavailable: %1").arg(propertyData.value("reason").toString())
                    : propertyData.value("value").toString();
            model_->appendRow({new QStandardItem(propertyData.value("name").toString()),
                               new QStandardItem(value)});
        }
        // perf-ok: object metadata; precision limits the sample to 50 rows.
        table_->resizeColumnsToContents();
        setRefreshEnabled(refreshAllowed());
        setStatus(PanelState::Ready, tr("%1 · Details loaded").arg(label_));
        return;
    }
    if (tabs_->currentIndex() == 5) {
        pages_->setCurrentIndex(3);
        setStatus(PanelState::Idle, tr("%1 · Data").arg(label_));
        emit dataRequested(connection_.value_or(0), object_, label_,
                           NavigatorModel::relationSubtype(properties_));
        updateFooter();
        return;
    }
    if (tabs_->currentIndex() == 4) {
        pages_->setCurrentWidget(erd_);
        if (graphLoaded_) {
            setStatus(PanelState::Loading);
            applyPanelEvent(graphEvent_, graphMessage_);
            setRefreshEnabled(refreshAllowed());
            return;
        }
        erd_->clearGraph();
        requestToken_ = nextRequestToken();
        applyPanelEvent(PanelEvent::Load, tr("%1 · Loading ERD…").arg(label_));
        adapter_->loadObjectGraph(connection_.value_or(0), object_, requestToken_);
        return;
    }
    pages_->setCurrentIndex(tabs_->currentIndex() == 3 ? 1 : 0);
    requestToken_ = nextRequestToken();
    applyPanelEvent(
        PanelEvent::Load,
        tr("%1 · Loading %2…").arg(label_, tabs_->tabText(tabs_->currentIndex()).toLower()));
    adapter_->loadObjectInspection(connection_.value_or(0), object_,
                                   static_cast<ObjectInspectionPane>(tabs_->currentIndex()),
                                   requestToken_);
}
void ObjectExplorer::showNotice(const QString& message, bool busy) {
    footer_->setBusy(busy || operationBusy_);
    footer_->showNotice(message, busy ? 0 : EngineAdapter::panelNoticeMs());
}
void ObjectExplorer::setStatus(PanelState state, const QString& detail) {
    panelState_ = state;
    operationNotice_ = false;
    const auto kind = tabs_->currentIndex() == 4 ? PanelKind::Diagram : PanelKind::ObjectDetails;
    const auto shown = EngineAdapter::panelPresentation(kind, state, detail);
    const bool placeholderShown = panelStateKind(shown.body) != design::PanelStateKind::Hidden;
    paneStatus_ = {placeholderShown ? label_ : shown.message, shown.tone, shown.busy};
    showStatus(paneStatus_.text, paneStatus_.tone, paneStatus_.busy);
    showPanelState(placeholder_, shown);
    showPresentationToast(this, shown);
    reconnectButton_->setVisible(state == PanelState::Disconnected);
    pages_->setVisible(!placeholderShown && state != PanelState::Disconnected);
}
void ObjectExplorer::applyPanelEvent(PanelEvent event, const QString& detail) {
    const auto next = EngineAdapter::panelTransition(panelState_, event);
    if (!next.allowed) {
        showStatus(next.error, Tone::Error, false);
        return;
    }
    if (next.state != panelState_ || event == PanelEvent::Load)
        setStatus(next.state, detail);
}
void ObjectExplorer::showStatus(const QString& text, Tone tone, bool busy) {
    footer_->setBusy(busy || operationBusy_);
    footer_->setContent({{}, text, {}, {}, {}, {}}, statusLineState(tone));
    status_->setAccessibleName(tr("Object status: %1").arg(text));
}
void ObjectExplorer::showOperationNotice(const QString& text) {
    showStatus(text, Tone::Neutral, false);
    operationNotice_ = true;
    if (dataFooter_ && tabs_->currentIndex() == 5) {
        if (auto* dataLine = qobject_cast<design::StatusLine*>(dataFooter_.data()))
            dataLine->setMessage(text);
        else
            status_->show();
    }
}
void ObjectExplorer::render(const ObjectInspection& inspection) {
    if (inspection.availability != MetadataAvailability::Available) {
        if (inspection.availability == MetadataAvailability::Unsupported)
            applyPanelEvent(PanelEvent::LoadUnsupported,
                            tr("Unsupported: %1").arg(inspection.reason));
        else
            applyPanelEvent(PanelEvent::LoadedPartial,
                            tr("Unavailable: %1").arg(inspection.reason));
        return;
    }
    if (inspection.pane == ObjectInspectionPane::Ddl) {
        ddl_->setPlainText(inspection.ddl);
        applyPanelEvent(PanelEvent::LoadedRows, tr("%1 · DDL loaded").arg(label_));
        return;
    }
    table_->verticalHeader()->setDefaultSectionSize(design::dimension(design::Dimension::TableRow));
    if (inspection.pane == ObjectInspectionPane::Columns) {
        columnsLoaded_ = true;
        for (const auto& row : inspection.rows)
            columns_.append(row.name);
        updateActions();
    }
    QStringList headers{tr("Name")};
    QStringList keys{QStringLiteral("Name")};
    if (inspection.pane == ObjectInspectionPane::Keys) {
        headers.append(tr("Kind"));
        keys.append(QString());
    }
    QHash<QString, int> columnFor;
    for (int column = 0; column < headers.size(); ++column)
        columnFor.insert(headers.at(column), column);
    for (const auto& row : inspection.rows)
        for (const auto& property : row.properties)
            if (!columnFor.contains(property.name)) {
                columnFor.insert(property.name, int(headers.size()));
                headers.append(property.name);
                keys.append(property.key);
            }
    model_->setHorizontalHeaderLabels(headers);
    for (int column = 0; column < keys.size(); ++column)
        model_->setHeaderData(column, Qt::Horizontal, keys.at(column), StructurePropertyRole);
    const auto mutedText = design::resolvedThemeForWidget(*this).colors.textSubtle;
    const QIcon keyIcon = design::themedIcon(design::Icon::Key, mutedText, objectIconSize());
    const QIcon fileIcon = design::themedIcon(design::Icon::File, mutedText, objectIconSize());
    const QFont metadataFont =
        design::resolveTypography(design::TextStyle::Callout, design::FontDesign::Monospaced);
    const int firstRow = model_->rowCount();
    model_->setRowCount(firstRow + int(inspection.rows.size()));
    int modelRow = firstRow;
    for (const auto& row : inspection.rows) {
        QList<QStandardItem*> items;
        items.reserve(headers.size());
        for (int column = 0; column < headers.size(); ++column) {
            auto* item = new QStandardItem;
            item->setEditable(false);
            items.append(item);
        }
        items[0]->setText(row.name);
        if (inspection.pane == ObjectInspectionPane::Columns) {
            const bool primary = row.primaryKey;
            const auto icon = primary ? design::Icon::Key : design::Icon::File;
            items[0]->setData(static_cast<int>(icon), objectIconRole);
            items[0]->setIcon(primary ? keyIcon : fileIcon);
            for (int column = 1; column < headers.size(); ++column)
                if (headers.at(column) == "Type" || headers.at(column) == "Default")
                    items[column]->setFont(metadataFont);
        }
        if (inspection.pane == ObjectInspectionPane::Keys)
            items[1]->setText(keyKindTitle(row.kind));
        for (const auto& property : row.properties) {
            const auto value = property.availability == MetadataAvailability::Available
                                   ? property.value
                               : property.availability == MetadataAvailability::Unsupported
                                   ? tr("Unsupported: %1").arg(property.reason)
                                   : tr("Unavailable: %1").arg(property.reason);
            auto* item = items[columnFor.value(property.name)];
            item->setText(value);
            item->setToolTip(value);
        }
        for (int column = 0; column < items.size(); ++column)
            model_->setItem(modelRow, column, items[column]);
        ++modelRow;
    }
    if (inspection.pane == ObjectInspectionPane::Columns)
        structure_->grid()->columnsRendered();
    design::fitColumnsToContents(*table_);
    for (int column = 0; column < model_->columnCount(); ++column)
        model_->horizontalHeaderItem(column)->setToolTip(headers.at(column));
    applyPanelEvent(
        inspection.rows.isEmpty() ? PanelEvent::LoadedNone : PanelEvent::LoadedRows,
        inspection.rows.isEmpty()
            ? tr("No %1 for this object.").arg(tabs_->tabText(tabs_->currentIndex()).toLower())
            : tr("%1 · %2 rows").arg(label_).arg(inspection.rows.size()));
}
void ObjectExplorer::renderGraph(const ObjectGraph& graph) {
    if (graph.availability == MetadataAvailability::Unsupported) {
        erd_->clearGraph();
        graphEvent_ = PanelEvent::LoadUnsupported;
        graphMessage_ = tr("Unsupported: %1").arg(graph.reason);
        applyPanelEvent(graphEvent_, graphMessage_);
        return;
    }
    const bool schemaDiagram = EngineAdapter::objectKindTraits(kind_).schemaDiagram;
    if (!schemaDiagram &&
        std::none_of(graph.tables.begin(), graph.tables.end(),
                     [this](const ObjectGraphTable& table) { return table.id == object_; })) {
        erd_->clearGraph();
        graphEvent_ = PanelEvent::LoadedPartial;
        graphMessage_ =
            tr("%1 · ERD incomplete: selected table metadata is unavailable").arg(label_);
        applyPanelEvent(graphEvent_, graphMessage_);
        return;
    }
    erd_->setGraph(graph, schemaDiagram ? QString() : object_);
    if (schemaDiagram && graph.tables.isEmpty()) {
        graphEvent_ = PanelEvent::LoadedNone;
        graphMessage_ = tr("%1 · No tables").arg(label_);
    } else if (graph.availability == MetadataAvailability::Unavailable ||
               !graph.warnings.isEmpty()) {
        graphEvent_ = PanelEvent::LoadedPartial;
        QStringList details;
        if (!graph.reason.isEmpty())
            details.append(graph.reason);
        details.append(graph.warnings);
        graphMessage_ = tr("%1 · ERD incomplete: %2").arg(label_, details.join("; "));
    } else if (schemaDiagram) {
        graphEvent_ = PanelEvent::LoadedRows;
        graphMessage_ = tr("%1 · %2 tables, %3 foreign keys")
                            .arg(label_)
                            .arg(graph.tables.size())
                            .arg(graph.edges.size());
    } else if (graph.edges.isEmpty()) {
        graphEvent_ = PanelEvent::LoadedNone;
        graphMessage_ = tr("%1 · No foreign-key relationships").arg(label_);
    } else {
        graphEvent_ = PanelEvent::LoadedRows;
        graphMessage_ = tr("%1 · %2 related tables, %3 foreign keys")
                            .arg(label_)
                            .arg(qMax(0, graph.tables.size() - 1))
                            .arg(graph.edges.size());
    }
    applyPanelEvent(graphEvent_, graphMessage_);
}
void ObjectExplorer::installDataWidget(QWidget* widget) {
    auto* previous = pages_->widget(3);
    for (auto& action : dataHeaderActions_)
        if (action)
            action->deleteLater();
    dataHeaderActions_.clear();
    if (dataFooter_) {
        layout()->removeWidget(dataFooter_);
        dataFooter_->setParent(previous);
        dataFooter_ = nullptr;
    }
    pages_->removeWidget(previous);
    pages_->insertWidget(3, widget);
    if (auto* objectData = qobject_cast<ObjectDataWorkspace*>(widget)) {
        auto* filters = objectData->toolbarWidget();
        auto* actions = objectData->actionsWidget();
        header_->insertWidget(header_->indexOf(erd_->searchBar()), filters, 1);
        header_->addWidget(actions);
        dataHeaderActions_ = {filters, actions};
        orderTabsAfter(tabs_->structureTabs(), *filters);
        orderTabsAfter(refresh_, *actions);
        dataFooter_ = objectData->footerWidget();
        if (dataFooter_) {
            widget->layout()->removeWidget(dataFooter_);
            dataFooter_->setParent(this);
            static_cast<QVBoxLayout*>(layout())->addWidget(dataFooter_);
        }
    }
    updateFooter();
    previous->deleteLater();
}
void ObjectExplorer::updateFooter() {
    const bool dataVisible = dataFooter_ && tabs_->currentIndex() == 5;
    for (const auto& action : dataHeaderActions_)
        if (action) {
            action->setVisible(dataVisible);
            action->setEnabled(connection_.has_value());
        }
    if (dataFooter_)
        dataFooter_->setVisible(dataVisible);
    footer_->setVisible(!dataVisible);
    erd_->searchBar()->setVisible(tabs_->currentIndex() == 4 && connection_ &&
                                  EngineAdapter::objectKindTraits(kind_).schemaDiagram);
    const bool refreshShown = !dataVisible || !operationBusy_;
    refresh_->setVisible(refreshShown);
    setRefreshEnabled(refreshAllowed());
}
void ObjectExplorer::setOperationBusy(bool busy) {
    operationBusy_ = busy;
    auto* line = footer_;
    line->setBusy(busy ||
                  EngineAdapter::panelPresentation(PanelKind::ObjectDetails, panelState_).busy);
    if (!busy)
        line->setMessage({});
    updateActions();
    updateFooter();
    if (busy)
        activePane_ = tabs_->currentIndex();
    else if (operationNotice_)
        setStatus(PanelState::Idle,
                  tr("%1 · %2").arg(label_, tabs_->tabText(tabs_->currentIndex())));
}
void ObjectExplorer::updateActions() {
    structure_->setObject(connection_, object_, kind_, properties_, operationBusy_);
    const bool ready = connection_.has_value() && !operationBusy_ && !basicObject(kind_);
    const auto unavailable =
        !connection_     ? tr("Reconnect this object's connection to use SQL actions.")
        : operationBusy_ ? tr("Finish or cancel the active Data operation.")
                         : tr("SQL generation is unavailable for this object type.");
    open_->setEnabled(ready);
    open_->setToolTip(ready ? tr("Open a new query draft for this object.") : unavailable);
    generate_->setEnabled(ready);
    generate_->setToolTip(ready ? tr("Generate SQL without running it.") : unavailable);
    triggers_->setEnabled(ready);
    triggers_->setToolTip(ready ? tr("Open trigger SQL in a new query tab.") : unavailable);
    for (auto it = generationActions_.begin(); it != generationActions_.end(); ++it) {
        const auto reason =
            SqlTemplateService::unavailableReason(it.key(), columnsLoaded_, !columns_.isEmpty());
        it.value()->setEnabled(ready && reason.isEmpty());
        it.value()->setToolTip(ready ? reason : unavailable);
    }
}
void ObjectExplorer::generateSql(const QString& kind) {
    if (!connection_ || operationBusy_ || basicObject(kind_))
        return;
    if (const auto reason =
            SqlTemplateService::unavailableReason(kind, columnsLoaded_, !columns_.isEmpty());
        !reason.isEmpty()) {
        showStatus(reason, Tone::Neutral, false);
        return;
    }
    const auto result = SqlTemplateService::generate(kind, label_, columns_, columnsLoaded_,
                                                     structure_->driver(*connection_));
    if (!result.valid) {
        showStatus(result.error, Tone::Error, false);
        return;
    }
    emit sqlGenerated(*connection_, result.sql);
}
bool ObjectExplorer::refreshAllowed() const {
    return !operationBusy_ && connection_.has_value() && !requestToken_;
}
void ObjectExplorer::setRefreshEnabled(bool enabled) {
    refresh_->setEnabled(enabled);
    refreshAction_->setEnabled(enabled);
}
void ObjectExplorer::fillTriggerMenu(QMenu& menu, int row) {
    menu.clear();
    int definitionColumn = -1;
    for (int column = 0; column < model_->columnCount(); ++column)
        if (model_->horizontalHeaderItem(column)->text() == QStringLiteral("Definition"))
            definitionColumn = column;
    const bool hasTrigger = row >= 0 && row < model_->rowCount();
    const bool ready = connection_.has_value() && !operationBusy_;
    for (const auto& kind : EngineAdapter::triggerScriptKinds()) {
        auto* action = menu.addAction(kind.label);
        action->setObjectName("objectTrigger_" + kind.code);
        action->setEnabled(ready && (!kind.needsTrigger || hasTrigger));
        connect(action, &QAction::triggered, this, [this, kind, row, hasTrigger, definitionColumn] {
            if (!connection_ || operationBusy_)
                return;
            TriggerScriptRequest request{{}, kind.code, object_, label_, {}, {}};
            if (hasTrigger) {
                request.trigger = model_->item(row, 0)->text();
                if (definitionColumn >= 0)
                    request.definition = model_->item(row, definitionColumn)->text();
            }
            emit triggerScriptRequested(*connection_, request);
        });
    }
}
void ObjectExplorer::showError(const QString& message) {
    showStatus(message, Tone::Error, false);
}
void ObjectExplorer::beginStructureEdit() {
    activateRestoredObject();
    if (const auto reason = structure_->begin(); !reason.isEmpty())
        showError(reason);
}
void ObjectExplorer::resolvePendingChanges(std::function<void(bool)> done) {
    auto resolveStructure = [this, done = std::move(done)](bool resolved) {
        done(resolved && structure_->resolvePendingChanges());
    };
    if (auto* objectData = findChild<ObjectDataWorkspace*>())
        objectData->resolvePendingEdits(std::move(resolveStructure));
    else
        resolveStructure(true);
}
}
