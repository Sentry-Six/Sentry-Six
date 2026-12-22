//! Translations in 13 languages. `t("ui.settings.title")` gives the text in
//! the chosen language, falling back to English (and to the key itself if
//! even that is missing).
//!
//! The strings are in assets/i18n/translations.json: ui.* and
//! welcomeScreen.* (worded as in earlier versions of Sentry Studio) and
//! app.* (added since: the Drives list, newer Settings rows, the privacy
//! notice).

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// The languages, in Settings order: code and name.
pub const LANGUAGES: [(&str, &str); 13] = [
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("zh", "简体中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    ("tr", "Türkçe"),
];

type Table = HashMap<&'static str, HashMap<&'static str, &'static str>>;

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let raw: HashMap<String, HashMap<String, String>> =
            serde_json::from_str(include_str!("../assets/i18n/translations.json")).unwrap_or_default();
        // Kept for the life of the app, so lookups hand out &'static str.
        raw.into_iter()
            .map(|(lang, map)| {
                let map = map.into_iter().map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str()))).collect();
                (&*Box::leak(lang.into_boxed_str()), map)
            })
            .collect()
    })
}

/// Index into LANGUAGES of the current language.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// Switches the language ("de"); unknown codes fall back to English.
pub fn set_language(code: &str) {
    let i = LANGUAGES.iter().position(|(c, _)| *c == code).unwrap_or(0);
    CURRENT.store(i, Ordering::Relaxed);
}

pub fn language() -> &'static str {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)].0
}

/// The text for a key in the current language.
pub fn t(key: &'static str) -> &'static str {
    lookup(language(), key)
}

/// `t` with `{name}` placeholders filled in ("Found {count} dates").
pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    let mut s = t(key).to_string();
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

/// Short weekday and month names for the drives list, full names on
/// Tesla Mobile's date bar. Both use the same locale and date order.
pub fn calendar_date(date: chrono::NaiveDate, full: bool) -> String {
    date_in(language(), date, full)
}

fn date_in(code: &str, date: chrono::NaiveDate, full: bool) -> String {
    use chrono::Locale;
    let (locale, short, long) = match code {
        "es" => (Locale::es_ES, "%a, %-d %b %Y", "%A, %-d de %B de %Y"),
        "fr" => (Locale::fr_FR, "%a %-d %b %Y", "%A %-d %B %Y"),
        "de" => (Locale::de_DE, "%a, %-d. %b %Y", "%A, %-d. %B %Y"),
        "zh" => (Locale::zh_CN, "%Y年%-m月%-d日 %a", "%Y年%-m月%-d日 %A"),
        "ja" => (Locale::ja_JP, "%Y年%-m月%-d日(%a)", "%Y年%-m月%-d日(%A)"),
        "ko" => (Locale::ko_KR, "%Y년 %-m월 %-d일 (%a)", "%Y년 %-m월 %-d일 %A"),
        "pt" => (Locale::pt_BR, "%a, %-d de %b de %Y", "%A, %-d de %B de %Y"),
        "ru" => (Locale::ru_RU, "%a, %-d %b %Y", "%A, %-d %B %Y"),
        "it" => (Locale::it_IT, "%a %-d %b %Y", "%A %-d %B %Y"),
        "nl" => (Locale::nl_NL, "%a %-d %b %Y", "%A %-d %B %Y"),
        "pl" => (Locale::pl_PL, "%a, %-d %b %Y", "%A, %-d %B %Y"),
        "tr" => (Locale::tr_TR, "%-d %b %Y %a", "%-d %B %Y %A"),
        _ => (Locale::en_US, "%a, %b %-d, %Y", "%A, %B %-d, %Y"),
    };
    date.format_localized(if full { long } else { short }, locale).to_string()
}

/// Place the day period before or after the time as the language requires.
/// Export timestamps keep their padded hour, while playback omits the leading zero.
pub fn time_12h(hour: u32, rest: &str, pad_hour: bool) -> String {
    let h = match hour % 12 {
        0 => 12,
        h => h,
    };
    let time = if pad_hour { format!("{h:02}{rest}") } else { format!("{h}{rest}") };
    tf(if hour >= 12 { "app.timePM" } else { "app.timeAM" }, &[("time", &time)])
}

/// Local time to the minute for drives and support messages.
pub fn short_time(t: impl chrono::Timelike, h24: bool) -> String {
    let (h, m) = (t.hour(), t.minute());
    if h24 {
        format!("{h:02}:{m:02}")
    } else {
        time_12h(h, &format!(":{m:02}"), false)
    }
}

fn lookup(lang: &str, key: &'static str) -> &'static str {
    let table = table();
    table
        .get(lang)
        .and_then(|m| m.get(key))
        .or_else(|| table.get("en").and_then(|m| m.get(key)))
        .copied()
        .unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_and_falls_back() {
        // Not through set_language: other tests read the shared language.
        assert_eq!(lookup("en", "ui.settings.title"), "Settings");
        assert_eq!(lookup("de", "ui.settings.title"), "Einstellungen");
        assert_eq!(lookup("de", "ui.no.such.key"), "ui.no.such.key");
        // A key a language lacks falls back to English.
        assert_eq!(lookup("xx", "ui.settings.done"), "Done");
        assert_eq!(lookup("fr", "app.departed"), "Départ");
    }

    #[test]
    fn translations_preserve_placeholders() {
        fn placeholders(text: &str) -> Vec<&str> {
            let mut names = Vec::new();
            let mut rest = text;
            while let Some((prefix, suffix)) = rest.split_once('{') {
                assert!(!prefix.contains('}'), "unexpected closing brace in {text}");
                let (name, tail) = suffix.split_once('}').expect("unclosed placeholder");
                assert!(!name.is_empty() && !name.contains('{'), "invalid placeholder in {text}");
                names.push(name);
                rest = tail;
            }
            assert!(!rest.contains('}'), "unexpected closing brace in {text}");
            names.sort_unstable();
            names
        }

        let english = &table()["en"];
        for (code, _) in LANGUAGES {
            let lang = table().get(code).unwrap_or_else(|| panic!("{code} missing"));
            for (key, original) in english {
                let value = lang.get(key).unwrap_or_else(|| panic!("{code} lacks {key}"));
                assert!(!value.trim().is_empty(), "{code}: empty {key}");
                assert_eq!(placeholders(value), placeholders(original), "{code}: {key}");
            }
            assert_eq!(lang.len(), english.len(), "extra keys in {code}");
        }
    }

    #[test]
    fn tesla_mobile_dates_use_the_local_weekday_month_and_order() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 7).unwrap();
        assert_eq!(date_in("en", day, true), "Saturday, November 7, 2026");
        assert_eq!(date_in("es", day, true), "sábado, 7 de noviembre de 2026");
        assert_eq!(date_in("ja", day, true), "2026年11月7日(土曜日)");
    }

    #[test]
    fn time_and_direction_labels_follow_the_selected_language() {
        assert_eq!(lookup("en", "app.timePM"), "{time} PM");
        assert_eq!(lookup("ja", "app.timePM"), "午後{time}");
        assert_eq!(lookup("es", "ui.dashboard.west"), "O");
        assert_eq!(lookup("de", "ui.dashboard.east"), "O");
    }

    #[test]
    fn user_prompts_are_translated_in_every_language() {
        // Matching key sets alone missed an English export warning in every locale.
        // Product names, units and short labels can legitimately match English.
        for key in [
            "ui.export.exportRangeTooShort",
            "ui.export.saveDialog",
            "ui.export.selfDrivingDesc",
            "ui.support.beforeChat",
            "ui.support.deletePrompt",
            "ui.support.collectOnce",
            "ui.support.diagnosticsDetails",
            "ui.share.interrupted",
            "app.codecRequired",
            "app.decoderUnavailable",
            "app.updateMismatch",
            "app.updateWrongPublisher",
            "app.updateWrongDeveloper",
            "app.updateAuthCancelled",
        ] {
            let original = lookup("en", key);
            assert_ne!(original, key, "missing {key}");
            for (code, _) in LANGUAGES {
                if code != "en" {
                    assert_ne!(lookup(code, key), original, "{code}: {key}");
                }
            }
        }
    }
}
