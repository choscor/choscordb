#include "bridge/engine_adapter_p.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QCoreApplication>
#include <QEvent>
#include <QThread>
#include <memory>
#include <utility>
#include <vector>
namespace choscordb {
using engine_adapter_detail::fromRust;
namespace {
QEvent::Type eventsReadyType() {
    static const auto type = QEvent::Type(QEvent::registerEventType());
    return type;
}
}
void EngineAdapter::waitForEvents() {
    d_->waiting.reset(QThread::create([this, waiter = &*d_->waiter] {
        while (wait_for_events(*waiter))
            QCoreApplication::postEvent(this, new QEvent(eventsReadyType()), Qt::LowEventPriority);
    }));
    d_->waiting->setObjectName(QStringLiteral("engineEvents"));
    d_->waiting->start();
}
void EngineAdapter::drainEvents() {
    std::vector<quint64> transfers;
    {
        auto events = drain_events(*d_->engine);
        for (auto& event : events) {
            if (event.kind == "internal_fault") {
                emit internalFault(fromRust(event.error));
                continue;
            }
            if (event.has_lease) {
                transfers.push_back(event.lease_id);
                d_->transfers.insert(event.lease_id,
                                     {event.reserved_bytes, std::nullopt, false, false});
            }
            const auto owned = std::make_shared<const BridgeEvent>(std::move(event));
            const auto outer = std::exchange(d_->dispatching, owned);
            emit eventReady(*owned);
            d_->dispatching = outer;
        }
    }
    for (const auto id : transfers) {
        const auto transfer = d_->transfers.take(id);
        if (transfer.retainedWhole && !transfer.released)
            continue;
        if (transfer.retainedPayload && !transfer.released) {
            auto result = shrink_page_lease(*d_->engine, id, *transfer.retainedPayload);
            if (!result.accepted)
                emit commandFailed(fromRust(result.error));
        } else {
            auto result = release_page_lease(*d_->engine, id);
            if (!result.accepted)
                emit commandFailed(fromRust(result.error));
        }
    }
}
bool EngineAdapter::event(QEvent* event) {
    if (event->type() != eventsReadyType())
        return QObject::event(event);
    drainEvents();
    return true;
}
}
