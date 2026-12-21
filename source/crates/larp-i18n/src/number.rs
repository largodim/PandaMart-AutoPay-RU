//! Counts and money as each language writes them: `1,234,567` in English,
//! `1.234.567` in German, `1 234 567` in Russian.

use crate::Lang;

/// The separator between digit groups, and how many digits a group holds.
fn grouping(lang: Lang) -> (char, usize) {
    match lang {
        // (A no-break space: the narrow one the CLDR asks for is not in every
        // face the phone's page can fall back to.)
        Lang::DeDe | Lang::ItIt | Lang::EsEs | Lang::PtBr => ('.', 3),
        Lang::FrFr | Lang::RuRu | Lang::PlPl | Lang::PtPt => ('\u{a0}', 3),
        _ => (',', 3),
    }
}

/// `n` with its groups marked for `lang`.
pub fn group(n: u64, lang: Lang) -> String {
    let digits = n.to_string();
    let (separator, size) = grouping(lang);
    let mut out = String::with_capacity(digits.len() + digits.len() / size + 1);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(size) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

/// `n` in the language the mod is drawing in.
pub fn num(n: u64) -> String {
    group(n, crate::current())
}

/// `v` dollars: `$1,234,567`, `-$4,000`.
pub fn money(v: i64) -> String {
    let body = group(v.unsigned_abs(), crate::current());
    format!("{}${body}", if v < 0 { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_groups_its_own_way() {
        assert_eq!(group(1_234_567, Lang::EnUs), "1,234,567");
        assert_eq!(group(1_234_567, Lang::ZhCn), "1,234,567");
        assert_eq!(group(1_234_567, Lang::KoKr), "1,234,567");
        assert_eq!(group(1_234_567, Lang::DeDe), "1.234.567");
        assert_eq!(group(1_234_567, Lang::EsEs), "1.234.567");
        assert_eq!(group(1_234_567, Lang::EsMx), "1,234,567");
        assert_eq!(group(1_234_567, Lang::PtBr), "1.234.567");
        assert_eq!(group(1_234_567, Lang::FrFr), "1\u{a0}234\u{a0}567");
        assert_eq!(group(1_234_567, Lang::RuRu), "1\u{a0}234\u{a0}567");
        assert_eq!(group(1_234_567, Lang::PlPl), "1\u{a0}234\u{a0}567");
    }

    #[test]
    fn short_numbers_keep_no_separator() {
        assert_eq!(group(0, Lang::DeDe), "0");
        assert_eq!(group(999, Lang::DeDe), "999");
        assert_eq!(group(1_000, Lang::DeDe), "1.000");
    }
}
