# Ignored Directories and files

- Do not read, search, edit, or run commands against `memory-bank/roadmap.md`.
- **Never read or scan `target/`**: it is Cargo's build output (debug/release artifacts, `bevy_dylib.dll`
  + its `.pdb`, incremental caches - hundreds of MB, zero source). Build facts come from running
  `cargo`, not from files in `target/`.
- **Never read or scan `Cargo.lock`** (~5 200 lines / 130 KB of generated resolution data). It is not
  source: dependency facts live in `Cargo.toml`, and a resolved version is obtained by asking
  `cargo tree` / `cargo metadata`, never by reading the lock file.
- **Scan roots**: recursive listings, globs and regex searches start at `src/`, `res/`, `docs/` or
  `memory-bank/` - never at the workspace root without an exclude filter - and generated artifacts
  (`target/`, `*.pdb`, `*.log`, `*.bk`) are never part of a result set.

