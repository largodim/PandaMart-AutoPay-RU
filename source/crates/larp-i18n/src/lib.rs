//! The mod's own words in the title's thirteen text languages.
//!
//! The game ships thirteen text locales (the list the launcher's **Game
//! Language** setting writes to `LARP_GAME_LANGUAGE`: `launcher/src-tauri/src/config.rs`,
//! `SUPPORTED_GAME_LANGUAGES`). Everything PandaMart draws itself -- the
//! phone app's pages, the panel's rows, the prompt lines -- is our text, and
//! the title never localizes it. This crate carries the translations: one
//! file a language under `lang/`, the English line as the key, so that
//!
//! * a line no language has yet falls back to English and the app still
//!   reads (no blank rows, no keys on screen),
//! * changing an English line invalidates its translations by itself (the
//!   key no longer matches), instead of leaving a stale one in place,
//! * a catalog can be dropped beside the DLL (`lang/<tag>.tsv`) to correct
//!   or add lines without a build, as `pandamart.ini` does for numbers.
//!
//! The catalog format is one row a line: `English<TAB>translation`, `#`
//! starts a comment, `\n` is a line break in the value. A row whose value
//! holds `one|few|many` forms (in that order, as many as the language uses)
//! is a plural row: `tr_n` picks the form the language's rule names.
//!
//! Language selection uses `LARP_PANDAMART_LANG`, `PHONEMOD_LANG`,
//! `LARP_GAME_LANGUAGE`, then the host locale. Unknown tags fall back to English.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock, RwLock};

mod number;
mod plural;
mod russian;
mod wrap;

pub use number::{group, money, num};
pub use plural::Category;
pub use wrap::{columns, fit, wrap, wrap_columns};

/// One of the title's thirteen text locales, in the game's own order.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Lang {
    #[default]
    EnUs,
    FrFr,
    DeDe,
    ItIt,
    EsEs,
    EsMx,
    PtBr,
    PtPt,
    RuRu,
    PlPl,
    KoKr,
    ZhCn,
    ZhTw,
}

/// The Latin American locales the game's `es-MX` serves.
const SPANISH_LATAM: [&str; 20] = [
    "mx", "419", "ar", "bo", "cl", "co", "cr", "cu", "do", "ec", "gt", "hn", "ni", "pa", "pe", "pr",
    "py", "sv", "uy", "ve",
];

impl Lang {
    /// Every locale the title ships, in the order of its language menu.
    pub const ALL: [Lang; 13] = [
        Lang::EnUs,
        Lang::FrFr,
        Lang::DeDe,
        Lang::ItIt,
        Lang::EsEs,
        Lang::EsMx,
        Lang::PtBr,
        Lang::PtPt,
        Lang::RuRu,
        Lang::PlPl,
        Lang::KoKr,
        Lang::ZhCn,
        Lang::ZhTw,
    ];

    /// The BCP-47 tag, as `LARP_GAME_LANGUAGE` and `lang/<tag>.tsv` write it.
    pub fn tag(self) -> &'static str {
        match self {
            Lang::EnUs => "en-US",
            Lang::FrFr => "fr-FR",
            Lang::DeDe => "de-DE",
            Lang::ItIt => "it-IT",
            Lang::EsEs => "es-ES",
            Lang::EsMx => "es-MX",
            Lang::PtBr => "pt-BR",
            Lang::PtPt => "pt-PT",
            Lang::RuRu => "ru-RU",
            Lang::PlPl => "pl-PL",
            Lang::KoKr => "ko-KR",
            Lang::ZhCn => "zh-CN",
            Lang::ZhTw => "zh-TW",
        }
    }

    /// The language's name in itself, for a language menu.
    pub fn name(self) -> &'static str {
        match self {
            Lang::EnUs => "English",
            Lang::FrFr => "Français",
            Lang::DeDe => "Deutsch",
            Lang::ItIt => "Italiano",
            Lang::EsEs => "Español (España)",
            Lang::EsMx => "Español (Latinoamérica)",
            Lang::PtBr => "Português (Brasil)",
            Lang::PtPt => "Português (Portugal)",
            Lang::RuRu => "Русский",
            Lang::PlPl => "Polski",
            Lang::KoKr => "한국어",
            Lang::ZhCn => "简体中文",
            Lang::ZhTw => "繁體中文",
        }
    }

    /// The locale a BCP-47 tag names: `zh-Hant-HK` is `zh-TW`, `es-419` is
    /// `es-MX`, a bare `pt` is `pt-BR`; anything unknown is English.
    pub fn from_tag(tag: &str) -> Lang {
        let lowered = tag.trim().split(['.', '@']).next().unwrap_or("").replace('_', "-").to_ascii_lowercase();
        let mut parts = lowered.split('-');
        let Some(language) = parts.next() else { return Lang::EnUs };
        let rest: Vec<&str> = parts.filter(|p| p.len() >= 2).collect();
        match language {
            "en" => Lang::EnUs,
            "fr" => Lang::FrFr,
            "de" => Lang::DeDe,
            "it" => Lang::ItIt,
            "ru" => Lang::RuRu,
            "pl" => Lang::PlPl,
            "ko" => Lang::KoKr,
            "zh" => {
                if rest.iter().any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo")) {
                    Lang::ZhTw
                } else {
                    Lang::ZhCn
                }
            }
            "es" => {
                if rest.iter().any(|p| SPANISH_LATAM.contains(p)) {
                    Lang::EsMx
                } else {
                    Lang::EsEs
                }
            }
            "pt" => {
                if rest.contains(&"br") {
                    Lang::PtBr
                } else if rest.contains(&"pt") {
                    Lang::PtPt
                } else {
                    Lang::PtBr
                }
            }
            _ => Lang::EnUs,
        }
    }

    /// Whether the language is written without spaces between words, so the
    /// wrapper may break a line anywhere.
    pub fn unspaced(self) -> bool {
        matches!(self, Lang::ZhCn | Lang::ZhTw | Lang::KoKr)
    }

    /// The typefaces to try, best first, for `serif` (the sales prose) or
    /// the sans face (rows, buttons, prices).
    pub fn faces(self, serif: bool) -> &'static [&'static str] {
        match (self, serif) {
            (Lang::ZhCn, false) => &["Microsoft YaHei UI", "Microsoft YaHei", "SimHei", "Segoe UI"],
            (Lang::ZhCn, true) => &["SimSun", "NSimSun", "Microsoft YaHei", "Georgia"],
            (Lang::ZhTw, false) => &["Microsoft JhengHei UI", "Microsoft JhengHei", "MingLiU", "Segoe UI"],
            (Lang::ZhTw, true) => &["PMingLiU", "MingLiU", "Microsoft JhengHei", "Georgia"],
            (Lang::KoKr, false) => &["Malgun Gothic", "Gulim", "Segoe UI"],
            (Lang::KoKr, true) => &["Batang", "BatangChe", "Malgun Gothic", "Georgia"],
            (_, false) => &["Segoe UI"],
            (_, true) => &["Georgia"],
        }
    }
}

/// A parsed catalog: the English line to its translation.
struct Catalog {
    map: HashMap<String, String>,
    /// Rows that were not `key<TAB>value`, and rows that repeated a key.
    skipped: usize,
    repeated: usize,
}

struct State {
    lang: Lang,
    catalog: Catalog,
}

static STATE: RwLock<Option<State>> = RwLock::new(None);
static MISSING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static REPORTER: OnceLock<fn(&str)> = OnceLock::new();

impl Catalog {
    fn parse(text: &str) -> Catalog {
        let mut map = HashMap::new();
        let mut skipped = 0;
        let mut repeated = 0;
        for raw in text.lines() {
            let line = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim_end_matches('\r');
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('\t') else {
                skipped += 1;
                continue;
            };
            let key = key.trim();
            let value = unescape(value.trim());
            if key.is_empty() || line.len() > 4096 || line.contains('\0') || !valid_translation(key, &value) {
                skipped += 1;
                continue;
            }
            if map.insert(key.to_owned(), value).is_some() {
                repeated += 1;
            }
        }
        Catalog { map, skipped, repeated }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(String::as_str)
    }

    /// The embedded catalog for `lang`, with `dir/lang/<tag>.tsv` laid over
    /// it when the player put one beside the DLL.
    fn load(lang: Lang, dir: Option<&Path>) -> Catalog {
        let mut catalog = Catalog::parse(embedded(lang));
        // Additional business messages not yet in the shared language manifest.
        if lang == Lang::RuRu {
            let extra = Catalog::parse(include_str!("../lang/ru-extra.tsv"));
            catalog.skipped += extra.skipped;
            catalog.repeated += extra.repeated;
            for (key, value) in extra.map {
                if catalog.map.insert(key, value).is_some() { catalog.repeated += 1; }
            }
        }
        if let Some(dir) = dir {
            let path = dir.join("lang").join(format!("{}.tsv", lang.tag()));
            use std::io::Read;
            const LIMIT: u64 = 1 << 20;
            let mut text = String::new();
            if let Ok(file) = std::fs::File::open(path)
                && file.take(LIMIT + 1).read_to_string(&mut text).is_ok()
                && text.len() <= LIMIT as usize
            {
                let over = Catalog::parse(&text);
                catalog.skipped += over.skipped;
                catalog.repeated += over.repeated;
                catalog.map.extend(over.map);
            }
        }
        catalog
    }
}

/// A translated price or name may move, but never disappear or be duplicated.
/// Only the three singular forms with an explicit "1" may introduce a count.
fn valid_translation(key: &str, value: &str) -> bool {
    fn slots(s: &str) -> Option<Vec<&str>> {
        let mut slots = Vec::new();
        let mut rest = s;
        while let Some(at) = rest.find(['{', '}']) {
            if rest.as_bytes()[at] != b'{' { return None; }
            let tail = &rest[at + 1..];
            let (slot, after) = tail.split_once('}')?;
            // Home upgrade text receives these named values from shopconfig.
            if !matches!(slot, "meal" | "shower") && placeholder_len(tail.as_bytes()).is_none() {
                return None;
            }
            slots.push(slot);
            rest = after;
        }
        slots.sort_unstable();
        Some(slots)
    }
    let Some(expected) = slots(key) else { return false };
    let explicit_one = matches!(key, "1 listing" | "1 day" | "Wanted level: 1 star.");
    value.split('|').all(|form| {
        !form.trim().is_empty() && slots(form).is_some_and(|got| got == expected || (explicit_one && got == ["0"]))
    })
}

/// `\n`, `\t` and `\\` made real; everything else as written.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The catalog text compiled in for `lang` (tests, and tools that dump the
/// English manifest).
pub fn source(lang: Lang) -> &'static str {
    embedded(lang)
}

fn embedded(lang: Lang) -> &'static str {
    match lang {
        Lang::EnUs => include_str!("../lang/en-US.tsv"),
        Lang::FrFr => include_str!("../lang/fr-FR.tsv"),
        Lang::DeDe => include_str!("../lang/de-DE.tsv"),
        Lang::ItIt => include_str!("../lang/it-IT.tsv"),
        Lang::EsEs => include_str!("../lang/es-ES.tsv"),
        Lang::EsMx => include_str!("../lang/es-MX.tsv"),
        Lang::PtBr => include_str!("../lang/pt-BR.tsv"),
        Lang::PtPt => include_str!("../lang/pt-PT.tsv"),
        Lang::RuRu => include_str!("../lang/ru-RU.tsv"),
        Lang::PlPl => include_str!("../lang/pl-PL.tsv"),
        Lang::KoKr => include_str!("../lang/ko-KR.tsv"),
        Lang::ZhCn => include_str!("../lang/zh-CN.tsv"),
        Lang::ZhTw => include_str!("../lang/zh-TW.tsv"),
    }
}

/// The language the mod is drawing in, once [`init`] (or [`set`]) has run.
pub fn current() -> Lang {
    ensure();
    STATE.read().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(Lang::EnUs, |s| s.lang)
}

/// Picks the language and the catalog: `LARP_PANDAMART_LANG`, then the
/// launcher's `LARP_GAME_LANGUAGE`, then `os_tag` (the tag the title reads),
/// then English. `dir` is where `lang/<tag>.tsv` overrides are looked for
/// (the DLL's folder).
pub fn init(dir: Option<&Path>, os_tag: Option<&str>) -> Lang {
    init_with(dir, os_tag, |key| std::env::var(key).ok())
}

/// Read the host's settings without mutating its process environment.
pub fn init_with(dir: Option<&Path>, os_tag: Option<&str>, read: impl Fn(&str) -> Option<String>) -> Lang {
    let lang = resolve(os_tag, read);
    let catalog = Catalog::load(lang, dir);
    *STATE.write().unwrap_or_else(|e| e.into_inner()) = Some(State { lang, catalog });
    lang
}

/// Switches the language after [`init`], taking the embedded catalog (a
/// settings menu would call this; file overrides apply only during init).
pub fn set(lang: Lang) {
    let catalog = Catalog::load(lang, None);
    *STATE.write().unwrap_or_else(|e| e.into_inner()) = Some(State { lang, catalog });
}

/// How many rows the loaded catalog could not read, and how many repeated a
/// key: for the log at start.
pub fn stats() -> (usize, usize) {
    ensure();
    let state = STATE.read().unwrap_or_else(|e| e.into_inner());
    state.as_ref().map_or((0, 0), |s| (s.catalog.skipped, s.catalog.repeated))
}

fn resolve(os_tag: Option<&str>, read: impl Fn(&str) -> Option<String>) -> Lang {
    for name in ["LARP_PANDAMART_LANG", "PHONEMOD_LANG", "LARP_GAME_LANGUAGE"] {
        let Some(value) = read(name) else { continue };
        let value = value.trim();
        if value.is_empty() || value.eq_ignore_ascii_case("auto") || value.eq_ignore_ascii_case("system") {
            continue;
        }
        return Lang::from_tag(value);
    }
    os_tag.filter(|t| !t.trim().is_empty()).map_or(Lang::EnUs, Lang::from_tag)
}

fn ensure() {
    if STATE.read().unwrap_or_else(|e| e.into_inner()).is_some() {
        return;
    }
    let mut state = STATE.write().unwrap_or_else(|e| e.into_inner());
    if state.is_none() {
        let lang = resolve(None, |key| std::env::var(key).ok());
        *state = Some(State { lang, catalog: Catalog::load(lang, None) });
    }
}

/// The translation of `key` (an English line), or `key` itself when no
/// catalog has it -- and then it is remembered for [`missing`].
pub fn tr(key: &str) -> String {
    match lookup(key) {
        Some(text) => text,
        None => {
            miss(key);
            key.to_owned()
        }
    }
}

fn lookup(key: &str) -> Option<String> {
    ensure();
    let state = STATE.read().unwrap_or_else(|e| e.into_inner());
    let state = state.as_ref()?;
    state.catalog.get(key).map(str::to_owned).or_else(|| {
        (state.lang == Lang::RuRu).then(|| russian::render(&state.catalog, key, 0)).flatten()
    })
}

/// `template` with `{0}`, `{1}` … replaced by `args`, in the template's own
/// language (no translation): the English line, for the code that reads it.
pub fn fill_args(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let values: Vec<String> = args.iter().map(ToString::to_string).collect();
    fill(template, &values.iter().map(String::as_str).collect::<Vec<_>>())
}

/// [`tr`], with `{0}`, `{1}`... replaced: `tr_args("{0} of {1}", &["3", "9"])`.
pub fn tr_args(key: &str, args: &[&str]) -> String {
    fill(&tr(key), args)
}

/// A plural row: `one` and `other` are the English lines (`"{0} listing"`,
/// `"{0} listings"`); the catalog's row for `one` holds the forms the
/// language needs (`1|2|5`). `{0}` is the count, `{1}..` are `rest`.
pub fn tr_n(one: &str, other: &str, n: u64, rest: &[&str]) -> String {
    ensure();
    let template = {
        let state = STATE.read().unwrap_or_else(|e| e.into_inner());
        let state = state.as_ref().expect("initialized");
        plural_template(&state.catalog, state.lang, one, other, n)
    };
    let count = num(n);
    let mut refs: Vec<&str> = Vec::with_capacity(rest.len() + 1);
    refs.push(&count);
    refs.extend_from_slice(rest);
    fill(&template, &refs)
}

fn plural_template(catalog: &Catalog, lang: Lang, one: &str, other: &str, n: u64) -> String {
    // Some catalogs store all forms under the singular key. Others use an
    // explicit "1" plus a separate plural key, sometimes itself inflected.
    let singular = catalog.get(one);
    let translated = if n == 1 || singular.is_some_and(|s| s.contains('|')) { singular } else { catalog.get(other) };
    translated.map_or_else(
        || if n == 1 { one } else { other }.to_owned(),
        |s| pick_form(s, plural::category(lang, n)),
    )
}

fn pick_form(text: &str, category: Category) -> String {
    let forms: Vec<&str> = text.split('|').collect();
    if forms.len() < 2 {
        return forms.first().copied().unwrap_or("").to_owned();
    }
    let at = match category {
        Category::One => 0,
        Category::Few => 1,
        Category::Many => 2,
        Category::Other => 3,
    };
    forms.get(at).or_else(|| forms.last()).copied().unwrap_or("").to_owned()
}

fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 4 * args.len());
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{'
            && let Some(len) = placeholder_len(&bytes[i + 1..])
            && let Ok(n) = template[i + 1..i + 1 + len].parse::<usize>()
            && let Some(arg) = args.get(n)
        {
            out.push_str(arg);
            i += len + 2;
            continue;
        }
        let c = template[i..].chars().next().expect("a char boundary");
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// The digits of `{12}` (3 at most), or none.
fn placeholder_len(rest: &[u8]) -> Option<usize> {
    let mut n = 0;
    while n < rest.len() && rest[n].is_ascii_digit() {
        n += 1;
    }
    if n == 0 || n > 3 || rest.get(n) != Some(&b'}') {
        return None;
    }
    Some(n)
}

/// The English lines no catalog translated since the start (capped).
pub fn missing() -> Vec<String> {
    MISSING.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Called once for each new line no catalog has (the DLL points this at its
/// log).
pub fn reporter(report: fn(&str)) {
    let _ = REPORTER.set(report);
}

fn miss(key: &str) {
    let mut missing = MISSING.lock().unwrap_or_else(|e| e.into_inner());
    if missing.len() >= 256 || key.is_empty() || key.len() > 256 || missing.iter().any(|k| k == key) {
        return;
    }
    missing.push(key.to_owned());
    drop(missing);
    if let Some(report) = REPORTER.get() {
        report(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_map_to_the_thirteen_locales() {
        assert_eq!(Lang::from_tag("en-US"), Lang::EnUs);
        assert_eq!(Lang::from_tag("fr-FR"), Lang::FrFr);
        assert_eq!(Lang::from_tag("es-MX"), Lang::EsMx);
        assert_eq!(Lang::from_tag("es-ES"), Lang::EsEs);
        assert_eq!(Lang::from_tag("es-419"), Lang::EsMx);
        assert_eq!(Lang::from_tag("pt-BR"), Lang::PtBr);
        assert_eq!(Lang::from_tag("pt-PT"), Lang::PtPt);
        assert_eq!(Lang::from_tag("pt"), Lang::PtBr);
        assert_eq!(Lang::from_tag("zh-Hans-CN"), Lang::ZhCn);
        assert_eq!(Lang::from_tag("zh-Hant"), Lang::ZhTw);
        assert_eq!(Lang::from_tag("zh-HK"), Lang::ZhTw);
        assert_eq!(Lang::from_tag("ko_KR"), Lang::KoKr);
        assert_eq!(Lang::from_tag("ru"), Lang::RuRu);
        assert_eq!(Lang::from_tag("de-DE"), Lang::DeDe);
        assert_eq!(Lang::from_tag("it-IT"), Lang::ItIt);
        assert_eq!(Lang::from_tag("pl-PL"), Lang::PlPl);
        assert_eq!(Lang::from_tag("ja-JP"), Lang::EnUs);
        assert_eq!(Lang::from_tag(""), Lang::EnUs);
    }

    #[test]
    fn every_locale_has_its_own_tag() {
        let mut tags: Vec<&str> = Lang::ALL.iter().map(|l| l.tag()).collect();
        tags.sort_unstable();
        tags.dedup();
        assert_eq!(tags.len(), Lang::ALL.len());
    }

    #[test]
    fn placeholders_fill_by_position_and_leave_unknown_ones() {
        assert_eq!(fill("{0} of {1}", &["3", "9"]), "3 of 9");
        assert_eq!(fill("{1} of {0}", &["3", "9"]), "9 of 3");
        assert_eq!(fill("{0} {2}", &["a"]), "a {2}");
        assert_eq!(fill("100 {0}%", &["{1}"]), "100 {1}%");
        assert_eq!(fill("no braces", &[]), "no braces");
    }

    #[test]
    fn escapes_are_read() {
        assert_eq!(unescape("a\\nb"), "a\nb");
        assert_eq!(unescape("a\\\\b"), "a\\b");
        assert_eq!(unescape("50\\%"), "50\\%");
    }

    #[test]
    fn catalog_skips_bad_rows_and_counts_them() {
        let catalog = Catalog::parse("Buy\tComprar\nbroken line\n\tempty\nBuy\tComprar\n# comment\n\nOwned\tPropio");
        assert_eq!(catalog.get("Buy"), Some("Comprar"));
        assert_eq!(catalog.get("Owned"), Some("Propio"));
        assert_eq!(catalog.skipped, 2);
        assert_eq!(catalog.repeated, 1);
    }

    #[test]
    fn russian_business_messages_keep_amounts_and_names() {
        let ru = Catalog::load(Lang::RuRu, None);
        assert_eq!((ru.skipped, ru.repeated), (0, 0));
        assert_eq!(fill(ru.get("Bought the {0} for {1} for {2}. {3}").unwrap(),
            &["Завтраки", "Peewees", "500 $", "Готово."]),
            "Вы купили улучшение «Завтраки» для Peewees за 500 $. Готово.");
        assert_eq!(ru.get("Bridal packages"), Some("Свадебные причёски"));
        for (key, value) in ru.map {
            if key.chars().any(|c| c.is_ascii_alphabetic()) {
                assert_ne!(key, value);
            }
        }
    }

    #[test]
    fn russian_composed_descriptions_keep_names_and_translate_sentences() {
        let ru = Catalog::load(Lang::RuRu, None);
        let text = "A steady trade and very tidy books. A car. It parks in a free spot in one of your garages and shows in My Vehicles at once.";
        let translated = russian::render(&ru, text, 0).unwrap();
        assert!(translated.contains("Стабильная торговля"), "{translated}");
        assert!(translated.contains("Автомобиль"), "{translated}");
        assert!(translated.contains("«Мой транспорт»"), "{translated}");
        assert_eq!(russian::render(&ru, "Bump & Grind Coffee", 0), None);
    }

    #[test]
    fn every_embedded_row_is_safe_to_use() {
        for lang in Lang::ALL {
            let catalog = Catalog::parse(source(lang));
            assert_eq!((catalog.skipped, catalog.repeated), (0, 0), "{}", lang.tag());
        }
    }

    #[test]
    fn bad_overrides_cannot_lose_prices_or_duplicate_arguments() {
        let key = "{0} costs {1}";
        assert!(valid_translation(key, "{1} para {0}"));
        assert!(valid_translation("Meal: {meal}", "Repas : {meal}"));
        assert!(!valid_translation("Meal: {meal}", "Repas : {shower}"));
        for bad in ["", "{0}", "{1} {1}", "{1} {0} {2}", "{1} {0} |", "{1} {0} {oops}", "{1} {0}}", "{1} {0} {"] {
            assert!(!valid_translation(key, bad), "{bad:?}");
        }
        assert_eq!(fill_args("{1} / {0} / {9} / {", &[&"{1}", &32]), "32 / {1} / {9} / {");
        assert_eq!(fill_args("名字 {0}", &[&"100% {1}"]), "名字 100% {1}");
    }

    #[test]
    fn translated_counts_and_missing_english_plurals_keep_the_number() {
        let empty = Catalog::parse("");
        let en = Catalog::parse(source(Lang::EnUs));
        let ru = Catalog::parse(source(Lang::RuRu));
        let days = |c: &Catalog, lang, n| plural_template(c, lang, "1 day", "{0} days", n);
        assert_eq!(days(&empty, Lang::RuRu, 21), "{0} days");
        assert_eq!(days(&en, Lang::EnUs, 0), "{0} days");
        assert_eq!(days(&en, Lang::EnUs, 1), "1 day");
        assert_eq!(days(&en, Lang::EnUs, 2), "{0} days");
        assert_eq!(days(&ru, Lang::RuRu, 21), "{0} день");
        assert_eq!(days(&ru, Lang::RuRu, 23), "{0} дня");
        assert_eq!(days(&ru, Lang::RuRu, 25), "{0} дней");
        assert_eq!(plural_template(&en, Lang::EnUs, "1 listing", "{0} listings", 16), "{0} listings");
    }

    #[test]
    fn settings_priority_and_posix_fallback() {
        let host = Some("pt_PT.UTF-8");
        assert_eq!(resolve(host, |_| None), Lang::PtPt);
        assert_eq!(resolve(Some("zh_HK.UTF-8@variant"), |_| None), Lang::ZhTw);
        assert_eq!(resolve(Some("xx_XX"), |_| None), Lang::EnUs);
        assert_eq!(resolve(host, |k| Some(if k == "LARP_PANDAMART_LANG" { "auto" } else { "pl" }.to_owned())), Lang::PlPl);
        assert_eq!(resolve(host, |k| Some(if k == "LARP_PANDAMART_LANG" { "ko" } else { "pl" }.to_owned())), Lang::KoKr);
    }

    #[test]
    fn plural_forms_pick_by_category() {
        let text = "позиция|позиции|позиций";
        assert_eq!(pick_form(text, Category::One), "позиция");
        assert_eq!(pick_form(text, Category::Few), "позиции");
        assert_eq!(pick_form(text, Category::Many), "позиций");
        assert_eq!(pick_form(text, Category::Other), "позиций");
        assert_eq!(pick_form("одна форма", Category::Few), "одна форма");
    }
}
