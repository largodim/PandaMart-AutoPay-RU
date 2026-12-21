//! The catalogs the DLL carries: every language covers the English
//! manifest, keeps its placeholders where English has them, and holds no
//! row twice.

use std::collections::{BTreeMap, BTreeSet};

use larp_i18n::{Lang, source};

fn rows(lang: Lang) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for raw in source(lang).lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('\t').unwrap_or_else(|| panic!("{}: no tab in {line:?}", lang.tag()));
        assert!(!key.trim().is_empty(), "{}: an empty key", lang.tag());
        assert!(!value.trim().is_empty(), "{}: {key:?} has no line", lang.tag());
        assert!(map.insert(key.trim().to_owned(), value.trim().to_owned()).is_none(), "{}: {key:?} twice", lang.tag());
    }
    map
}

fn placeholders(text: &str) -> BTreeSet<usize> {
    let bytes = text.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let mut n = 0;
            while i + 1 + n < bytes.len() && bytes[i + 1 + n].is_ascii_digit() {
                n += 1;
            }
            if n > 0 && bytes.get(i + 1 + n) == Some(&b'}') {
                out.insert(text[i + 1..i + 1 + n].parse().expect("digits"));
                i += n + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

#[test]
fn english_is_its_own_translation() {
    for (key, value) in rows(Lang::EnUs) {
        assert_eq!(key, value, "en-US changed its own line");
    }
}

#[test]
fn every_language_covers_the_english_manifest() {
    let english: BTreeSet<String> = rows(Lang::EnUs).into_keys().collect();
    for lang in Lang::ALL {
        let translated = rows(lang);
        let keys: BTreeSet<String> = translated.keys().cloned().collect();
        let missing: Vec<&String> = english.difference(&keys).collect();
        assert!(missing.is_empty(), "{} has no line for {missing:?}", lang.tag());
        let extra: Vec<&String> = keys.difference(&english).collect();
        assert!(extra.is_empty(), "{} translates lines English does not have: {extra:?}", lang.tag());
    }
}

#[test]
fn placeholders_survive_translation() {
    for lang in Lang::ALL {
        for (key, value) in rows(lang) {
            let known = placeholders(&key);
            for form in value.split('|') {
                for at in placeholders(form) {
                    // {0} is always the count a plural row adds.
                    assert!(known.contains(&at) || at == 0, "{}: {key:?} -> {form:?} invents {{{at}}}", lang.tag());
                }
            }
        }
    }
}

#[test]
fn counts_are_covered_for_russian_and_polish() {
    for lang in [Lang::RuRu, Lang::PlPl] {
        let rows = rows(lang);
        for key in ["1 listing", "{0} listed. {1}"] {
            let forms = rows[key].split('|').count();
            assert_eq!(forms, 3, "{}: {key:?} wants one|few|many", lang.tag());
        }
    }
}
