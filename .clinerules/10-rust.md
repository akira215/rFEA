# Rust Development Rules

## Build & Verification Workflow
- **Fast Feedback Loop:** Run `cargo check --all-targets` after making edits to catch borrow-checker and type errors quickly without full binary codegen.
- **Lints & Formatting:** Before finishing a task, run `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`. Fix all warnings.
- **Testing:** Run `cargo test` for any modified modules. Keep unit tests in a `#[cfg(test)] mod tests` block at the bottom of the file, and integration tests in `tests/`.
- **Cargo Management:** Use `cargo add <crate>` to add dependencies instead of manually editing `Cargo.toml` so latest compatible versions and features are resolved properly.

## Idiomatic Rust & Safety
- **Error Handling:** Never use `.unwrap()` or `.expect()` in production/library paths. Propagate errors with `?`, using `thiserror` for library error enums and `anyhow` for binary/application error handling.
- **Ownership & Borrowing:** Prefer borrowing (`&T`, `&mut T`, `&str`, `&[T]`) over `.clone()` unless ownership is strictly required. Avoid fighting the borrow checker with `Rc<RefCell<T>>` or `Arc<Mutex<T>>` unless shared mutable state is genuinely needed.
- **Modern Idioms:** Use `let-else` statements, `if let`, and `while let` instead of deeply nested `match` blocks. Prefer iterator chains (`.iter().filter_map(...)`) over manual index loops.
- **Unsafe Code:** Do not write `unsafe` blocks unless explicitly instructed. If required, add a `// SAFETY:` comment explaining why invariants are upheld.

## Architecture & Performance
- **Type-Driven Design:** Use enums and the type state pattern to make invalid states unrepresentable at compile time.
- **Zero-Cost Abstractions:** Prefer generics (static dispatch) in hot paths and `dyn Trait` (dynamic dispatch) only when heterogeneous collections or compile-time reduction are needed.
- **Thin Entrypoints:** Keep `src/main.rs` minimal; expose core logic through `src/lib.rs` and modular files with explicit visibility (`pub(crate)` by default, `pub` only for public APIs).
- **Documentation:** Add `///` doc comments (including `# Errors` and `# Panics` sections where applicable) to all public items.

## Cline Behavior & File Management
- **Incremental Edits:** Prefer `replace_in_file` for targeted changes over rewriting entire files with `write_to_file`.
- **Compiler Errors:** When fixing `rustc` errors, read the full diagnostic output (including `help:` and `note:` lines) before modifying code. Do not silence warnings with `#[allow(...)]` unless justified.
- **Dependencies:** Before adding a new crate, check `Cargo.toml` to see if an existing dependency already provides the functionality.
