//! The counts a language needs its own word for: Russian and Polish keep
//! three (one, few, many), French counts zero with one, Chinese and Korean
//! keep a single form.

use crate::Lang;

/// A CLDR cardinal category, as far as the title's languages use them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    One,
    Few,
    Many,
    Other,
}

/// The category `n` falls in for `lang`.
pub fn category(lang: Lang, n: u64) -> Category {
    let last = n % 10;
    let last_two = n % 100;
    match lang {
        Lang::RuRu => {
            if last == 1 && last_two != 11 {
                Category::One
            } else if (2..=4).contains(&last) && !(12..=14).contains(&last_two) {
                Category::Few
            } else {
                Category::Many
            }
        }
        Lang::PlPl => {
            if n == 1 {
                Category::One
            } else if (2..=4).contains(&last) && !(12..=14).contains(&last_two) {
                Category::Few
            } else {
                Category::Many
            }
        }
        Lang::FrFr | Lang::PtBr | Lang::PtPt => {
            if n <= 1 {
                Category::One
            } else {
                Category::Other
            }
        }
        Lang::ZhCn | Lang::ZhTw | Lang::KoKr => Category::Other,
        _ => {
            if n == 1 {
                Category::One
            } else {
                Category::Other
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_keeps_three_forms() {
        assert_eq!(category(Lang::RuRu, 1), Category::One);
        assert_eq!(category(Lang::RuRu, 21), Category::One);
        assert_eq!(category(Lang::RuRu, 11), Category::Many);
        assert_eq!(category(Lang::RuRu, 2), Category::Few);
        assert_eq!(category(Lang::RuRu, 4), Category::Few);
        assert_eq!(category(Lang::RuRu, 14), Category::Many);
        assert_eq!(category(Lang::RuRu, 5), Category::Many);
        assert_eq!(category(Lang::RuRu, 0), Category::Many);
    }

    #[test]
    fn polish_counts_one_apart() {
        assert_eq!(category(Lang::PlPl, 1), Category::One);
        assert_eq!(category(Lang::PlPl, 2), Category::Few);
        assert_eq!(category(Lang::PlPl, 5), Category::Many);
        assert_eq!(category(Lang::PlPl, 22), Category::Few);
        assert_eq!(category(Lang::PlPl, 12), Category::Many);
    }

    #[test]
    fn the_rest_keep_one_and_other() {
        assert_eq!(category(Lang::EnUs, 1), Category::One);
        assert_eq!(category(Lang::EnUs, 0), Category::Other);
        assert_eq!(category(Lang::DeDe, 1), Category::One);
        assert_eq!(category(Lang::FrFr, 0), Category::One);
        assert_eq!(category(Lang::PtBr, 0), Category::One);
        assert_eq!(category(Lang::ZhCn, 1), Category::Other);
        assert_eq!(category(Lang::KoKr, 1), Category::Other);
    }
}
