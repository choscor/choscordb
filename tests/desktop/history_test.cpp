#include "bridge/engine_adapter.h"
#include "design_system/theme.h"
#include "design_system/toast_region/toast_region.h"
#include "models/history_model.h"
#include "widgets/history_dock/history_dock.h"
#include <QAction>
#include <QCheckBox>
#include <QComboBox>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QMenu>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QStringList>
#include <QTableView>
#include <QToolButton>
#include <QtTest>
class HistoryTest : public QObject {
    Q_OBJECT
  private slots:
    void entriesFromAnAssistantAreNamed() {
        choscordb::SavedHistoryEntry entry;
        entry.profileId = "shop";
        const QHash<QString, QString> names{{"shop", "Shop"}};
        QCOMPARE(choscordb::HistoryModel::connectionLabel(entry, names), QString("Shop"));
        entry.assistant = true;
        QCOMPARE(choscordb::HistoryModel::connectionLabel(entry, names),
                 QString("Shop · AI assistant"));
    }
    void historyClearSignalsStartBeforeSynchronousRejection() {
        choscordb::EngineAdapter adapter;
        adapter.shutdown();
        QStringList events;
        connect(&adapter, &choscordb::EngineAdapter::historyClearStarted, this,
                [&events](quint64) { events << "start"; });
        connect(&adapter, &choscordb::EngineAdapter::recoveryFailed, this,
                [&events](quint64, const QString&) { events << "failed"; });
        QVERIFY(!adapter.clearHistory(991));
        QCOMPARE(events, QStringList({"start", "failed"}));
    }
    void actionsUseAnIconToolbarAndFooterOnlyShowsStatusAndPaging() {
        choscordb::EngineAdapter adapter;
        choscordb::HistoryDock history(&adapter);
        history.resize(800, 600);
        history.show();
        QTRY_VERIFY(history.findChild<QAction*>("refreshHistory")->isEnabled());
        auto* table = history.findChild<QTableView*>("historyTable");
        auto* footer = history.findChild<QWidget*>("historyFooter");
        QVERIFY(footer);
        QCOMPARE(QString::fromLatin1(footer->metaObject()->className()),
                 QString("choscordb::design::StatusLine"));
        QCOMPARE(footer->palette().color(QPalette::Window),
                 choscordb::design::secondaryBanner(
                     choscordb::design::resolvedThemeForWidget(*footer).colors)
                     .fill);
        const int tableTop = table->mapTo(&history, QPoint{}).y();
        int previousRight = -1;
        for (const auto* name : {"historyManage", "clearHistory", "openHistoryQuery"}) {
            auto* action = history.findChild<QAbstractButton*>(name);
            QVERIFY(action);
            QVERIFY(action->isVisible());
            QVERIFY(!footer->isAncestorOf(action));
            QVERIFY(action->mapTo(&history, action->rect().bottomRight()).y() < tableTop);
            QVERIFY(!action->icon().isNull());
            QVERIFY(!action->accessibleName().isEmpty());
            QVERIFY(!action->toolTip().isEmpty());
            QVERIFY(action->mapTo(&history, QPoint{}).x() > previousRight);
            previousRight = action->mapTo(&history, action->rect().topRight()).x();
        }
        const auto footerButtons = footer->findChildren<QAbstractButton*>();
        QCOMPARE(footerButtons.size(), 3);
        auto* details = footer->findChild<QAbstractButton*>("statusDetails");
        QVERIFY(details && footerButtons.contains(details));
        QVERIFY(!details->isVisible());
        QCOMPARE(history.findChild<QLabel*>("historyStatus")->wordWrap(), false);
        auto* previous = history.findChild<QPushButton*>("historyPrevious");
        auto* next = history.findChild<QPushButton*>("historyNext");
        QVERIFY(footerButtons.contains(previous));
        QVERIFY(footerButtons.contains(next));
        auto* range = history.findChild<QLabel*>("historyRange");
        auto* status = history.findChild<QLabel*>("historyStatus");
        QVERIFY(range && status);
        QCOMPARE(footer->font().pixelSize(), 13);
        QCOMPARE(range->font().pixelSize(), footer->font().pixelSize());
        QCOMPARE(status->font().pixelSize(), footer->font().pixelSize());
        QVERIFY(footer->isAncestorOf(range));
        QVERIFY(footer->isAncestorOf(status));
        QVERIFY(range->mapTo(footer, range->rect().topRight()).x() <
                previous->mapTo(footer, QPoint{}).x());
        QVERIFY(next->mapTo(footer, next->rect().topRight()).x() > footer->width() - 40);
    }
    void historyOperationFailureRetainsFullExplanation() {
        choscordb::EngineAdapter adapter;
        choscordb::HistoryDock history(&adapter);
        history.resize(800, 600);
        history.show();
        auto* refresh = history.findChild<QAction*>("refreshHistory");
        QTRY_VERIFY(refresh->isEnabled());
        adapter.beginShutdown();
        refresh->trigger();
        auto* footer = history.findChild<QWidget*>("historyFooter");
        auto* status = history.findChild<QLabel*>("historyStatus");
        QTRY_COMPARE(footer->palette().color(QPalette::Window),
                     choscordb::design::composite(
                         choscordb::design::resolvedThemeForWidget(history).colors.dangerTint,
                         choscordb::design::resolvedThemeForWidget(history).colors.base));
        QVERIFY(!status->accessibleName().isEmpty());
        QVERIFY(footer->toolTip().contains("Workspace is closing."));
        QVERIFY(!status->wordWrap());
    }
    void historyOperationFailureShowsTheFailedPlaceholder() {
        choscordb::EngineAdapter adapter;
        choscordb::HistoryDock history(&adapter);
        history.resize(800, 600);
        history.show();
        auto* refresh = history.findChild<QAction*>("refreshHistory");
        QTRY_VERIFY(refresh->isEnabled());
        auto* placeholder = history.findChild<QLabel*>("historyPlaceholder");
        QVERIFY(placeholder);
        QVERIFY(placeholder->property("state").toString() != QString("error"));
        adapter.beginShutdown();
        refresh->trigger();
        QTRY_VERIFY(placeholder->isVisible());
        QVERIFY(placeholder->text().startsWith("Could not load query history: "));
        QVERIFY(placeholder->text().contains("Workspace is closing."));
        QCOMPARE(placeholder->property("state").toString(), QString("error"));
        auto* toast = choscordb::windowToast(&history);
        QVERIFY(!toast || toast->isHidden());
    }
    void queryRowsUseFullWidthAndFullTextPreviewIsExplicit() {
        choscordb::EngineAdapter adapter;
        choscordb::HistoryDock history(&adapter);
        history.resize(700, 600);
        history.show();
        QTRY_VERIFY(history.findChild<QAction*>("refreshHistory")->isEnabled());
        auto* table = history.findChild<QTableView*>("historyTable");
        auto* model = qobject_cast<choscordb::HistoryModel*>(table->model());
        choscordb::SavedHistoryEntry entry;
        entry.id = "layout";
        entry.sql = "SELECT customer_name FROM customers";
        entry.status = "completed";
        model->setEntries({entry});
        QVERIFY(!table->horizontalHeader()->isVisible());
        using namespace choscordb::design;
        QCOMPARE(table->rowHeight(0),
                 3 * spacing(Spacing::Two) +
                     typographySpec(TextStyle::Callout, FontDesign::Monospaced).lineHeight +
                     dimension(Dimension::Badge));
        QCOMPARE(table->columnWidth(2), table->viewport()->width());
        auto* preview = history.findChild<QPlainTextEdit*>("historyPreview");
        QVERIFY(!preview->isVisible());
        QCOMPARE(preview->property("designRole").toString(), QString("codePreview"));
        QCOMPARE(preview->font().family(),
                 resolveTypography(TextStyle::Body, FontDesign::Monospaced).family());
        table->selectRow(0);
        QVERIFY(!preview->isVisible());
        auto* manage = history.findChild<QToolButton*>("historyManage");
        QVERIFY(manage);
        auto* showPreview = manage->menu()->findChild<QAction*>("historyShowPreview");
        QVERIFY(showPreview);
        auto* record = history.findChild<QAction*>("recordHistory");
        auto* refresh = history.findChild<QAction*>("refreshHistory");
        QVERIFY(record && record->isCheckable());
        QVERIFY(refresh && !refresh->isCheckable());
        QCOMPARE(manage->menu()->actions(), QList<QAction*>({record, refresh, showPreview}));
        showPreview->trigger();
        QVERIFY(preview->isVisible());
        QCOMPARE(preview->toPlainText(), entry.sql);
        QSignalSpy opened(&history, &choscordb::HistoryDock::openRequested);
        history.findChild<QPushButton*>("openHistoryQuery")->click();
        QCOMPARE(opened.count(), 1);
        QCOMPARE(qvariant_cast<choscordb::SavedHistoryEntry>(opened.first().first()).sql,
                 entry.sql);
    }
    void pageFiltersNeverReopenAHiddenSelection() {
        choscordb::EngineAdapter adapter;
        choscordb::HistoryDock history(&adapter);
        history.resize(800, 600);
        history.show();
        QTRY_VERIFY(history.findChild<QAction*>("refreshHistory")->isEnabled());
        auto* table = history.findChild<QTableView*>("historyTable");
        auto* model = qobject_cast<choscordb::HistoryModel*>(table->model());
        choscordb::SavedHistoryEntry alpha, beta;
        alpha.id = "alpha";
        alpha.sql = "SELECT alpha_value";
        alpha.status = "completed";
        beta.id = "beta";
        beta.sql = "SELECT beta_value";
        beta.status = "failed";
        model->setEntries({alpha, beta});
        table->selectRow(0);
        auto* open = history.findChild<QPushButton*>("openHistoryQuery");
        QVERIFY(open->isEnabled());
        auto* search = history.findChild<QLineEdit*>("historySearch");
        QVERIFY(search);
        QCOMPARE(search->placeholderText(), QString("Filter this page…"));
        search->setFocus();
        QTest::keyClicks(search, "beta");
        QVERIFY(table->isRowHidden(0));
        QVERIFY(!table->isRowHidden(1));
        QVERIFY(!open->isEnabled());
        QSignalSpy opened(&history, &choscordb::HistoryDock::openRequested);
        table->selectRow(1);
        open->click();
        QCOMPARE(opened.count(), 1);
        QCOMPARE(qvariant_cast<choscordb::SavedHistoryEntry>(opened.first().first()).sql, beta.sql);
        search->clear();
        auto* status = history.findChild<QComboBox*>("historyStatusFilter");
        QVERIFY(status);
        status->setCurrentIndex(status->findData("completed"));
        QVERIFY(!table->isRowHidden(0));
        QVERIFY(table->isRowHidden(1));
        QVERIFY(!open->isEnabled());
        table->selectRow(0);
        open->click();
        QCOMPARE(opened.count(), 2);
        QCOMPARE(qvariant_cast<choscordb::SavedHistoryEntry>(opened.last().first()).sql, alpha.sql);
        search->setText("not found");
        QVERIFY(!open->isEnabled());
        open->click();
        QCOMPARE(opened.count(), 2);
    }
    void byteShortPagesAdvanceByReturnedRowsAndReturnToVisitedOffsets() {
        choscordb::EngineAdapter adapter;
        QSignalSpy listed(&adapter, &choscordb::EngineAdapter::historyListed);
        choscordb::HistoryDock dock(&adapter);
        dock.resize(800, 600);
        dock.show();
        auto* table = dock.findChild<QTableView*>("historyTable");
        auto* model = qobject_cast<choscordb::HistoryModel*>(table->model());
        auto* next = dock.findChild<QPushButton*>("historyNext");
        auto* previous = dock.findChild<QPushButton*>("historyPrevious");
        auto* range = dock.findChild<QLabel*>("historyRange");
        QTRY_VERIFY(dock.findChild<QAction*>("recordHistory")->isEnabled());
        QTRY_COMPARE(listed.count(), 1);
        choscordb::SavedHistoryEntry entry;
        entry.id = "one";
        entry.sql = "SELECT 1";
        model->setEntries({entry, entry, entry});
        table->selectRow(0);
        QVERIFY(next->isEnabled());
        next->click();
        QTRY_COMPARE(range->text(), QString("After row 3"));
        model->setEntries({entry});
        table->selectRow(0);
        QVERIFY(next->isEnabled());
        next->click();
        QTRY_COMPARE(range->text(), QString("After row 4"));
        QVERIFY(previous->isEnabled());
        previous->click();
        QTRY_COMPARE(range->text(), QString("After row 3"));
        previous->click();
        QTRY_COMPARE(range->text(), QString("No rows"));
        QVERIFY(!previous->isEnabled());
    }
    void modelKeepsFullSqlAndDistinguishesUnknownRows() {
        choscordb::HistoryModel model;
        choscordb::SavedHistoryEntry entry;
        entry.id = "one";
        entry.sql = QString(70000, QChar('x'));
        entry.status = "completed";
        model.setEntries({entry});
        QCOMPARE(model.rowCount(), 1);
        QCOMPARE(model.data(model.index(0, 1)).toString(), QString("Unsaved connection"));
        QCOMPARE(model.data(model.index(0, 5)).toString(), QString::fromUtf8("—"));
        QVERIFY(model.data(model.index(0, 2)).toString().size() < 300);
        const auto accessible = model.data(model.index(0, 2), Qt::AccessibleTextRole).toString();
        QVERIFY(accessible.contains("Completed"));
        QVERIFY(accessible.contains("Unsaved connection"));
        QVERIFY(accessible.size() < 500);
        QCOMPARE(model.entry(0)->sql, entry.sql);
        entry.profileId = "missing-profile";
        entry.hasRowCount = true;
        model.setEntries({entry});
        QCOMPARE(model.data(model.index(0, 1)).toString(), entry.profileId);
        QCOMPARE(model.data(model.index(0, 5)).toString(), QString("0"));
        model.setProfileNames({{"missing-profile", "Analytics"}});
        QCOMPARE(model.data(model.index(0, 1)).toString(), QString("Analytics"));
    }
    void previewPagingHintDoesNotReplaceOperationFailureAndClearsForCompleteSelection() {
        choscordb::EngineAdapter adapter;
        choscordb::HistoryDock dock(&adapter);
        dock.resize(800, 600);
        dock.show();
        QTRY_VERIFY(dock.findChild<QAction*>("refreshHistory")->isEnabled());
        adapter.shutdown();
        dock.refresh();
        auto* status = dock.findChild<QLabel*>("historyStatus");
        QTRY_VERIFY(!status->text().isEmpty());
        const auto failure = status->text();
        dock.findChild<QAction*>("historyShowPreview")->setChecked(true);
        auto* table = dock.findChild<QTableView*>("historyTable");
        auto* model = qobject_cast<choscordb::HistoryModel*>(table->model());
        choscordb::SavedHistoryEntry entry;
        entry.id = "preview";
        entry.sql = QString(70000, QChar('x'));
        model->setEntries({entry});
        table->selectRow(0);
        auto* hint = dock.findChild<QLabel*>("historyPreviewStatus");
        QVERIFY(hint && hint->isVisible());
        QVERIFY(hint->text().contains("part 1"));
        QCOMPARE(status->text(), failure);
        dock.findChild<QPushButton*>("historyPreviewNext")->click();
        QVERIFY(hint->text().contains("part 2"));
        QCOMPARE(status->text(), failure);
        entry.sql = "SELECT 'short'";
        model->setEntries({entry});
        table->selectRow(0);
        QVERIFY(hint->text().isEmpty());
        QVERIFY(!hint->isVisible());
        QCOMPARE(status->text(), failure);
        model->setEntries({});
        QVERIFY(hint->text().isEmpty());
        QVERIFY(!hint->isVisible());
        QCOMPARE(status->text(), failure);
        QVERIFY(status->textInteractionFlags().testFlag(Qt::TextSelectableByMouse));
    }

    void dockLoadsEmptyPolicyAndOpensFullSqlWithoutExecution() {
        choscordb::EngineAdapter adapter;
        QSignalSpy policies(&adapter, &choscordb::EngineAdapter::historyPolicyReady);
        QSignalSpy listed(&adapter, &choscordb::EngineAdapter::historyListed);
        choscordb::HistoryDock dock(&adapter);
        QSignalSpy notices(&dock, &choscordb::HistoryDock::noticeRequested);
        dock.show();
        QTRY_VERIFY(!policies.isEmpty());
        QTRY_COMPARE(listed.count(), 1);
        auto* record = dock.findChild<QAction*>("recordHistory");
        QTRY_VERIFY(record->isEnabled());
        QVERIFY(record->isChecked());
        auto* table = dock.findChild<QTableView*>("historyTable");
        auto* model = qobject_cast<choscordb::HistoryModel*>(table->model());
        choscordb::SavedHistoryEntry entry;
        entry.id = "one";
        entry.sql = QString(70000, QChar('x'));
        entry.profileId = "profile";
        model->setEntries({entry});
        table->selectRow(0);
        auto* preview = dock.findChild<QPlainTextEdit*>("historyPreview");
        QVERIFY(preview->toPlainText().size() <= 65536);
        QVERIFY(!notices.isEmpty());
        QVERIFY(notices.last().at(0).toString().contains("truncated"));
        QSignalSpy opened(&dock, &choscordb::HistoryDock::openRequested);
        dock.findChild<QPushButton*>("openHistoryQuery")->click();
        QCOMPARE(opened.count(), 1);
        QCOMPARE(qvariant_cast<choscordb::SavedHistoryEntry>(opened.at(0).at(0)).sql, entry.sql);
        record->trigger();
        QTRY_VERIFY(record->isEnabled());
        QVERIFY(!record->isChecked());
        const auto oldToken = policies.at(0).at(0).toULongLong();
        emit adapter.historyPolicyReady(oldToken, choscordb::HistoryPolicy{});
        QVERIFY(!record->isChecked());
        auto* status = dock.findChild<QLabel*>("historyStatus");
        const auto previousStatus = status->text();
        emit adapter.recoveryFailed(oldToken, "stale failure");
        QCOMPARE(status->text(), previousStatus);
        emit adapter.historyListed(oldToken, {});
        QCOMPARE(model->rowCount(), 1);
        entry.sql = QString(65535, QChar('x')) + QString::fromUtf8("😀") + "tail";
        model->setEntries({entry});
        table->selectRow(0);
        QCOMPARE(preview->toPlainText().size(), 65535);
        QVERIFY(!preview->toPlainText().back().isHighSurrogate());
        auto* later = dock.findChild<QPushButton*>("historyPreviewNext");
        auto* earlier = dock.findChild<QPushButton*>("historyPreviewPrevious");
        later->click();
        QCOMPARE(preview->toPlainText(), QString::fromUtf8("😀tail"));
        QVERIFY(!later->isEnabled());
        QVERIFY(earlier->isEnabled());
        earlier->click();
        QCOMPARE(preview->toPlainText(), QString(65535, QChar('x')));
        QVERIFY(!earlier->isEnabled());
        dock.findChild<QPushButton*>("openHistoryQuery")->click();
        QCOMPARE(qvariant_cast<choscordb::SavedHistoryEntry>(opened.last().at(0)).sql, entry.sql);
        later->click();
        entry.sql = "SELECT 'fresh selection'";
        model->setEntries({entry});
        table->selectRow(0);
        QCOMPARE(preview->toPlainText(), entry.sql);
        QVERIFY(!earlier->isEnabled());
        QVERIFY(!later->isEnabled());
        adapter.shutdown();
        dock.refresh();
        QTRY_VERIFY(!status->text().isEmpty());
        QVERIFY(!status->text().contains("Loading"));
        QCOMPARE(model->rowCount(), 1);
        QVERIFY(!record->isChecked());
    }
};
QTEST_MAIN(HistoryTest)
#include "history_test.moc"
