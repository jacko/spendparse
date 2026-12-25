//! Spoken category names and the final label.

use alloc::string::String;
use alloc::vec::Vec;

use crate::examples::same_words;
use crate::words::Words;

/// Full Unicode lowercase.
pub fn full_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            'a'..='z' | '0'..='9' | ' ' | 'а'..='я' | 'ё' => out.push(c),
            'A'..='Z' | 'А'..='Я' => out.push(char::from_u32(c as u32 + 0x20).unwrap_or(c)),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Whether the text, lowercased, is `lower` (no allocation).
pub fn lower_eq(text: &str, lower: &str) -> bool {
    let mut want = lower.chars();
    for c in text.chars() {
        match c {
            'a'..='z' | '0'..='9' | ' ' | 'а'..='я' | 'ё' => {
                if want.next() != Some(c) {
                    return false;
                }
            }
            _ => {
                for l in c.to_lowercase() {
                    if want.next() != Some(l) {
                        return false;
                    }
                }
            }
        }
    }
    want.next().is_none()
}

/// `char::is_alphanumeric`, without the table lookup for the common letters.
pub fn is_alnum(c: char) -> bool {
    matches!(c, 'a'..='z' | '0'..='9' | 'а'..='я' | 'ё' | 'A'..='Z' | 'А'..='Я') || c.is_alphanumeric()
}

fn not_preps<'a>(w: &Words, words: &'a [String]) -> Vec<&'a str> {
    words.iter().map(String::as_str).filter(|x| !w.name_preps.has(x)).collect()
}

/// Label id for the (lowercase) words of a CAT span, or None. Exact form first, then the first word's stem when it
/// points at one label only («продуктам» -> groceries).
pub fn category_of(w: &Words, words: &[String]) -> Option<usize> {
    let ws = not_preps(w, words);
    if ws.is_empty() {
        return None;
    }
    if let Some(l) = w.name_forms.get(&ws.join(" ")) {
        return Some(l as usize);
    }
    let stem: String = ws[0].chars().take(w.stem_len).collect();
    let i = w.name_stems.binary_search_by(|(k, _)| k.as_str().cmp(stem.as_str())).ok()?;
    let labs = &w.name_stems[i].1;
    if labs.len() == 1 { Some(labs[0] as usize) } else { None }
}

/// Label id when the words are exactly a category name from the table (no stem matching).
pub fn name_exact(w: &Words, words: &[String]) -> Option<usize> {
    if words.is_empty() {
        return None;
    }
    w.name_forms.get(&not_preps(w, words).join(" ")).map(|l| l as usize)
}

/// The spoken name as a title: «коммуналку» -> «коммуналка». None if it is not in the table.
pub fn nominative<'a>(w: &'a Words, spoken: &str) -> Option<&'a str> {
    let lower = full_lower(spoken);
    let words: Vec<&str> = lower.split_whitespace().filter(|x| !w.name_preps.has(x)).collect();
    let name = words.join(" ");
    let names = || w.names.chunks_exact(3);
    names()
        .find(|n| n[0] == name)
        .or_else(|| names().find(|n| n.contains(&name)))
        .or_else(|| names().find(|n| same_words(&n[0], &name)))
        .map(|n| n[0].as_str())
}

/// "auto/fuel_lpg" -> "auto".
pub fn top_of(label: &str) -> &str {
    label.split('/').next().unwrap_or(label)
}

/// Final label: a named category as is; for a named top category the description may only pick one of its
/// subcategories. Without a name, the best guess from the description.
pub fn resolve_label<'a>(named: Option<&'a str>, ranked: &[&'a str]) -> Option<&'a str> {
    let Some(named) = named else {
        return ranked.first().copied();
    };
    if named.contains('/') {
        return Some(named);
    }
    ranked.iter().copied().find(|lab| top_of(lab) == named).or(Some(named))
}
