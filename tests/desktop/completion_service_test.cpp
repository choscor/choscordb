#include "bridge/completion_service.h"
#include <QtTest>
#include <future>
class CompletionServiceTest : public QObject {
    Q_OBJECT
  private slots:
    void rejectedMetadataRemainsPartialAndDoesNotSuppressKeywords() {
        choscordb::CompletionService service({{"invalid", QString(QChar(0xd800)), "table"}});
        const auto page = service.complete("sel", 3, true);
        QVERIFY(page.valid);
        QVERIFY(page.partial);
        QVERIFY(!page.items.isEmpty());
        QCOMPARE(page.items.first().insertText, QString("SELECT"));
    }
    void quotedUnicodePrefixUsesUtf8RangeAndImmutableCatalog() {
        QList<choscordb::CompletionCandidate> candidates = {
            {QString::fromUtf8("列"), QString::fromUtf8("\"模式\".\"列\""), "column"}};
        choscordb::CompletionService service(candidates);
        auto copy = service;
        candidates[0].insertText = "changed";
        service = choscordb::CompletionService();
        const auto source = QString::fromUtf8("SELECT \"模式\".列");
        const auto page = copy.complete(source, source.toUtf8().size(), true);
        QVERIFY(page.valid);
        QCOMPARE(page.start, quint64(7));
        QCOMPARE(page.end, quint64(source.toUtf8().size()));
        QCOMPARE(page.items.size(), 1);
        QCOMPARE(page.items[0].insertText, QString::fromUtf8("\"模式\".\"列\""));
        auto worker = std::async(std::launch::async, [copy, source] {
            return copy.complete(source, source.toUtf8().size(), true);
        });
        const auto concurrent = copy.complete("sel", 3, true);
        QVERIFY(concurrent.valid);
        QCOMPARE(worker.get().items.first().insertText, page.items.first().insertText);
    }
    void structureGivesAliasColumnsJoinsAndLoads() {
        choscordb::CompletionStructure structure;
        structure.driver = "sqlite";
        structure.relations = {
            {1, "customers-id", true, {}},
            {3, "orders-id", true, {"FOREIGN KEY (customer_id) REFERENCES customers (id)"}},
            {5, "items-id", false, {}}};
        const choscordb::CompletionService service(
            {{QString(QChar(0xd800)), "invalid", "table"},
             {"customers", R"("main"."customers")", "table"},
             {"id", R"("main"."customers"."id")", "column"},
             {"orders", R"("main"."orders")", "table"},
             {"customer_id", R"("main"."orders"."customer_id")", "column"},
             {"items", R"("main"."items")", "table"}},
            false, structure);
        const auto columns = service.complete("SELECT c. FROM customers c", 9, false);
        QVERIFY(columns.valid);
        QCOMPARE(columns.items.size(), 1);
        QCOMPARE(columns.items[0].insertText, QString("c.id"));
        const QString join = "SELECT * FROM orders o JOIN customers c ON ";
        const auto condition = service.complete(join, quint64(join.size()), false);
        QVERIFY(condition.valid);
        QCOMPARE(condition.items[0].kind, QString("join"));
        QCOMPARE(condition.items[0].insertText, QString("o.customer_id = c.id"));
        const auto missing = service.complete("SELECT i. FROM items i", 9, false);
        QCOMPARE(missing.loads, QStringList("items-id"));
    }
    void malformedAndOversizedInputCannotReachCompletion() {
        choscordb::CompletionService service;
        QVERIFY(!service.complete(QString(QChar(0xd800)), 0, true).valid);
        constexpr qsizetype bound = qsizetype{16} * 1024 * 1024;
        QVERIFY(!service.complete(QString(bound + 1, QChar('a')), 0, true).valid);
        QVERIFY(!service.complete(QString::fromUtf8("é"), 1, true).valid);
    }
};
QTEST_MAIN(CompletionServiceTest)
#include "completion_service_test.moc"
