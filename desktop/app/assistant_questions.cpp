#include "app/assistant_questions.h"
#include "app/main_window.h"
#include "design_system/modal_panel/modal_panel.h"
#include "widgets/sql_review_dialog/sql_review_dialog.h"
#include <QApplication>
#include <utility>

namespace choscordb {
AssistantQuestions::AssistantQuestions(MainWindow* window, EngineAdapter* adapter)
    : QObject(window), window_(window), adapter_(adapter) {
    connect(adapter, &EngineAdapter::assistantAsked, this, &AssistantQuestions::ask);
    connect(adapter, &EngineAdapter::assistantQuestionClosed, this, &AssistantQuestions::close);
    connect(adapter, &EngineAdapter::assistantStopped, this, [this](const QString& error) {
        window_->reportFailure(tr("Could not let AI assistants connect"), error,
                               RecoveryHint::OpenPreferences);
    });
}
void AssistantQuestions::ask(const AssistantQuestion& question) {
    auto* dialog =
        createSqlReview(window_, {QStringLiteral("assistantQuestion"), question.title,
                                  tr("Close and don't run"), question.reason, question.sql,
                                  tr("Run statement"), tr("Don't run"), SqlReviewDefault::Cancel})
            .release();
    dialog->setAttribute(Qt::WA_DeleteOnClose);
    dialog_ = dialog;
    question_ = question.question;
    connect(dialog, &QDialog::finished, this, [this, id = question.question](int result) {
        if (question_ != id)
            return;
        question_ = 0;
        if (adapter_)
            adapter_->answerAssistant(id, result == QDialog::Accepted);
    });
    dialog->open();
    QApplication::alert(window_);
}
void AssistantQuestions::close(quint64 question) {
    if (question_ != question)
        return;
    question_ = 0;
    if (dialog_)
        dialog_->reject();
    window_->reportNotice(tr("The assistant's question closed. The statement did not run."));
}
}
