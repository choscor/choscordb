# SQL language foundation

Pure Rust editor services, independent of Qt, storage, and database drivers.

Positions are UTF-8 byte offsets, because Scintilla uses them.

- `classify` requires confirmation for DROP/TRUNCATE, UPDATE/DELETE without a WHERE at the write's own nesting level, and syntax the grammar cannot verify. Classification is a confirmation gate, not an authorization system. It cannot prove that a WHERE predicate is selective or inspect SQL executed inside server routines. Dialect syntax unsupported by this grammar may cause extra confirmations.
- UPDATE/DELETE templates deliberately leave the predicate incomplete for user review.
- The lexical boundary pass leaves unsupported or malformed syntax to the conservative confirmation gate of `classify`.
