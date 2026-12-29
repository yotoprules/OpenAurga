//! Shows texts in the user's language.
//!
//! The code holds the English texts, and [`t`] and [`tf!`] look up what they are in the language that is in use.
//! The translations are in the folder `lang`, in the format of gettext. A text without one stays English.
//! `tools/translations.py` finds the texts in the code and brings those files up to date.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

pub struct Language {
    /// As in the names of locales.
    pub code: &'static str,
    /// What its speakers call it.
    pub name: &'static str,
    file: &'static str,
}

macro_rules! languages {
    ($($code:literal $name:literal),*) => {
        &[Language { code: "en", name: "English", file: "" }, $(Language { code: $code, name: $name, file: include_str!(concat!("../../../lang/", $code, ".po")) }),*]
    };
}

/// English comes first, because the texts in the code are English.
// Not a constant, which would put all the files into the program once for every use.
pub static LANGUAGES: &[Language] = languages!(
    "de" "Deutsch",
    "es" "Español",
    "fr" "Français",
    "it" "Italiano",
    "pt" "Português",
    "zh-Hans" "简体中文",
    "zh-Hant" "繁體中文",
    "ja" "日本語",
    "ko" "한국어",
    "ar" "العربية",
    "ru" "Русский",
    "uk" "Українська",
    "pl" "Polski",
    "nl" "Nederlands",
    "tr" "Türkçe",
    "vi" "Tiếng Việt",
    "id" "Bahasa Indonesia",
    "hi" "हिन्दी"
);

type Table = HashMap<&'static str, &'static str>;

static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn table(i: usize) -> &'static Table {
    static TABLES: [OnceLock<Table>; LANGUAGES.len()] = [const { OnceLock::new() }; LANGUAGES.len()];
    TABLES[i].get_or_init(|| {
        let keep = |s: String| &*s.leak();
        read(LANGUAGES[i].file).into_iter().map(|(english, own)| (keep(english), keep(own))).collect()
    })
}

/// The pairs in a gettext file that have a translation.
fn read(file: &str) -> Vec<(String, String)> {
    let mut all = Vec::new();
    let (mut id, mut own) = (String::new(), String::new());
    let mut in_id = false;
    for line in file.lines().chain(["msgid \"\""]) {
        let line = line.trim();
        let rest = if let Some(rest) = line.strip_prefix("msgid ") {
            let pair = (std::mem::take(&mut id), std::mem::take(&mut own));
            // The entry without a text holds facts about the file.
            if !pair.0.is_empty() && !pair.1.is_empty() {
                all.push(pair);
            }
            in_id = true;
            rest
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            in_id = false;
            rest
        } else {
            line
        };
        let Some(text) = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')) else { continue };
        let to = if in_id { &mut id } else { &mut own };
        let mut letters = text.chars();
        while let Some(c) = letters.next() {
            to.push(match c {
                '\\' => match letters.next() {
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some(c) => c,
                    None => break,
                },
                c => c,
            });
        }
    }
    all
}

/// Which of [`LANGUAGES`] fits a locale such as `de_AT.UTF-8`, `zh-Hant-HK` or `pt-BR`.
fn fitting(locale: &str) -> Option<usize> {
    let locale = locale.split(['.', '@']).next().unwrap_or_default().to_lowercase();
    let mut parts = locale.split(['-', '_']);
    let first = parts.next()?;
    let code = match first {
        // The script says more than the country, and comes before it.
        "zh" => match parts.next() {
            Some("hant" | "tw" | "hk" | "mo") => "zh-Hant",
            _ => "zh-Hans",
        },
        // What older versions of Java and Android say.
        "in" => "id",
        other => other,
    };
    LANGUAGES.iter().position(|l| l.code == code)
}

/// Uses the language with the code `choice`, or if there is none, the first one that fits the user's `locales`.
pub fn set(choice: &str, locales: &[String]) {
    let chosen = LANGUAGES.iter().position(|l| l.code == choice);
    let i = chosen.or_else(|| locales.iter().find_map(|l| fitting(l))).unwrap_or(0);
    CURRENT.store(i, Relaxed);
}

/// The language in use.
pub fn current() -> &'static Language {
    &LANGUAGES[CURRENT.load(Relaxed)]
}

pub fn right_to_left() -> bool {
    current().code == "ar"
}

/// The texts of the language in use, in pairs of the English one and its translation.
pub fn pairs() -> impl Iterator<Item = (&'static str, &'static str)> {
    table(CURRENT.load(Relaxed)).iter().map(|(a, b)| (*a, *b))
}

/// An English text in the language in use.
pub fn t(english: &'static str) -> &'static str {
    match CURRENT.load(Relaxed) {
        0 => english,
        i => table(i).get(english).copied().unwrap_or(english),
    }
}

/// Marks a text that the code keeps in English and only passes to [`t`] later.
pub const fn mark(english: &'static str) -> &'static str {
    english
}

/// Puts values in the place of their names in braces.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find('}').map_or(rest.len(), |e| e + 1);
        let name = rest[..end].trim_matches(['{', '}']);
        match values.iter().find(|v| v.0 == name) {
            Some((_, v)) => out.push_str(&v.to_string()),
            None => out.push_str(&rest[..end]),
        }
        rest = &rest[end..];
    }
    out + rest
}

/// Like [`t`], with values in it: `tf!("Build {n}", n)`, or `tf!("Build {n}", n = info.build)`.
#[macro_export]
macro_rules! tf {
    ($text:literal $(, $name:ident $(= $value:expr)?)* $(,)?) => {
        $crate::fill($crate::t($text), &[$((stringify!($name), &$crate::tf!(@ $name $($value)?) as &dyn std::fmt::Display)),*])
    };
    (@ $name:ident $value:expr) => { $value };
    (@ $name:ident) => { $name };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_files() {
        let file = "# a note\nmsgid \"\"\nmsgstr \"\"\n\"Language: de\\n\"\n\nmsgid \"A \\\"b\\\"\\n\"\n\"c\"\nmsgstr \"Ä\\tö\"\n\nmsgid \"none\"\nmsgstr \"\"\n";
        assert_eq!(read(file), [("A \"b\"\nc".into(), "Ä\tö".into())]);
        for i in 1..LANGUAGES.len() {
            assert!(!table(i).is_empty(), "{}", LANGUAGES[i].code);
        }
    }

    #[test]
    fn finds_the_language_of_a_locale() {
        let code = |l: &str| fitting(l).map(|i| LANGUAGES[i].code);
        for (locale, expected) in [
            ("de_AT.UTF-8", "de"),
            ("pt-BR", "pt"),
            ("in-ID", "id"),
            ("zh_CN", "zh-Hans"),
            ("zh-Hans-HK", "zh-Hans"),
            ("zh-Hant-TW", "zh-Hant"),
            ("zh-TW", "zh-Hant"),
            ("en-GB", "en"),
            ("ar", "ar"),
        ] {
            assert_eq!(code(locale), Some(expected), "{locale}");
        }
        for unknown in ["C", "sv_SE", "", "POSIX"] {
            assert_eq!(code(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn fills_in_values() {
        let n = 5;
        assert_eq!(tf!("{n} of {all}: {rest", n, all = 2 + 4), "5 of 6: {rest");
        // What is filled in isn't searched for names again.
        assert_eq!(fill("{a}{b}", &[("a", &"{b}"), ("b", &"x")]), "{b}x");
    }
}
