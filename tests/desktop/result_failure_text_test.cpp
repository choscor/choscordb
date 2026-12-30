#include "models/result_table_model.h"
#include <QtTest>
using namespace choscordb;
namespace {
using ResolvedCells = ResultTableModel::ResolvedCells;
using Scope = ResultTableModel::JsonViewScope;
using State = ResultTableModel::JsonViewState;
using Failure = std::pair<State, QString>;
ResultTableModel::CopyEvaluation evaluated(std::optional<ResultTableModel::CopySnapshot> snapshot) {
    return snapshot ? ResultTableModel::evaluateCopy(std::move(*snapshot))
                    : ResultTableModel::CopyEvaluation{{}, "no copy snapshot"};
}
ResultTableModel::JsonViewEvaluation
evaluated(std::optional<ResultTableModel::JsonViewSnapshot> snapshot) {
    return snapshot ? ResultTableModel::evaluateJsonView(std::move(*snapshot))
                    : ResultTableModel::JsonViewEvaluation{State::Invalid, {}, "no JSON snapshot"};
}
ResultColumn column(const QString& name, const QString& databaseType) {
    ResultColumn value{};
    value.name = name;
    value.databaseType = databaseType;
    return value;
}
}
class ResultFailureTextTest : public QObject {
    Q_OBJECT
  private slots:
    void copyFailuresKeepTheirExactMessages() {
        ResultTableModel model;
        const auto reason = QStringLiteral("d\u00e9cod\u00e9 %1 %2 \U0001F600");
        QVERIFY(model.setPage({column("large", "text"), column("binary", "blob"),
                               column("broken", "odd_type"), column("plain", "text")},
                              {{DeferredValue{11, 4, "text"}, DeferredValue{12, 3, "blob"},
                                UnavailableValue{"%2_type", reason}, QString("ok")}},
                              0));
        const auto failure = [&model](const QModelIndex& index,
                                      const ResolvedCells& resolved = {}) {
            return evaluated(model.copySnapshot({index, index}, 0, resolved)).error;
        };
        const auto large = model.index(0, 0);
        QCOMPARE(failure(large), QString("Large values cannot be copied from the grid. Export the "
                                         "result to copy the complete value."));
        QCOMPARE(failure(large, {{{0, 0}, QByteArray("full")}}), QString());
        QCOMPARE(failure(large, {{{0, 0}, qint64(4)}}),
                 QString("A loaded copy value has the wrong type."));
        QCOMPARE(failure(large, {{{0, 0}, QString("ful")}}),
                 QString("A loaded copy value is incomplete."));
        QCOMPARE(failure(large, {{{0, 3}, QString("ok")}}),
                 QString("A loaded copy value is invalid."));
        QCOMPARE(failure(large, {{{9, 9}, QString("ok")}}),
                 QString("A loaded copy value is invalid."));
        QCOMPARE(failure(model.index(0, 2)),
                 QString("Cannot copy unavailable %2_type value: ") + reason);
        const auto plain = model.index(0, 3);
        auto snapshot = model.copySnapshot(QItemSelection(plain, plain), 0);
        QVERIFY(snapshot);
        auto unknown = *snapshot;
        unknown.format = QStringLiteral("bogus");
        QCOMPARE(ResultTableModel::evaluateCopy(std::move(unknown)).error,
                 QString("Unknown copy format"));
        auto narrow = *snapshot;
        narrow.byteBudget = 2;
        QCOMPARE(ResultTableModel::evaluateCopy(std::move(narrow)).error,
                 QString("Copied selection exceeds the clipboard size limit."));
        auto lone = *snapshot;
        lone.rows[0][0]->original = QString(QChar(0xd800));
        QCOMPARE(ResultTableModel::evaluateCopy(std::move(lone)).error,
                 QString("A copied value is invalid."));
    }
    void jsonFailuresKeepTheirExactMessages() {
        ResultTableModel model;
        const auto reason = QStringLiteral("d\u00e9cod\u00e9 %1 \U0001F600");
        QVERIFY(model.setPage(
            {column("plain", "text"), column("broken", "odd_type")},
            {{QString("ok"), QString("fine")},
             {UnavailableValue{"%2_type", reason}, UnavailableValue{"later_type", "later"}}},
            0));
        const auto unavailable =
            QString("This row contains an unavailable %2_type value: ") + reason;
        const auto failure = [&model](Scope scope, int row, int column = 0,
                                      const ResolvedCells& resolved = {}) {
            const auto shown = evaluated(model.jsonViewSnapshot(scope, row, column, resolved));
            return Failure{shown.state, shown.error};
        };
        QCOMPARE(failure(Scope::Row, 0), (Failure{State::Ready, QString()}));
        QCOMPARE(failure(Scope::Row, 1), (Failure{State::Invalid, unavailable}));
        QCOMPARE(failure(Scope::Page, 0), (Failure{State::Invalid, unavailable}));
        QVERIFY(model.setPage({column("large", "json"), column("broken", "odd_type")},
                              {{DeferredValue{1, 2, "json"}, UnavailableValue{"odd_type", "no"}}},
                              0));
        QCOMPARE(failure(Scope::Row, 0),
                 (Failure{State::Invalid,
                          QString("Load every deferred value before viewing this row as JSON.")}));
        QCOMPARE(failure(Scope::Row, 0, 0, {{{0, 0}, QString("{}")}}),
                 (Failure{State::Invalid,
                          QString("This row contains an unavailable odd_type value: no")}));
        QCOMPARE(failure(Scope::Row, 0, 0, {{{0, 7}, QString("{}")}}),
                 (Failure{State::Invalid, QString("A loaded row value is invalid.")}));
        QCOMPARE(
            failure(Scope::Cell, 0, 1),
            (Failure{State::Unavailable, QString("This cell contains invalid JSON view input.")}));
        QVERIFY(
            model.setPage({column("fallback", "json")}, {{DeferredValue{1, 2, "json", true}}}, 0));
        QCOMPARE(failure(Scope::Cell, 0, 0),
                 (Failure{State::Unavailable, QString("This row contains an unavailable value.")}));
    }
};
QTEST_MAIN(ResultFailureTextTest)
#include "result_failure_text_test.moc"
