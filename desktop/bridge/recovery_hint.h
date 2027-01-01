#pragma once

#include <cstdint>

namespace choscordb {
enum class RecoveryHint : uint8_t {
    Retry,
    RetryQuery,
    RefineOrRetry,
    Refresh,
    ActivatePin,
    RetryFromNavigator,
    RetryFromHistory,
    OpenPreferences,
    RetryOrResetAppearance,
    RetryAppearanceBeforeSave,
    RestoreConnection,
    RefreshNavigator,
    CheckConnection,
    ReconnectAndRefresh,
    RetryRecovery,
    RetryConnection,
    InspectSshServer,
    UseApprovedKey,
    RetryApproval,
    ReconnectManually,
    ReconnectAndRefreshNavigator,
    CheckFile,
    CheckValue,
    CheckCredentials,
    CheckSsl,
    CheckNetwork,
    ChooseSupported,
    ReduceWork,
    CorrectQuery,
    CheckDataFirst,
    CheckProfile,
    CorrectChanges,
    CorrectImport,
    CorrectSqlFile,
    ReconnectThenRetry,
    ReportFault,
};
}
