#include "bridge/engine_adapter_p.h"

namespace choscordb::engine_adapter_detail {
Presentation fromDto(const PresentationDto& dto) {
    Presentation shown{static_cast<Tone>(dto.tone),
                       dto.busy,
                       static_cast<PanelBody>(dto.body),
                       static_cast<ResultPane>(dto.pane),
                       static_cast<RowRetry>(dto.retry),
                       fromRust(dto.message),
                       std::nullopt,
                       {}};
    if (dto.has_toast) {
        shown.toast = fromRust(dto.toast);
        shown.toastTitle = fromRust(dto.toast_title);
        shown.toastTone = static_cast<ToastTone>(dto.toast_variant);
    }
    return shown;
}
SqlGate gateFrom(const SqlGateDto& dto) {
    const auto decision = fromRust(dto.decision);
    return {decision == QStringLiteral("run")       ? SqlGateDecision::Run
            : decision == QStringLiteral("confirm") ? SqlGateDecision::Confirm
                                                    : SqlGateDecision::Reject,
            fromRust(dto.title), fromRust(dto.message), fromRust(dto.accept)};
}
}

namespace choscordb {
using namespace engine_adapter_detail;
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Closed);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Estimating);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Estimated);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Unplanned);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Measuring);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Stopping);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Measured);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Stopped);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Failed);
CHOSCORDB_SAME_ENUMERATOR(PlanPhase, PlanPhaseDto, Lost);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Open);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Planned);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, PlanFailed);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Measure);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Finish);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Fail);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Stop);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Disconnect);
CHOSCORDB_SAME_ENUMERATOR(PlanEvent, PlanEventDto, Close);
namespace {
PlanMeasureDto measureDto(const PlanMeasure& request) {
    return {toRust(request.statement), toRust(request.driver), toRust(request.sqlMode),
            toRust(request.safety)};
}
}
Presentation EngineAdapter::planPresentation(PlanPhase phase, const QString& detail) {
    const auto bytes = detail.toUtf8();
    return fromDto(plan_presentation(static_cast<PlanPhaseDto>(phase), utf8View(bytes)));
}
Transition<PlanPhase> EngineAdapter::planTransition(PlanPhase phase, PlanEvent event) {
    return fromDto<PlanPhase>(
        plan_transition(static_cast<PlanPhaseDto>(phase), static_cast<PlanEventDto>(event)));
}
bool EngineAdapter::explain(quint64 connection, const QString& driver, const QString& statement,
                            quint64 requestToken, QString* error) {
    const auto reply = choscordb::explain(*d_->engine, connection, toRust(driver),
                                          toRust(statement), requestToken);
    if (!reply.accepted && error)
        *error = fromRust(reply.error);
    return reply.accepted;
}
SqlGate EngineAdapter::planMeasureOffer(quint64 connection, const PlanMeasure& request) const {
    return gateFrom(plan_measure_offer(*d_->engine, connection, measureDto(request)));
}
QString EngineAdapter::measurePlan(quint64 connection, const PlanMeasure& request, bool confirmed,
                                   const QueryPreferences& preferences, quint64 requestToken) {
    const auto reply = measure_plan(*d_->engine, connection, measureDto(request), confirmed,
                                    quint64(preferences.timeoutSeconds) * 1000, requestToken);
    return reply.accepted ? QString() : fromRust(reply.error);
}
void EngineAdapter::stopPlan(quint64 connection, quint64 requestToken) {
    stop_plan(*d_->engine, connection, requestToken);
}
}
