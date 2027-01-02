use crate::ffi;
use choscordb_core::EventSignal;
use std::{
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

#[derive(Default)]
struct Reports {
    pending: Option<String>,
    listeners: Vec<Weak<EventSignal>>,
}

static REPORTS: Mutex<Reports> = Mutex::new(Reports {
    pending: None,
    listeners: Vec::new(),
});

fn reports() -> MutexGuard<'static, Reports> {
    REPORTS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn listen(signal: &Arc<EventSignal>) {
    let mut reports = reports();
    reports
        .listeners
        .retain(|listener| listener.strong_count() > 0);
    reports.listeners.push(Arc::downgrade(signal));
}

pub(crate) fn take_event() -> Option<ffi::BridgeEvent> {
    let error = reports().pending.take()?;
    Some(ffi::BridgeEvent {
        kind: "internal_fault".into(),
        error,
        ..Default::default()
    })
}

pub(crate) struct Fault {
    message: String,
}

impl Fault {
    fn in_operation(operation: &str) -> Self {
        Self {
            message: format!(
                "ChoscorDB stopped this action because of an internal fault. The app still runs. \
                 Try again. If the fault continues, save your work and start ChoscorDB again. \
                 [Fault: {operation}]"
            ),
        }
    }

    fn report(self) {
        let listeners: Vec<_> = {
            let mut reports = reports();
            reports.pending = Some(self.message);
            reports.listeners.iter().filter_map(Weak::upgrade).collect()
        };
        for listener in listeners {
            listener.raise();
        }
    }
}

pub(crate) trait AfterFault {
    fn after_fault(fault: Fault) -> Self;
}

pub(crate) fn guard<T: AfterFault>(operation: &str, work: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| T::after_fault(Fault::in_operation(operation)))
}

pub(crate) fn guard_error_text(operation: &str, work: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Fault::in_operation(operation).message)
}

pub fn internal_fault_fixture() -> bool {
    resume_unwind(Box::new("fixture"))
}

macro_rules! returns_the_fault {
    ($field:ident: $($ty:ident),* $(,)?) => {
        $(impl AfterFault for ffi::$ty {
            fn after_fault(fault: Fault) -> Self {
                Self { $field: fault.message, ..Default::default() }
            }
        })*
    };
}

macro_rules! reports_the_fault {
    ($($ty:ty),* $(,)?) => {
        $(impl AfterFault for $ty {
            fn after_fault(fault: Fault) -> Self {
                fault.report();
                Self::default()
            }
        })*
    };
}

returns_the_fault!(error:
    CopyResultDto, DataDirectoryDto, DatabaseActionPlanDto, DeferredAssemblyDto, DiagnosticClearDto,
    DiagnosticExportDto, DocumentIoResultDto, DocumentPathStatusDto, ExportTransitionDto, GridEditReviewDto,
    GridEditTransitionDto, GridPastePlanDto, GridSetValueDto, GridTemporalTextDto,
    HiddenColumnsToggleDto, JsonViewResultDto, ObjectActionStatementDto, ObjectScriptDto,
    PanelTransitionDto, ParsedGridEditValueDto, PdfPageDto, PinLoadDto, PinSaveDto,
    PinTransitionDto, PlanTransitionDto, PreviewCaptureResultDto, ProfileDatabaseDto, DataFileDto, ProfileFormTransitionDto, ProfileTestTransitionDto,
    ProfileUrlDto, ConnectionImportDto,
    QueryTransitionDto, QuickFilterCompositionDto, ResultFilterDraftDto, ResultSortToggleDto,
    SavedSqlListingDto, SavedSqlMoveDto, SavedSqlPathDto, SqlParameterResultDto, SqlPlanDto, SqlTemplateResultDto,
    SqlTextEditDto, StatementPlanDto, StructureGridDto, StructureGridEditResultDto,
    StructurePlanDto, Submit, TableImportPreviewDto, TableImportReviewDto, TextMatchDto,
    TextReplacementDto, UpdateCheckDto, UpdateConsentDto, UpdateDownloadDto, UpdateHelperDto,
    UpdateInstallDto, UpdateFlowStepDto, ValueChunkStepDto, ValueCollectionStepDto,
);
returns_the_fault!(unavailable: BackupFormDto);
returns_the_fault!(message: ObjectLookupStepDto, GraphReportDto, QuickHistoryStepDto, StartScreenDto);
returns_the_fault!(reason: GridEditabilityDto);

reports_the_fault!(
    (),
    bool,
    i32,
    u16,
    u32,
    u64,
    String,
    ffi::AppearanceLayoutDto,
    ffi::AppearanceStatusDto,
    ffi::AssistantSetupDto,
    ffi::CacheUsageDto,
    ffi::CompletionLimitsDto,
    ffi::CompletionReplyDto,
    ffi::DiagnosticSummaryDto,
    ffi::DriverWorkflowDto,
    ffi::EditorPreferenceLimitsDto,
    ffi::ForeignKeyPredicateDto,
    ffi::GridTemporalStartDto,
    ffi::GridHistoryLabelsDto,
    ffi::GridHistoryRecordDto,
    ffi::HistoryPolicyDto,
    ffi::HistoryPreviewDto,
    ffi::MemoryUsageDto,
    ffi::MigrationFormDto,
    ffi::NavigatorSearchSummaryDto,
    ffi::NavigatorVisitDto,
    ffi::ObjectDisplayDto,
    ffi::ObjectKindTraitsDto,
    ffi::ObjectTabContextDto,
    ffi::PanelObservationDto,
    ffi::PinChangeDto,
    ffi::PresentationDto,
    ffi::ProfileCredentialsDto,
    ffi::ProfileDriverFormDto,
    ffi::ProfileDto,
    ffi::ProfileHeldSecretsDto,
    ffi::ProfileTagOptionsDto,
    ffi::QueryPreferenceLimitsDto,
    ffi::QueryStateDto,
    ffi::QuickSearchLimitsDto,
    ffi::QuickSearchPlanDto,
    ffi::ResultExportErrorsDto,
    ffi::RowLimitDto,
    ffi::RowStatusDto,
    ffi::SecretPromptDto,
    ffi::SqlRange,
    ffi::BackupProblemDto,
    ffi::TableExportErrorDto,
    ffi::TableExportRequestDto,
    ffi::TableImportRequestDto,
    ffi::TextLimitsDto,
    ffi::TruncateTraitsDto,
    ffi::UpdateConsentRestoreDto,
    ffi::UpdateProgressDto,
    ffi::ValueRequestDto,
    ffi::ValueWindowViewDto,
    ffi::ValuePreviewDto,
    ffi::ValuePreviewRowsDto,
);

impl<T> AfterFault for Vec<T> {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        Self::new()
    }
}

macro_rules! boxes_a_default_after_reporting {
    ($($ty:ident),* $(,)?) => {
        $(impl AfterFault for Box<crate::$ty> {
            fn after_fault(fault: Fault) -> Self {
                fault.report();
                Self::new(crate::$ty::default())
            }
        })*
    };
}

boxes_a_default_after_reporting!(
    CompletionCatalog,
    DiagnosticCancellation,
    EventWaiter,
    QuickSearchQuery,
    RustDeferredAssembler,
    RustDiagnostics,
    RustCompletionBudget,
    RustGridHistory,
    RustAppearanceSession,
    RustEditorScan,
    RustUpdateConsent,
    RustUpdateFlow,
    RustValueCollection,
    RustValueWindow,
    RustNavigatorSearch,
    RustObjectLookup,
    TextFilterQuery,
    TextFinderQuery,
);

impl AfterFault for Box<crate::OpenedConnectionImport> {
    fn after_fault(fault: Fault) -> Self {
        Self::new(crate::OpenedConnectionImport::failed(fault.message))
    }
}

impl AfterFault for Box<crate::RustReviewedEdits> {
    fn after_fault(fault: Fault) -> Self {
        Self::new(crate::RustReviewedEdits::failed(fault.message))
    }
}

impl AfterFault for ffi::ObjectTabPlace {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        Self::OtherConnection
    }
}

impl AfterFault for Box<crate::BridgeEngine> {
    fn after_fault(fault: Fault) -> Self {
        Self::new(crate::BridgeEngine {
            error: fault.message,
            ..Default::default()
        })
    }
}

impl AfterFault for Box<crate::RustUpdateSession> {
    fn after_fault(fault: Fault) -> Self {
        Self::new(crate::RustUpdateSession::unavailable(fault.message))
    }
}

impl AfterFault for ffi::ObjectActionRefusalDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            message: fault.message,
            failed: true,
        }
    }
}

impl AfterFault for ffi::SqlFileReportDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            message: fault.message,
            failed: true,
        }
    }
}

impl AfterFault for ffi::AppearanceStepDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            warning_changed: true,
            warning: fault.message,
            ..Default::default()
        }
    }
}

impl AfterFault for ffi::UpdateDownloadEndDto {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        Self::Failed
    }
}

impl AfterFault for ffi::EditorLineDto {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        Self::Stop
    }
}

impl AfterFault for ffi::RecoveryHintDto {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        Self::ReportFault
    }
}

impl AfterFault for Box<crate::workspace_recovery::RustWorkspaceRecovery> {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        crate::workspace_recovery::workspace_recovery_new()
    }
}

impl AfterFault for ffi::RecoveryStepDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            allowed: false,
            effect: ffi::RecoveryEffectDto::None,
            error: fault.message,
        }
    }
}

impl AfterFault for Box<crate::row_panel::RustRowPanel> {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        crate::row_panel::row_panel_new()
    }
}

impl AfterFault for Box<crate::related_rows::RustRelatedRows> {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        crate::related_rows::related_rows_new()
    }
}

impl AfterFault for ffi::RelatedRowsStepDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            effect: ffi::RelatedRowsEffectDto::None,
            token: 0,
            error: fault.message,
        }
    }
}

impl AfterFault for ffi::RowPanelStepDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            allowed: false,
            effect: ffi::RowPanelEffectDto::None,
            error: fault.message,
        }
    }
}

impl AfterFault for ffi::RecoveryStatusDto {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        Self {
            restored: false,
            editable: false,
            closing: false,
            can_close: false,
        }
    }
}

impl AfterFault for ffi::DriverEngineDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            required: true,
            failed: true,
            text: fault.message,
            ..Default::default()
        }
    }
}

impl AfterFault for ffi::ProfileFieldErrorDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            field: "name".into(),
            message: fault.message,
        }
    }
}

impl AfterFault for Box<crate::run_all::RustRunAll> {
    fn after_fault(fault: Fault) -> Self {
        fault.report();
        crate::run_all::run_all_new()
    }
}

impl AfterFault for ffi::RunAllStepDto {
    fn after_fault(fault: Fault) -> Self {
        crate::run_all::refused(fault.message)
    }
}

impl AfterFault for ffi::TransactionGuardDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            apply_edits: fault.message,
        }
    }
}

impl AfterFault for ffi::AppliedReportDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            title: fault.message,
            text: String::new(),
        }
    }
}

impl AfterFault for ffi::GridUndoRuleDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            offered: false,
            refusal: fault.message,
        }
    }
}

impl AfterFault for ffi::ClosingQuestionDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            text: fault.message,
            action: "Continue".into(),
        }
    }
}

impl AfterFault for ffi::SqlGateDto {
    fn after_fault(fault: Fault) -> Self {
        Self {
            decision: "reject".into(),
            message: fault.message,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAULT: &str = "[Fault: work]";

    fn failing<T>() -> T {
        resume_unwind(Box::new("fixture"))
    }

    #[test]
    fn a_result_passes_through_the_guard() {
        assert_eq!(guard("work", || 7_u32), 7);
        assert_eq!(guard_error_text("work", String::new), "");
    }

    #[test]
    fn a_fault_never_looks_like_success() {
        let submit: ffi::Submit = guard("work", failing);
        assert!(!submit.accepted && submit.error.ends_with(FAULT));
        assert!(guard_error_text("work", failing).ends_with(FAULT));
        let engine: Box<crate::BridgeEngine> = guard("work", failing);
        assert!(crate::initialization_error(&engine).ends_with(FAULT));
    }

    #[test]
    fn a_fault_in_a_safety_check_stops_the_sql() {
        let gate: ffi::SqlGateDto = guard("work", failing);
        assert_eq!(gate.decision, "reject");
        assert!(gate.message.ends_with(FAULT));
        let step: ffi::RunAllStepDto = guard("work", failing);
        assert!(step.effect == ffi::RunAllEffectDto::Refused && step.message.ends_with(FAULT));
        let open: ffi::TransactionGuardDto = guard("work", failing);
        assert!(open.apply_edits.ends_with(FAULT));
    }

    #[test]
    fn a_result_without_an_error_field_wakes_the_app_with_one_report() {
        let signal = Arc::<EventSignal>::default();
        listen(&signal);
        let first: ffi::SqlRange = guard("first", failing);
        let second: Vec<ffi::CodeLabelDto> = guard("work", failing);
        assert!(!first.valid && second.is_empty());
        assert!(signal.wait());
        let event = take_event().unwrap();
        assert_eq!(event.kind, "internal_fault");
        assert!(event.error.ends_with(FAULT));
        assert!(take_event().is_none());
    }
}
