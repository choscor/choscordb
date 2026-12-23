This is `mysql_async` 0.37.1 from crates.io, with its upstream license files.
The upstream `tests` directory and its two manifest entries are not here.

The local delta makes the client examine replies more strictly. A reply that is
not valid becomes a typed error, and the application can connect again. The
delta is in `src/conn/mod.rs` and `src/conn/routines/helpers.rs`.

Remove this copy when an upstream release makes the same checks.
