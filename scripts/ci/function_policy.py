#!/usr/bin/env python3

from fnmatch import fnmatch
from pathlib import Path

from function_scan import cpp_functions, rust_functions
from ratchet import ROOT, Kind, Measure, Ratchet
from source_mask import desktop_files, rust_library_files

MAX_LINES = 60
MAX_COMPLEXITY = 15
DATA_SAFETY_FILES = (
    "crates/core/src/actor/backup.rs",
    "crates/core/src/actor/migration_session.rs",
    "crates/core/src/actor/migration_source.rs",
    "crates/core/src/actor/migration_target.rs",
    "crates/core/src/actor/table_import.rs",
    "crates/core/src/backup.rs",
    "crates/core/src/backup_machine.rs",
    "crates/core/src/database_action.rs",
    "crates/core/src/actor/sql_file.rs",
    "crates/core/src/edit_outcome.rs",
    "crates/core/src/grid_edit_machine.rs",
    "crates/core/src/grid_history.rs",
    "crates/core/src/grid_paste.rs",
    "crates/core/src/jobs.rs",
    "crates/core/src/migration.rs",
    "crates/core/src/migration/*.rs",
    "crates/core/src/migration_machine.rs",
    "crates/core/src/object_action.rs",
    "crates/core/src/recovery.rs",
    "crates/core/src/recovery_machine.rs",
    "crates/core/src/run_all_machine.rs",
    "crates/core/src/sql_file.rs",
    "crates/core/src/table_import.rs",
    "crates/driver-*/src/editing.rs",
    "crates/driver-api/src/bootstrap_transaction.rs",
    "crates/driver-api/src/edit_query.rs",
    "crates/driver-api/src/edit_value.rs",
    "crates/driver-api/src/grid_edit.rs",
    "crates/driver-api/src/grid_set_value.rs",
    "crates/driver-api/src/row_import.rs",
    "crates/driver-api/src/structure_edit.rs",
    "crates/driver-api/src/transaction.rs",
    "crates/sql-language/src/reads_only.rs",
    "crates/sql-language/src/safety.rs",
    "crates/sql-language/src/scanner.rs",
    "crates/sql-language/src/script.rs",
    "crates/sql-language/src/statement_plan.rs",
    "crates/storage/src/workspace_update.rs",
)


__all__ = ["DATA_SAFETY_FILES", "POLICY", "ROOT"]


def changes_data(path):
    return any(fnmatch(path, pattern) for pattern in DATA_SAFETY_FILES)


def census(root):
    measured = {}
    sources = [
        *((path, rust_functions(code)) for path, code in rust_library_files(root)),
        *((path, cpp_functions(code)) for path, code in desktop_files(root)),
    ]
    for path, functions in sources:
        for function in functions:
            values = {"lines": (function.lines, MAX_LINES)}
            if changes_data(path):
                values["complexity"] = (function.complexity, MAX_COMPLEXITY)
            for kind, (value, limit) in values.items():
                if value > limit:
                    measured.setdefault(path, {})[f"{function.name} {kind}"] = Measure(
                        value, (function.line,)
                    )
    return measured


POLICY = Ratchet(
    title="Function policy",
    description="Limit the length of each function, and the complexity of code that can change or lose data.",
    failure="A function is over its limit, or the baseline is higher than the code.",
    baseline=Path(__file__).with_name("function_policy_baseline.json"),
    kinds={
        "lines": Kind(
            "long function",
            "split it into functions with one responsibility each",
            MAX_LINES,
        ),
        "complexity": Kind(
            "complex function in code that can change or lose data",
            "move branches into named functions or a table",
            MAX_COMPLEXITY,
        ),
    },
    measure=census,
)

if __name__ == "__main__":
    raise SystemExit(POLICY.main())
