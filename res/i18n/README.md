# UI translations

One flat `key = "value"` TOML file per language. `build.rs` parses every `*.toml` here at build time
and embeds the values as `&'static str` (see `src/i18n/mod.rs`); nothing in this folder is read at
runtime, so the files ship only as human-readable reference.

- `en.toml` is the canonical key set: every other language must define exactly the same keys.
- Only interface chrome is translated. Command names, arguments, usage lines and console output stay
  English (see `.clinerules/50-localization.md`).
- To add a language, copy `en.toml` to `<code>.toml`, translate the values, and add the matching
  `Language` variant in `src/i18n/mod.rs`. The build fails on a missing or extra key.
