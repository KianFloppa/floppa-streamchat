//! Turns Unicode emoji in messages into Twemoji images, like Chatterino does,
//! so they look the same on every PC.

use crate::model::{Elem, Emote};
use std::sync::Arc;

const BASE: &str = "https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/72x72/";

/// Characters below U+1F000 that are shown as emoji even without U+FE0F.
const BMP_DEFAULT_EMOJI: &[u32] = &[
    0x231A, 0x231B, 0x23E9, 0x23EA, 0x23EB, 0x23EC, 0x23F0, 0x23F3, 0x25FD, 0x25FE, 0x2614, 0x2615,
    0x2648, 0x2649, 0x264A, 0x264B, 0x264C, 0x264D, 0x264E, 0x264F, 0x2650, 0x2651, 0x2652, 0x2653,
    0x267F, 0x2693, 0x26A1, 0x26AA, 0x26AB, 0x26BD, 0x26BE, 0x26C4, 0x26C5, 0x26CE, 0x26D4, 0x26EA,
    0x26F2, 0x26F3, 0x26F5, 0x26FA, 0x26FD, 0x2705, 0x270A, 0x270B, 0x2728, 0x274C, 0x274E, 0x2753,
    0x2754, 0x2755, 0x2757, 0x2795, 0x2796, 0x2797, 0x27B0, 0x27BF, 0x2B1B, 0x2B1C, 0x2B50, 0x2B55,
];

fn is_bmp_emoji_candidate(c: u32) -> bool {
    matches!(c,
        0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x2199 | 0x21A9 | 0x21AA
        | 0x2300..=0x23FF | 0x24C2 | 0x25AA..=0x25FE | 0x2600..=0x27BF | 0x2934 | 0x2935
        | 0x2B05..=0x2B07 | 0x2B1B | 0x2B1C | 0x2B50 | 0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299)
}

fn is_wide_emoji(c: u32) -> bool {
    (0x1F000..=0x1FAFF).contains(&c)
}

fn is_regional(c: u32) -> bool {
    (0x1F1E6..=0x1F1FF).contains(&c)
}

fn is_modifier(c: u32) -> bool {
    matches!(c, 0xFE0F | 0xFE0E | 0x1F3FB..=0x1F3FF | 0x20E3 | 0xE0020..=0xE007F)
}

/// Length in chars of the emoji sequence starting at chars[i], or 0 if none.
fn emoji_len(chars: &[char], i: usize) -> usize {
    let c = chars[i] as u32;
    let next = chars.get(i + 1).map(|c| *c as u32);
    let starts = if is_regional(c) {
        return if next.is_some_and(is_regional) { 2 } else { 0 };
    } else if is_wide_emoji(c) {
        true
    } else if matches!(c, 0x23 | 0x2A | 0x30..=0x39) {
        // keycaps like 1 + FE0F + 20E3
        let mut j = i + 1;
        if chars.get(j).map(|c| *c as u32) == Some(0xFE0F) {
            j += 1;
        }
        return if chars.get(j).map(|c| *c as u32) == Some(0x20E3) { j + 1 - i } else { 0 };
    } else if is_bmp_emoji_candidate(c) {
        BMP_DEFAULT_EMOJI.contains(&c) || next == Some(0xFE0F)
    } else {
        false
    };
    if !starts || next == Some(0xFE0E) {
        return 0;
    }
    let mut j = i + 1;
    loop {
        while j < chars.len() && is_modifier(chars[j] as u32) {
            j += 1;
        }
        if j + 1 < chars.len() && chars[j] as u32 == 0x200D {
            let n = chars[j + 1] as u32;
            if is_wide_emoji(n) || is_bmp_emoji_candidate(n) {
                j += 2;
                continue;
            }
        }
        break;
    }
    j - i
}

fn twemoji_url(seq: &[char]) -> String {
    let has_zwj = seq.iter().any(|c| *c as u32 == 0x200D);
    let code: Vec<String> = seq
        .iter()
        .filter(|c| has_zwj || **c as u32 != 0xFE0F)
        .map(|c| format!("{:x}", *c as u32))
        .collect();
    format!("{BASE}{}.png", code.join("-"))
}

pub fn contains_emoji(word: &str) -> bool {
    word.chars().any(|c| {
        let c = c as u32;
        c >= 0x1F000 || is_bmp_emoji_candidate(c) || c == 0x20E3
    })
}

pub fn emoji_emote(seq: &str) -> Emote {
    let chars: Vec<char> = seq.chars().collect();
    Emote {
        name: seq.to_string(),
        url: Arc::from(twemoji_url(&chars)),
        size: None,
        scale: 1.0,
        zero_width: false,
        provider: "Emoji",
    }
}

/// Push a word, splitting emoji out as images. Parts of one word are glued together.
pub fn push_word(word: &str, out: &mut Vec<Elem>, plain: impl Fn(&str, &mut Vec<Elem>)) {
    if !contains_emoji(word) {
        plain(word, out);
        return;
    }
    let chars: Vec<char> = word.chars().collect();
    let mut i = 0;
    let mut text_start = 0;
    let mut first = true;
    let glue = |out: &mut Vec<Elem>, first: &mut bool| {
        if !*first {
            out.push(Elem::Glue);
        }
        *first = false;
    };
    while i < chars.len() {
        let n = emoji_len(&chars, i);
        if n > 0 {
            if text_start < i {
                glue(out, &mut first);
                let s: String = chars[text_start..i].iter().collect();
                plain(&s, out);
            }
            glue(out, &mut first);
            let s: String = chars[i..i + n].iter().collect();
            out.push(Elem::Emote(emoji_emote(&s)));
            i += n;
            text_start = i;
        } else {
            i += 1;
        }
    }
    if text_start < chars.len() {
        glue(out, &mut first);
        let s: String = chars[text_start..].iter().collect();
        plain(&s, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn url(s: &str) -> String {
        let c: Vec<char> = s.chars().collect();
        let n = emoji_len(&c, 0);
        twemoji_url(&c[..n])
    }
    #[test]
    fn sequences() {
        assert!(url("😀").ends_with("/1f600.png"));
        assert!(url("👍🏽").ends_with("/1f44d-1f3fd.png"));
        assert!(url("❤️").ends_with("/2764.png"));
        assert!(url("👨‍👩‍👧").ends_with("/1f468-200d-1f469-200d-1f467.png"));
        assert!(url("🇩🇪").ends_with("/1f1e9-1f1ea.png"));
        assert!(url("#️⃣").ends_with("/23-20e3.png"));
        assert_eq!(emoji_len(&"™".chars().collect::<Vec<_>>(), 0), 0);
    }
}
