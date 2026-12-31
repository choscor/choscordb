#pragma once
#include "bridge/rust_text.h"
#include "choscordb-bridge/src/lib.rs.h"
#include <QList>
#include <QString>

namespace choscordb {
struct RunAllStatement {
    QString sql, label;
};
struct RunAllStep {
    RunAllEffectDto effect;
    RunAllStatement statement;
    QString message;
};
class RunAllState final {
  public:
    using Event = RunAllEventDto;
    using Effect = RunAllEffectDto;

    RunAllState() : run_(run_all_new()) {}

    [[nodiscard]] bool active() const { return run_all_active(*run_); }
    [[nodiscard]] bool canStop() const { return run_all_can_stop(*run_); }
    RunAllStep start(const QList<RunAllStatement>& statements) {
        rust::Vec<RunAllStatementDto> items;
        items.reserve(static_cast<size_t>(statements.size()));
        for (const auto& statement : statements)
            items.push_back(
                {bridge_detail::toRust(statement.sql), bridge_detail::toRust(statement.label)});
        return convert(run_all_start(*run_, std::move(items)));
    }
    RunAllStep report(Event event, bool stopOnError) {
        return convert(run_all_report(*run_, event, stopOnError));
    }

  private:
    static RunAllStep convert(const RunAllStepDto& step) {
        return {step.effect,
                {bridge_detail::fromRust(step.sql), bridge_detail::fromRust(step.label)},
                bridge_detail::fromRust(step.message)};
    }
    rust::Box<RustRunAll> run_;
};
}
