# Translations

CraftLink writes its strings in **English** in the code and translates them on
the fly to the active language. The catalogues live here:

| File | Language | Status |
|---|---|---|
| `es.tsv` | Spanish | Complete |

English is the source language: it needs no file, because it is what is written
in `src/*.rs`.

## Format

One line per string, with two columns separated by a tab:

```text
source text<TAB>translation
```

- Empty lines and lines starting with `#` are ignored.
- Newlines, tabs and backslashes are written as `\n`, `\t`, `\r`, `\\` and
  `\"`, as in Rust.
- `format!` placeholders (`{}`, `{:.1}`, `{name}`) are copied **as is** and
  **in the same order** as in the original. The engine puts the values back in
  place when translating an already-built line, so reordering them makes that
  line stay in English.

## Adding a language

1. Copy `es.tsv` to `<code>.tsv` (`fr.tsv`, `de.tsv`…) and translate the second
   column. The code is ISO 639-1, lower case.
2. Add an entry to `IDIOMAS` in `src/i18n.rs`:

   ```rust
   Idioma {
       codigo: "fr",
       nombre: "Français",
       textos: Some(include_str!("../locales/fr.tsv")),
   },
   ```

   The order of `IDIOMAS` is what the user sees in the window menu.
3. `cargo test`. The `i18n::pruebas` tests check that:
   - every call to `t!`, `tf!`, `emit!` and `emit_err!` has a translation;
   - no entry the code does not use is left over;
   - there are no duplicate keys or empty columns;
   - the `{}` placeholders of each translation match those of the original.

   If something is missing, the test says exactly which string and in which
   file.

No need to touch the window or the console: the globe menu and the `language`
command are built from `IDIOMAS`.

## Where the strings are

- `t!("text")`: fixed interface or message text.
- `tf!("text with {}", value)`: text with data.
- `emit!` / `emit_err!`: log lines; they translate their template on their own,
  so the text only has to be in the catalogue.

Code comments and type and function names stay in Spanish: they are
documentation for whoever maintains the project, not interface.
