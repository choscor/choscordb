#pragma once

#include "app/main_window.h"
#include "app/object_data_workspace.h"
#include "app/object_explorer.h"
#include "design_system/dialog_presentation/dialog_presentation.h"
#include "widgets/sql_editor/sql_editor.h"

#include <QAction>
#include <QMessageBox>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QTableView>
#include <QTimer>
#include <QtTest>
#include <functional>

inline void runStatement(choscordb::MainWindow& window, choscordb::SqlEditor* editor,
                         const QString& statement) {
    auto* run = window.findChild<QAction*>("runStatement");
    auto* messages = window.findChild<QPlainTextEdit*>("queryMessages");
    QTRY_VERIFY(run->isEnabled());
    messages->clear();
    editor->setText(statement);
    run->trigger();
    QTRY_VERIFY(messages->toPlainText().contains("Completed"));
}
inline void createKeyedRows(choscordb::MainWindow& window, choscordb::SqlEditor* editor) {
    runStatement(window, editor, "CREATE TABLE keyed_rows (id INTEGER PRIMARY KEY, name TEXT);");
    runStatement(window, editor, "INSERT INTO keyed_rows VALUES (1, 'before');");
}
inline void openKeyedRows(choscordb::ObjectExplorer& explorer, choscordb::ObjectDataWorkspace& data,
                          const choscordb::SqlEditor& editor) {
    explorer.installDataWidget(&data);
    QObject::connect(&explorer, &choscordb::ObjectExplorer::dataRequested, &data,
                     &choscordb::ObjectDataWorkspace::openObject);
    explorer.restoreObject(editor.connectionTarget().value_or(0), R"(["main","keyed_rows"])",
                           "keyed_rows", "table");
    explorer.selectPane(5);
    explorer.resize(960, 640);
    explorer.show();
    explorer.activateRestoredObject();
    auto* model = data.findChild<QTableView*>("objectDataResults")->model();
    QTRY_COMPARE(model->rowCount(), 1);
    QTRY_VERIFY(model->flags(model->index(0, 1)) & Qt::ItemIsEditable);
}

inline QString answerDialog(const std::function<void()>& press, const QString& choice = {}) {
    QString seen;
    QTimer poll;
    QObject::connect(&poll, &QTimer::timeout, [&] {
        auto* dialog =
            qobject_cast<QDialog*>(choscordb::design::DialogPresentation::activeDialog());
        if (!dialog || !seen.isEmpty())
            return;
        for (const auto* name : {"gridEditReview", "gridUndoReview"})
            if (dialog->findChild<QPlainTextEdit*>(name)) {
                seen = name;
                dialog->reject();
                return;
            }
        auto* box = qobject_cast<QMessageBox*>(dialog);
        seen = box ? box->text() : dialog->objectName();
        if (box)
            for (auto* button : box->buttons())
                if (button->text() == choice) {
                    button->click();
                    return;
                }
        dialog->reject();
    });
    poll.start(10);
    press();
    if (!QTest::qWaitFor([&] { return !seen.isEmpty(); }, 1000))
        return {};
    return seen;
}
inline void acceptReview(const QString& name, const std::function<void()>& press) {
    bool accepted = false;
    QTimer poll;
    QObject::connect(&poll, &QTimer::timeout, [&] {
        auto* dialog = choscordb::design::DialogPresentation::activeDialog();
        auto* accept = dialog ? dialog->findChild<QPushButton*>(name + "Apply") : nullptr;
        if (accepted || !accept)
            return;
        accepted = true;
        accept->click();
    });
    poll.start(10);
    press();
    QTRY_VERIFY(accepted);
}
