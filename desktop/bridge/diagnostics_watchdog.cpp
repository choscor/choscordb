#include "bridge/diagnostics_service.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QMetaObject>
#include <QObject>
#include <chrono>
#include <thread>

namespace choscordb {
struct DiagnosticsWatchdog::State {
    QObject* mainContext;
    DiagnosticsService* service;
    std::atomic_bool running = false;
    std::thread worker;
};
DiagnosticsWatchdog::DiagnosticsWatchdog(QObject* mainContext, DiagnosticsService* service)
    : state_(std::make_shared<State>(mainContext, service)) {}
DiagnosticsWatchdog::~DiagnosticsWatchdog() {
    stop();
}
void DiagnosticsWatchdog::start() {
    if (!state_->mainContext || !state_->service || state_->running.exchange(true))
        return;
    diagnostics_watchdog_start(state_->service->backend());
    const auto state = state_;
    try {
        const std::chrono::milliseconds tick(diagnostics_watchdog_tick_milliseconds());
        state_->worker = std::thread([state, tick] {
            while (state->running) {
                std::this_thread::sleep_for(tick);
                if (!state->running)
                    break;
                if (!diagnostics_watchdog_tick(state->service->backend()))
                    continue;
                const auto answer = [state] {
                    if (state->running)
                        diagnostics_watchdog_answer(state->service->backend());
                };
                if (!QMetaObject::invokeMethod(state->mainContext, answer, Qt::QueuedConnection))
                    diagnostics_watchdog_not_asked(state->service->backend());
            }
        });
    } catch (...) {
        state_->running = false;
    }
}
void DiagnosticsWatchdog::stop() {
    if (!state_->running.exchange(false))
        return;
    if (state_->worker.joinable())
        state_->worker.join();
}
}
