# Localization (STRICT)

The interface is translated; the command language never is.

## Commands are always English

- **Command verbs, arguments, usage lines, `CommandError` text, every console log line and
  `docs/commands.md` stay English in every language.** They are not translatable strings and must
  never be moved into a translation file.
- The `language` command and the `Language` settings tab change only the *interface chrome*: menu
  labels, dialog titles, tab names, field labels, buttons and the console prompt hint.
- A command that manipulates language state still speaks English: `language` prints
  `language en` / `language fr`, and the settings dialog records that same English line on `OK`.

## Translations are compile-time only

- One flat `key = "value"` TOML file per language lives in `res/i18n/<code>.toml`. `build.rs`
  parses them at build time and writes `$OUT_DIR/translations.rs` as `static Translations` tables of
  `&'static str`; `src/i18n/mod.rs` `include!`s it.
- **Never** read, parse or look up a translation at runtime: no `HashMap` lookups, no file I/O, no
  `format!` in a draw path. Selecting a language is one `match` returning a `&'static Translations`;
  reading a string is a struct-field load.
- Editing `res/i18n/*.toml` triggers a rebuild through `cargo:rerun-if-changed=res/i18n`.

## Adding or changing a language

1. Add `res/i18n/<code>.toml` with exactly the keys of `en.toml` (the canonical set; a missing or
   extra key fails the build).
2. Add a variant to `Language` in `src/i18n/mod.rs`, list it in `Language::ALL`, extend
   `code`/`label`/`english_name` and `Language::translations`.
3. `docs/commands.md` and the debug emptiness check (`i18n::validate`) cover the rest.

## Reference

- `docs/i18n.md` describes the mechanism for users; `docs/commands.md` documents the `language`
  command and the `Language` tab binding.
