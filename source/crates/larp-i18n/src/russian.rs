//! Some UI producers assemble text before it reaches the phone. Match only
//! whole, anchored display templates. Never rewrite a substring of a name.
use super::{Catalog, fill};
use std::sync::LazyLock;

struct Pattern {
    key: &'static str,
    output: &'static str,
    parts: Vec<&'static str>,
}

static PATTERNS: LazyLock<Vec<Pattern>> = LazyLock::new(|| {
    let mut list = Vec::new();
    for line in include_str!("../lang/ru-patterns.tsv").lines() {
        let Some((key, output)) = line.split_once('\t') else { continue };
        let mut rest = key;
        let mut parts = Vec::new();
        while let Some((before, after)) = rest.split_once(&format!("{{{}}}", parts.len())) {
            parts.push(before);
            rest = after;
        }
        parts.push(rest);
        list.push(Pattern { key, output, parts });
    }
    list.sort_by_key(|p| std::cmp::Reverse(p.parts.iter().map(|x| x.len()).sum::<usize>()));
    list
});

impl Pattern {
    fn captures<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let (prefix, tail) = self.parts.split_first()?;
        let (suffix, between) = tail.split_last()?;
        let mut rest = text.strip_prefix(*prefix)?.strip_suffix(*suffix)?;
        let mut args = Vec::with_capacity(tail.len());
        for &separator in between {
            let (value, next) = rest.split_once(separator)?;
            args.push(value);
            rest = next;
        }
        args.push(rest);
        Some(args)
    }
}

pub(super) fn render(catalog: &Catalog, text: &str, depth: usize) -> Option<String> {
    if depth > 4 || !text.bytes().any(|b| b.is_ascii_alphabetic()) { return None; }
    if let Some(value) = catalog.get(text) { return Some(value.to_owned()); }
    let plain = text.trim();
    let translate = |arg: &str| catalog.get(arg).map(str::to_owned)
        .or_else(|| render(catalog, arg, depth + 1));
    if plain != text {
        return translate(plain).map(|s| text.replacen(plain, &s, 1));
    }
    // A catalogue description can start with a complete sales line followed
    // by live text that was already translated. Prefer the longest known
    // sentence prefix so multi-sentence sales lines remain intact.
    for (at, _) in text.rmatch_indices(". ") {
        let prefix = &text[..at + 1];
        let rest = &text[at + 2..];
        if let Some(value) = catalog.get(prefix) {
            let rest = translate(rest).unwrap_or_else(|| rest.to_owned());
            return Some(format!("{value} {rest}"));
        }
    }
    // Match complete multi-sentence templates before splitting descriptions.
    for pattern in PATTERNS.iter().filter(|p| p.key.contains(". ")) {
        if let Some(values) = pattern.captures(text) {
            let translated: Vec<_> = values.iter().map(|v| translate(v)).collect();
            let args: Vec<_> = values.iter().zip(&translated).map(|(&v, t)| t.as_deref().unwrap_or(v)).collect();
            return Some(fill(pattern.output, &args));
        }
    }
    if let Some((a, b)) = text.split_once(". ") {
        let left = translate(a).or_else(|| translate(&format!("{a}.")).map(|s| s.trim_end_matches('.').to_owned()));
        let right = translate(b);
        if left.is_some() || right.is_some() {
            return Some(format!("{}. {}", left.as_deref().unwrap_or(a), right.as_deref().unwrap_or(b)));
        }
    }
    for pattern in PATTERNS.iter().filter(|p| !p.key.contains(". ")) {
        if let Some(values) = pattern.captures(text) {
            let translated: Vec<_> = values.iter().map(|v| translate(v)).collect();
            if pattern.parts.first() == Some(&"") && pattern.parts.last() == Some(&"")
                && translated.iter().all(Option::is_none) { continue; }
            let args: Vec<_> = values.iter().zip(&translated).map(|(&v, t)| t.as_deref().unwrap_or(v)).collect();
            return Some(fill(pattern.output, &args));
        }
    }
    for separator in ["\n", "   ", " · ", ". ", ": "] {
        if let Some((a, b)) = text.split_once(separator) {
            let left = translate(a).or_else(|| {
                if separator != ". " { return None; }
                translate(&format!("{a}.")).map(|s| s.trim_end_matches('.').to_owned())
            });
            let right = translate(b);
            if left.is_some() || right.is_some() {
                return Some(format!("{}{}{}", left.as_deref().unwrap_or(a), separator, right.as_deref().unwrap_or(b)));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bank_verification_error_is_translated() {
        let ru = Catalog::load(super::super::Lang::RuRu, None);
        assert_eq!(ru.get("Could not verify your bank account."),
            Some("Не удалось подтвердить принадлежность банковского счёта."));
        assert_eq!(render(&ru, "Liquor Store not bought. Не удалось подтвердить принадлежность банковского счёта.", 0).as_deref(),
            Some("Не удалось купить Liquor Store. Не удалось подтвердить принадлежность банковского счёта."));
    }
    #[test]
    fn sales_lines_before_live_russian_text_are_translated() {
        let ru = Catalog::load(super::super::Lang::RuRu, None);
        for (line, expected) in [
            ("Entertainment for adults. Discretion for the owner. стрип-клуб. Доход — $9 000.", "Развлечения для взрослых."),
            ("By the water. The regulars have short memories. бар. Доход — $1 200.", "У самой воды."),
            ("Cars come out clean. So does everything else. автомойка. Доход — $600.", "Машины выходят чистыми."),
            ("Storage and distribution. The inventory is not itemised. Здесь можно загрузить товар.", "Хранение и распределение."),
            ("Imports arrive by sea. Customs are not involved. Здесь можно загрузить товар.", "Импорт прибывает морем."),
        ] {
            let shown = render(&ru, line, 0).unwrap();
            assert!(shown.starts_with(expected), "{shown}");
            assert!(!shown.contains("Discretion") && !shown.contains("memories") && !shown.contains("everything else")
                && !shown.contains("itemised") && !shown.contains("Customs"), "{shown}");
        }
        assert_eq!(render(&ru, "Supplies · Fill", 0).as_deref(), Some("Сырьё · Пополнить"));
    }
    #[test]
    fn formatted_russian_prompts_retain_arguments() {
        let ru = Catalog::load(super::super::Lang::RuRu, None);
        for p in PATTERNS.iter() {
            assert!(p.parts.len() >= 2 && p.parts.iter().any(|s| s.len() >= 2), "{}", p.key);
            assert!(p.parts[1..p.parts.len()-1].iter().all(|s| !s.is_empty()), "{}", p.key);
            assert!(p.parts.iter().all(|s| !s.contains('{')), "{}", p.key);
            assert!(super::super::valid_translation(p.key, p.output), "{}", p.key);
        }
        assert_eq!(render(&ru, "Hold Y   Enter Vice Seven", 0).as_deref(), Some("Удерживайте Y   Войти в Vice Seven"));
        assert_eq!(render(&ru, "Hold Y   Collect $671 from 247 - Bayside", 0).as_deref(),
            Some("Удерживайте Y   Забрать $671 из 247 - Bayside"));
        assert_eq!(render(&ru, "Bump & Grind Coffee", 0), None);
    }
}
