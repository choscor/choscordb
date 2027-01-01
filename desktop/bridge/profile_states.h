#pragma once

#include <cstdint>

namespace choscordb {
enum class ProfileOperation : uint8_t {
    Loading,
    Saving,
    Duplicating,
    Deleting,
    Connecting,
    Listed,
    Saved,
    Duplicated,
    Deleted,
    Connected,
    Failed,
    ConnectUnsubmitted,
    ConnectionClosed,
    ProfileMissing,
    ListRefreshFailed,
    FailedAfterClose
};
enum class ProfileFormState : uint8_t {
    Ready,
    Loading,
    Changing,
    ChangingToConnect,
    LoadingToConnect,
    Testing,
    Connecting
};
enum class ProfileFormEvent : uint8_t {
    Load,
    Change,
    ChangeToConnect,
    Test,
    Connect,
    Stored,
    Listed,
    Finished,
    Failed,
    Close
};
enum class ProfileTestState : uint8_t {
    Idle,
    Testing,
    Succeeded,
    Failed,
    AwaitingTrust,
    Trusting,
    Trusted
};
enum class ProfileTestEvent : uint8_t {
    Test,
    Passed,
    TestFailed,
    HostKeyUnknown,
    Approve,
    Approved,
    ApprovalFailed,
    Reject,
    Edit
};
}
