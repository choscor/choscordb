#include "bridge/engine_adapter_p.h"

namespace choscordb {
using engine_adapter_detail::fromRust;
using engine_adapter_detail::utf8View;

int EngineAdapter::askpassExitCode() {
    return ssh_askpass_exit_code();
}
int EngineAdapter::assistantExitCode(const QString& platformDefault) {
    const auto bytes = platformDefault.toUtf8();
    return assistant_exit_code(utf8View(bytes));
}
AssistantSetup EngineAdapter::assistantSetup(const QString& program) {
    const auto bytes = program.toUtf8();
    const auto dto = assistant_setup(utf8View(bytes));
    return {fromRust(dto.claude_code), fromRust(dto.configuration)};
}
bool EngineAdapter::getAssistantEnabled(quint64 token) {
    return submitRecovery(token,
                          [this, token] { return assistant_preferences_get(*d_->engine, token); });
}
bool EngineAdapter::setAssistantEnabled(bool enabled, quint64 token) {
    return submitRecovery(token, [this, enabled, token] {
        return assistant_preferences_set(*d_->engine, enabled, token);
    });
}
bool EngineAdapter::answerAssistant(quint64 question, bool approve) {
    return assistant_answer(*d_->engine, question, approve);
}
void EngineAdapter::deliverAssistant(const BridgeEvent& event) {
    const auto& question = event.assistant_question;
    if (event.kind == "assistant_preferences")
        emit assistantEnabledReady(event.request_token, event.assistant_enabled);
    else if (event.kind == "assistant_question")
        emit assistantAsked({question.question, fromRust(question.title), fromRust(question.reason),
                             fromRust(question.sql)});
    else if (event.kind == "assistant_question_closed")
        emit assistantQuestionClosed(question.question);
    else if (event.kind == "assistant_stopped")
        emit assistantStopped(fromRust(event.error));
}
}
