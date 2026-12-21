//! Lines for a box of pixels.
//!
//! The Latin languages break between words; Chinese, Japanese and Korean
//! break between characters, so a paragraph without a space still wraps.
//! Both keep the marks that may not open or close a line where their
//! typesetting puts them, and a word wider than the box is cut.

/// `text` in lines no wider than `columns` character cells: the panel's
/// grid (one Latin letter a cell, one Chinese character two).
pub fn wrap_columns(text: &str, columns: usize) -> Vec<String> {
    wrap(text, columns as i32, &|s| self::columns(s) as i32)
}

/// How many cells `text` takes in a fixed grid: 2 for a CJK character or
/// an emoji, 1 for anything else, 0 for a mark laid over the one before.
pub fn columns(text: &str) -> usize {
    text.chars().map(width).sum()
}

fn width(c: char) -> usize {
    if matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}') {
        return 0;
    }
    if is_cjk(c) || matches!(c, '\u{1f300}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}') {
        return 2;
    }
    1
}

/// `text` cut to `columns` cells, with an ellipsis where it was cut.
pub fn fit(text: &str, columns: usize) -> String {
    if self::columns(text) <= columns {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = width(c);
        if used + w > columns.saturating_sub(1) {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

/// `text` in lines no wider than `max_px`, as `measure` says (the caller's
/// GDI measurement, so the lines the painter draws and the height it
/// reserved come from one break).
pub fn wrap(text: &str, max_px: i32, measure: &dyn Fn(&str) -> i32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        if max_px <= 0 {
            lines.push(paragraph.to_owned());
            continue;
        }
        let mut line = String::new();
        for token in tokens(paragraph) {
            if line.is_empty() {
                line = if fits(&token, max_px, measure) { token } else { cut(token, max_px, measure, &mut lines) };
                continue;
            }
            let candidate = join(&line, &token);
            if fits(&candidate, max_px, measure) {
                line = candidate;
                continue;
            }
            let mut next = token;
            // A closing mark may not open the line it moved to.
            if starts_with_closing(&next)
                && let Some(last) = line.chars().last().filter(|_| line.chars().count() > 1)
                && is_cjk(last)
            {
                line.pop();
                next.insert(0, last);
            }
            lines.push(std::mem::take(&mut line));
            line = if fits(&next, max_px, measure) { next } else { cut(next, max_px, measure, &mut lines) };
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn fits(text: &str, max_px: i32, measure: &dyn Fn(&str) -> i32) -> bool {
    measure(text) <= max_px
}

/// `text` cut to its widest head that fits; whole lines go to `lines`, the
/// rest comes back for the caller's line.
fn cut(text: String, max_px: i32, measure: &dyn Fn(&str) -> i32, lines: &mut Vec<String>) -> String {
    let mut rest = text;
    while !rest.is_empty() && !fits(&rest, max_px, measure) {
        let mut best = 0;
        for (at, c) in rest.char_indices() {
            let end = at + c.len_utf8();
            if measure(&rest[..end]) > max_px {
                break;
            }
            best = end;
        }
        if best == 0 {
            // One character wider than the box: it still has to go somewhere.
            best = rest.chars().next().map_or(0, char::len_utf8);
        }
        let tail = rest.split_off(best);
        lines.push(rest);
        rest = tail;
    }
    rest
}

/// The pieces a line may break between: words where the text has spaces,
/// single characters where it is written without them.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        } else if is_cjk(c) {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            out.push(c.to_string());
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// `left` and `right` on one line: no space where a CJK character meets
/// anything, one space between two Latin words.
fn join(left: &str, right: &str) -> String {
    let touches = left.chars().last().is_some_and(is_cjk) || right.chars().next().is_some_and(is_cjk);
    if touches {
        format!("{left}{right}")
    } else {
        format!("{left} {right}")
    }
}

/// CJK writing, its punctuation and the fullwidth forms: breakable between
/// characters, and spaced from nothing.
fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11ff}'      // Hangul Jamo
        | '\u{2e80}'..='\u{303f}'    // CJK radicals, punctuation
        | '\u{3040}'..='\u{30ff}'    // Hiragana, Katakana
        | '\u{3130}'..='\u{318f}'    // Hangul compatibility Jamo
        | '\u{3400}'..='\u{4dbf}'    // CJK extension A
        | '\u{4e00}'..='\u{9fff}'    // CJK unified
        | '\u{a960}'..='\u{a97f}'    // Hangul Jamo extended A
        | '\u{ac00}'..='\u{d7af}'    // Hangul syllables
        | '\u{f900}'..='\u{faff}'    // compatibility ideographs
        | '\u{fe30}'..='\u{fe4f}'    // CJK compatibility forms
        | '\u{ff00}'..='\u{ffef}'    // fullwidth forms
    )
}

/// Marks that may not begin a line.
fn starts_with_closing(token: &str) -> bool {
    token.chars().next().is_some_and(|c| {
        matches!(c,
            '、' | '。' | '，' | '．' | '・' | '：' | '；' | '！' | '？' | '）' | '］' | '｝'
            | '」' | '』' | '】' | '〉' | '》' | '〕' | '｣' | '”' | '’' | '…' | '‥' | 'ー' | '々'
            | ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '%'
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten pixels a Latin character, twenty a CJK one.
    fn measure(text: &str) -> i32 {
        text.chars().map(|c| if is_cjk(c) { 20 } else { 10 }).sum()
    }

    #[test]
    fn latin_breaks_between_words() {
        let lines = wrap("the quick brown fox jumps", 100, &measure);
        assert_eq!(lines, ["the quick", "brown fox", "jumps"]);
    }

    #[test]
    fn a_word_wider_than_the_box_is_cut() {
        let lines = wrap("antidisestablishmentarianism", 60, &measure);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| measure(l) <= 60));
        assert_eq!(lines.concat(), "antidisestablishmentarianism");
    }

    #[test]
    fn chinese_wraps_without_spaces() {
        let lines = wrap("这是一段没有任何空格的中文说明文字用来检查换行", 80, &measure);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| measure(l) <= 80));
        assert_eq!(lines.concat(), "这是一段没有任何空格的中文说明文字用来检查换行");
        let widths: Vec<usize> = lines.iter().map(|l| l.chars().count()).collect();
        assert!(widths[..widths.len() - 1].iter().all(|n| *n == 4), "{widths:?}");
        assert!(widths[widths.len() - 1] <= 4, "{widths:?}");
    }

    #[test]
    fn a_closing_mark_never_opens_a_line() {
        let lines = wrap("一二三四五。六七", 80, &measure);
        assert!(lines.iter().all(|l| !l.starts_with('。')));
        assert_eq!(lines.concat(), "一二三四五。六七");
    }

    #[test]
    fn korean_breaks_between_characters() {
        let lines = wrap("이것은공백이없는한국어문장입니다", 80, &measure);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| measure(l) <= 80));
    }

    #[test]
    fn explicit_breaks_are_kept() {
        let lines = wrap("Buy\nOwned", 500, &measure);
        assert_eq!(lines, ["Buy", "Owned"]);
    }

    #[test]
    fn mixed_text_breaks_both_ways() {
        let lines = wrap("购买 Coquette D10 跑车", 100, &measure);
        assert!(lines.iter().all(|l| measure(l) <= 100));
        assert!(lines.concat().contains("Coquette"));
    }

    #[test]
    fn columns_count_cjk_twice() {
        assert_eq!(columns("Buy"), 3);
        assert_eq!(columns("购买"), 4);
        assert_eq!(columns("Buy 购买"), 8);
        assert_eq!(columns("한국"), 4);
    }

    #[test]
    fn the_grid_wrapper_breaks_chinese_too() {
        let lines = wrap_columns("这是一段没有任何空格的中文说明文字", 8);
        assert!(lines.iter().all(|l| columns(l) <= 8));
        assert_eq!(lines.concat(), "这是一段没有任何空格的中文说明文字");
        assert_eq!(lines[0].chars().count(), 4);
    }

    #[test]
    fn fit_cuts_with_an_ellipsis() {
        assert_eq!(fit("Buy", 10), "Buy");
        assert_eq!(fit("一二三四五", 6), "一二…");
        assert_eq!(columns(&fit("Coquette D10", 8)), 8);
    }

    #[test]
    fn an_empty_line_is_one_empty_line() {
        assert_eq!(wrap("", 100, &measure), [""]);
        assert_eq!(wrap("a\n\nb", 100, &measure), ["a", "", "b"]);
    }
}
