#pragma once

#include <QApplication>
#include <QtTest>

#include <optional>

[[nodiscard]] inline QStringList testFunctionNames(const QMetaObject& meta) {
    static const QStringList reserved = {"initTestCase", "cleanupTestCase", "init", "cleanup"};
    QStringList names;
    for (int index = meta.methodOffset(); index < meta.methodCount(); ++index) {
        const auto method = meta.method(index);
        const auto name = QString::fromLatin1(method.name());
        if (method.methodType() == QMetaMethod::Slot && method.access() == QMetaMethod::Private &&
            method.parameterCount() == 0 &&
            method.returnMetaType() == QMetaType::fromType<void>() && !name.endsWith("_data") &&
            !reserved.contains(name))
            names << name;
    }
    return names;
}

[[nodiscard]] inline std::optional<QStringList> testShard(const QStringList& names,
                                                          const QString& shard) {
    const auto parts = shard.split('/');
    if (parts.size() != 2)
        return std::nullopt;
    const int number = parts[0].toInt();
    const int count = parts[1].toInt();
    if (number < 1 || number > count || count > names.size())
        return std::nullopt;
    QStringList selected;
    for (qsizetype index = number - 1; index < names.size(); index += count)
        selected << names[index];
    return selected;
}

template <typename Test> int runShardedTests(int argc, char** argv) {
    QApplication application(argc, argv);
    application.setAttribute(Qt::AA_Use96Dpi, true);
    auto arguments = application.arguments();
    const auto shard = qEnvironmentVariable("CHOSCORDB_TEST_SHARD");
    if (!shard.isEmpty()) {
        const auto selected = testShard(testFunctionNames(Test::staticMetaObject), shard);
        if (!selected) {
            qCritical() << "CHOSCORDB_TEST_SHARD is not a valid shard of this test:" << shard;
            return 1;
        }
        arguments << *selected;
    }
    Test test;
    return QTest::qExec(&test, arguments);
}
