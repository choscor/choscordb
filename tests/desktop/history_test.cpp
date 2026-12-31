#include "bridge/engine_adapter.h"
#include "models/history_label.h"
#include <QStringList>
#include <QtTest>
class HistoryTest : public QObject {
    Q_OBJECT
  private slots:
    void entriesFromAnAssistantAreNamed() {
        choscordb::SavedHistoryEntry entry;
        entry.profileId = "shop";
        const QHash<QString, QString> names{{"shop", "Shop"}};
        QCOMPARE(choscordb::historyConnectionLabel(entry, names), QString("Shop"));
        entry.assistant = true;
        QCOMPARE(choscordb::historyConnectionLabel(entry, names), QString("Shop · AI assistant"));
    }
    void entriesWithoutASavedConnectionAreNamed() {
        choscordb::SavedHistoryEntry entry;
        QCOMPARE(choscordb::historyConnectionLabel(entry, {}), QString("Unsaved connection"));
        entry.profileId = "missing-profile";
        QCOMPARE(choscordb::historyConnectionLabel(entry, {}), entry.profileId);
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
};
QTEST_MAIN(HistoryTest)
#include "history_test.moc"
