//! Tokens and per-token features. The model was trained on exactly these, so changing them breaks it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::words::Words;

pub const N_FLAGS: usize = 9;

pub fn lower_char(c: char) -> char {
    let o = c as u32;
    if (0x41..=0x5A).contains(&o) || (0x410..=0x42F).contains(&o) {
        return char::from_u32(o + 0x20).unwrap_or(c); // A-Z, А-Я
    }
    if (0x400..=0x40F).contains(&o) {
        return char::from_u32(o + 0x50).unwrap_or(c); // Ѐ-Џ: Ё Є І Ї ...
    }
    if o == 0x490 {
        return 'ґ';
    }
    c
}

pub fn lower(s: &str) -> String {
    s.chars().map(lower_char).collect()
}

pub fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

pub fn is_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || (0x400..=0x4FF).contains(&(c as u32))
}

/// (start, end) spans in chars (code points): words, numbers (1.5к, 5-го, 2,50), and every other char on its own.
pub fn tokenize(w: &Words, text: &[char]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let n = text.len();
    let mut i = 0;
    while i < n {
        let c = text[i];
        if w.spaces.contains(&c) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if is_digit(c) {
            while j < n && is_digit(text[j]) {
                j += 1;
            }
            while j + 1 < n && (text[j] == '.' || text[j] == ',') && is_digit(text[j + 1]) {
                j += 2;
                while j < n && is_digit(text[j]) {
                    j += 1;
                }
            }
            if j + 1 < n && text[j] == '-' && is_letter(text[j + 1]) {
                j += 1;
            }
            while j < n && is_letter(text[j]) {
                j += 1;
            }
        } else if is_letter(c) {
            while j < n {
                let d = text[j];
                let joins = j + 1 < n
                    && ((w.apostrophes.contains(&d) && is_letter(text[j + 1]))
                        || (d == '-' && (is_letter(text[j + 1]) || is_digit(text[j + 1]))));
                if is_letter(d) || is_digit(d) || joins {
                    j += 1;
                } else {
                    break;
                }
            }
        }
        spans.push((i, j));
        i = j;
    }
    spans
}

pub fn fnv1a(data: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in data {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn hash_with(space: u32, prefix: u8, s: &str) -> u32 {
    let mut buf = Vec::with_capacity(2 + s.len());
    buf.push(prefix);
    buf.push(0);
    buf.extend_from_slice(s.as_bytes());
    fnv1a(&buf) % space
}

pub fn word_id(w: &Words, lw: &str) -> u32 {
    hash_with(w.hash_space, b'w', lw)
}

pub fn trigram_ids(w: &Words, lw: &str, max_tri: usize) -> Vec<u32> {
    let mut s: Vec<char> = Vec::with_capacity(lw.len() + 2);
    s.push('^');
    s.extend(lw.chars());
    s.push('$');
    let n = (s.len() - 2).min(max_tri);
    (0..n)
        .map(|k| {
            let t: String = s[k..k + 3].iter().collect();
            hash_with(w.hash_space, b't', &t)
        })
        .collect()
}

pub fn token_flags(w: &Words, tok: &str) -> [u8; N_FLAGS] {
    let lw = lower(tok);
    let first = tok.chars().next().unwrap_or(' ');
    let digits = tok.chars().filter(|&c| is_digit(c)).count();
    let number = digits > 0 && is_digit(first) && tok.chars().all(|c| is_digit(c) || c == '.' || c == ',');
    let punct = tok.chars().count() == 1 && !is_letter(first) && !is_digit(first);
    [
        number as u8,
        (digits > 0) as u8,
        w.number_words.has(&lw) as u8,
        w.months.has(&lw) as u8,
        w.weekdays.has(&lw) as u8,
        w.rel_date.has(&lw) as u8,
        w.currency.has(&lw) as u8,
        punct as u8,
        (lower_char(first) != first) as u8,
    ]
}

/// Everything the model sees for one phrase (its first max_tokens tokens).
pub struct Features {
    /// Char spans of the tokens in the text.
    pub spans: Vec<(usize, usize)>,
    pub tokens: Vec<String>,
    pub word: Vec<u32>,
    pub tri: Vec<Vec<u32>>,
    pub flags: Vec<[u8; N_FLAGS]>,
}

pub fn featurize(w: &Words, chars: &[char], max_tokens: usize, max_tri: usize) -> Features {
    let mut spans = tokenize(w, chars);
    spans.truncate(max_tokens);
    let tokens: Vec<String> = spans.iter().map(|&(a, b)| chars[a..b].iter().collect()).collect();
    let lws: Vec<String> = tokens.iter().map(|t| lower(t)).collect();
    Features {
        word: lws.iter().map(|lw| word_id(w, lw)).collect(),
        tri: lws.iter().map(|lw| trigram_ids(w, lw, max_tri)).collect(),
        flags: tokens.iter().map(|t| token_flags(w, t)).collect(),
        spans,
        tokens,
    }
}
