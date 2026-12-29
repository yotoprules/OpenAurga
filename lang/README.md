# Translations

Each file holds one language, in the usual `.po` format: `msgid` is the English text from the code, `msgstr` the translation. All three programs use the same files.

Claude made the translations, and no native speaker has checked them all. To correct one, change its `msgstr` and open a pull request, or describe the mistake in an issue.

- Keep blanks such as `{name}` as they are. They can move to another place in the sentence.
- `python3 tools/translations.py` adds new texts from the code and takes out those that are gone. With `check` it only looks for mistakes.
- A new language needs a file here, a line in `languages!` in `crates/openaurga-text/src/lib.rs`, and one in `android/app/src/main/res/xml/locales.xml`.
- The few texts of the Windows installer are in `installer/languages.nsh`.
