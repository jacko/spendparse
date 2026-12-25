//! Category examples (the index file) and the k-NN guess.
//!
//! The index file, little endian:
//!     "ENLI" u32 version | u32 dim | u32 n_labels, (u16 len, utf8)[n] | u32 n_entries,
//!     per entry: u16 label, u16 text_len, text, f32 vec[dim]
//!     | u16 len, utf8: the version of the model that made the vectors (may be missing)

use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;
use crate::categories::full_lower;
use crate::model::Reader;

const VERSION: u32 = 1;
pub const K: usize = 5;
/// What the likeness of the letters (0 to 1) adds to the likeness of the vectors. The model does not tell apart
/// categories made after its training, nor rare words; the letters do.
const LETTERS: f32 = 0.6;

/// The three-letter pieces of the words, with the spaces around them: sorted, each once, a piece in one number.
fn pieces(text: &str) -> Vec<u64> {
    let mut s = vec![' '];
    for c in full_lower(text).chars() {
        let c = if c == 'ё' {
            'е'
        } else if c.is_alphanumeric() {
            c
        } else {
            ' '
        };
        if c != ' ' || s[s.len() - 1] != ' ' {
            s.push(c);
        }
    }
    if s[s.len() - 1] != ' ' {
        s.push(' ');
    }
    let mut p: Vec<u64> = s.windows(3).map(|w| w.iter().fold(0, |n, &c| n << 21 | c as u64)).collect();
    p.sort_unstable();
    p.dedup();
    p
}

/// The share of common pieces, 0 to 1 (Dice).
fn likeness(a: &[u64], b: &[u64]) -> f32 {
    let common = a.iter().filter(|x| b.binary_search(x).is_ok()).count();
    2.0 * common as f32 / (a.len() + b.len()).max(1) as f32
}

/// Words that say nothing about the category: «сделал причёску» is «причёска», «сходил к врачу» is «врач».
const LINKS: [&str; 25] = [
    "а", "в", "во", "для", "до", "еще", "за", "и", "из", "к", "ко", "мне", "на", "нам", "о", "от", "по", "про", "с",
    "себ", "со", "там", "тут", "у", "же",
];
const VERBS: [&str; 25] = [
    "брал",
    "был",
    "взял",
    "делал",
    "ездил",
    "заехал",
    "заказал",
    "заплатил",
    "заскочил",
    "зашел",
    "зашл",
    "купил",
    "оплат",
    "оплатил",
    "покупал",
    "покупк",
    "потратил",
    "пошел",
    "пошл",
    "приобрел",
    "сбегал",
    "сделал",
    "сходил",
    "съездил",
    "ходил",
];

/// A word without its ending: «ресница», «ресницы» and «ресниц» are one, so are «подстригся» and «подстриг».
fn stem(word: &str) -> &str {
    let cut = |w: &str, n: usize| w.chars().count() >= n;
    let w = word.strip_suffix("ся").or(word.strip_suffix("сь")).filter(|w| cut(w, 4)).unwrap_or(word);
    let s = w.trim_end_matches(|c| "аеиоуыэюяйь".contains(c));
    if cut(s, 3) { s } else { w }
}

/// The words of a description without endings, sorted: (all but the links, those without the common verbs too).
fn keys(text: &str) -> (String, String) {
    let text = full_lower(text).replace('ё', "е");
    let mut words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(stem)
        .filter(|w| !LINKS.contains(w))
        .collect();
    words.sort_unstable();
    let all = words.join(" ");
    words.retain(|w| !VERBS.contains(w));
    (all, words.join(" "))
}

/// Whether two names are the same words in any form: «работа» and «Работы».
pub fn same_words(a: &str, b: &str) -> bool {
    let (x, y) = (keys(a).0, keys(b).0);
    if x.is_empty() { full_lower(a.trim()) == full_lower(b.trim()) } else { x == y }
}

/// Whether the speech recognition could hear one for the other: every word is the same or differs in one letter, which
/// is lost, added or sounds alike («касметолог», «стришка», «рестница»). Short words must be the same.
fn sounds_like(a: &str, b: &str) -> bool {
    const ALIKE: [&str; 11] = ["аеиоуыэюяй", "бп", "вф", "гк", "дт", "жш", "зс", "шщ", "чщ", "цс", "тц"];
    fn word(a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        if a.len().min(b.len()) < 6 || a.len().abs_diff(b.len()) > 1 {
            return false;
        }
        let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        if a.len() == b.len() {
            return a[i + 1..] == b[i + 1..] && ALIKE.iter().any(|s| s.contains(a[i]) && s.contains(b[i]));
        }
        let (long, short) = if a.len() > b.len() { (a, b) } else { (b, a) };
        long[i + 1..] == short[i..]
    }
    let (mut x, mut y) = (a.split(' '), b.split(' '));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) if word(a, b) => (),
            _ => return false,
        }
    }
}

pub struct Index {
    pub dim: usize,
    /// Label names: the model's labels first, then any the app added.
    pub labels: Vec<String>,
    pub entry_label: Vec<u16>,
    pub texts: Vec<String>,
    pub vecs: Vec<f32>,
    /// The version of the model that made the vectors. Empty if the file does not say.
    pub version: String,
    pieces: Vec<Vec<u64>>,
    keys: Vec<(String, String)>,
    /// How many entries came with the index file; those after them are the user's own.
    shipped: usize,
}

impl Index {
    pub fn empty(dim: usize, labels: &[String]) -> Index {
        Index {
            dim,
            labels: labels.to_vec(),
            entry_label: Vec::new(),
            texts: Vec::new(),
            vecs: Vec::new(),
            version: String::new(),
            pieces: Vec::new(),
            keys: Vec::new(),
            shipped: 0,
        }
    }

    /// An index file; its labels must start with the model's.
    pub fn load(bytes: &[u8], model_labels: &[String]) -> Result<Index, Error> {
        let mut r = Reader { b: bytes, p: 0 };
        if r.take(4)? != b"ENLI" {
            return Err(Error::Format("not a spendparse index file"));
        }
        if r.u32()? != VERSION {
            return Err(Error::Format("unsupported index file version"));
        }
        let dim = r.u32()? as usize;
        let nl = r.u32()? as usize;
        let mut labels = Vec::new();
        for _ in 0..nl {
            let n = r.u16()? as usize;
            labels.push(r.str(n)?);
        }
        if labels.len() < model_labels.len() || labels.iter().zip(model_labels).any(|(a, b)| a != b) {
            return Err(Error::Format("the labels of the index differ from the model's"));
        }
        let ne = r.u32()? as usize;
        let mut ix = Index {
            dim,
            labels,
            entry_label: r.room(ne),
            texts: Vec::new(),
            vecs: r.room(ne.saturating_mul(dim)),
            version: String::new(),
            pieces: Vec::new(),
            keys: Vec::new(),
            shipped: ne,
        };
        for _ in 0..ne {
            let lab = r.u16()?;
            if lab as usize >= ix.labels.len() {
                return Err(Error::Format("index entry with an unknown label"));
            }
            let n = r.u16()? as usize;
            let text = r.str(n)?;
            ix.pieces.push(pieces(&text));
            ix.keys.push(keys(&text));
            ix.texts.push(text);
            ix.entry_label.push(lab);
            ix.vecs.extend(r.f32s(dim)?);
        }
        if r.p < bytes.len() {
            let n = r.u16()? as usize;
            ix.version = r.str(n)?;
        }
        Ok(ix)
    }

    pub fn len(&self) -> usize {
        self.entry_label.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entry_label.is_empty()
    }

    /// Id of a label name, added if new (the app's own categories).
    pub fn label_id(&mut self, name: &str) -> usize {
        if let Some(i) = self.labels.iter().position(|l| l == name) {
            return i;
        }
        self.labels.push(String::from(name));
        self.labels.len() - 1
    }

    pub fn push(&mut self, label: usize, text: &str, vec: &[f32]) {
        self.entry_label.push(label as u16);
        self.texts.push(String::from(text));
        self.vecs.extend_from_slice(vec);
        self.pieces.push(pieces(text));
        self.keys.push(keys(text));
    }

    /// The examples that name the same thing as the text: the very text, else the same words in any form, else those
    /// without the common verbs, else those that sound like them.
    fn same(&self, text: &str, among: core::ops::Range<usize>) -> Vec<usize> {
        let lower = full_lower(text.trim());
        let (all, content) = keys(text);
        let pick = |f: &dyn Fn(usize) -> bool| among.clone().filter(|&i| f(i)).collect::<Vec<usize>>();
        let mut found = pick(&|i| full_lower(self.texts[i].trim()) == lower);
        if found.is_empty() && !all.is_empty() {
            found = pick(&|i| self.keys[i].0 == all);
        }
        if found.is_empty() && !content.is_empty() {
            found = pick(&|i| self.keys[i].1 == content);
            if found.is_empty() {
                found = pick(&|i| sounds_like(&self.keys[i].1, &content));
            }
        }
        found
    }

    /// The label the user last gave to this description, in any form of its words.
    pub fn own_label(&self, text: &str) -> Option<usize> {
        self.same(text, self.shipped..self.len()).last().map(|&i| self.entry_label[i] as usize)
    }

    /// A category of the user's own whose name the description starts with («хобби краски»): its label and the other words.
    pub fn own_category<'a>(&self, text: &'a str) -> Option<(usize, &'a str)> {
        (self.shipped..self.len()).rev().find_map(|i| {
            let (label, name) = (self.entry_label[i] as usize, self.texts[i].as_str());
            if self.labels[label] != name {
                return None;
            }
            let last = name.split_whitespace().count().checked_sub(1)?;
            let word = text.split_whitespace().nth(last)?;
            let end = word.as_ptr() as usize - text.as_ptr() as usize + word.len();
            same_words(&text[..end], name).then(|| (label, &text[end..]))
        })
    }

    /// Weighted k-NN vote for a description and its vector: (label ids ranked, confidence of the first). When examples
    /// name the same thing, only they vote. The vote decides the first labels; the rest follow by each label's best
    /// single similarity.
    pub fn knn(&self, text: &str, q: &[f32]) -> (Vec<usize>, f32) {
        let n = self.len();
        if n == 0 {
            return (Vec::new(), 0.0);
        }
        let p = pieces(text);
        let sims: Vec<f32> = (0..n)
            .map(|i| {
                let cos: f32 = self.vecs[i * self.dim..(i + 1) * self.dim].iter().zip(q).map(|(a, b)| a * b).sum();
                cos + LETTERS * likeness(&self.pieces[i], &p)
            })
            .collect();
        // top-k by similarity, highest first
        let mut voters = self.same(text, 0..n);
        if voters.is_empty() {
            voters = (0..n).collect();
        }
        let mut top: Vec<usize> = Vec::with_capacity(K + 1);
        for i in voters {
            let pos = top.iter().position(|&j| sims[i] > sims[j]).unwrap_or(top.len());
            if pos < K {
                top.insert(pos, i);
                top.truncate(K);
            }
        }
        let mut votes: Vec<(usize, f32)> = Vec::new();
        for &i in &top {
            let lab = self.entry_label[i] as usize;
            let w = sims[i].max(0.0);
            match votes.iter_mut().find(|(l, _)| *l == lab) {
                Some(v) => v.1 += w,
                None => votes.push((lab, w)),
            }
        }
        votes.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(core::cmp::Ordering::Equal)); // stable
        let total: f32 = votes.iter().map(|v| v.1).sum();
        let conf = votes[0].1 / if total == 0.0 { 1.0 } else { total };
        let mut best = vec![f32::NEG_INFINITY; self.labels.len()];
        for i in 0..n {
            let l = self.entry_label[i] as usize;
            if sims[i] > best[l] {
                best[l] = sims[i];
            }
        }
        let mut rest: Vec<usize> =
            (0..best.len()).filter(|&l| best[l] > f32::NEG_INFINITY && !votes.iter().any(|v| v.0 == l)).collect();
        rest.sort_by(|&a, &b| best[b].partial_cmp(&best[a]).unwrap_or(core::cmp::Ordering::Equal));
        let mut ranked: Vec<usize> = votes.iter().map(|v| v.0).collect();
        ranked.extend(rest);
        (ranked, conf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_label_is_the_last_correction() {
        let labels = [String::from("a"), String::from("b")];
        let mut ix = Index::empty(1, &labels);
        ix.push(0, "билеты", &[1.0]);
        ix.shipped = 1;
        assert_eq!(ix.own_label("билеты"), None); // a shipped example is not the user's word
        ix.push(1, "Билеты", &[1.0]);
        assert_eq!(ix.own_label("билеты "), Some(1));
        ix.push(0, "билеты", &[1.0]);
        assert_eq!(ix.own_label("БИЛЕТЫ"), Some(0));
        assert_eq!(ix.own_label("купил билет"), Some(0));
        assert_eq!(ix.own_label("билеты в кино"), None);
    }

    #[test]
    fn own_category_starts_the_description() {
        let labels = [String::from("a"), String::from("Дом и сад"), String::from("a/работа")];
        let mut ix = Index::empty(1, &labels);
        for (label, text) in [(1, "Дом и сад"), (2, "работа"), (0, "a b")] {
            ix.push(label, text, &[1.0]);
        }
        assert_eq!(ix.own_category("дом и сад семена"), Some((1, " семена")));
        assert_eq!(ix.own_category("дом"), None);
        assert_eq!(ix.own_category("семена дом и сад"), None);
        assert_eq!(ix.own_category("работа сантехника"), None);
    }

    #[test]
    fn forms_and_misheard_words_are_the_same() {
        for (a, b) in [
            ("Ресница", "ресницы"),
            ("подстриглась", "Подстригся"),
            ("пива", "пиво"),
            ("сделал причёску", "прическа"),
            ("была у врача", "врач"),
        ] {
            assert!(sounds_like(&keys(a).1, &keys(b).1), "{a} {b}");
        }
        for (a, b) in
            [("рестницы", "ресницы"), ("касметолог", "косметолог"), ("стришка", "стрижка"), ("постригся", "подстригся")]
        {
            assert!(sounds_like(&keys(a).1, &keys(b).1), "{a} {b}");
        }
        for (a, b) in [
            ("лестница", "ресница"),
            ("коробки", "коронки"),
            ("крестины", "креатин"),
            ("кот", "кит"),
            ("пиво", "пиво с рыбой"),
        ] {
            assert!(!sounds_like(&keys(a).1, &keys(b).1), "{a} {b}");
        }
        assert_eq!(keys("купил").1, "");
        for (a, b) in [("работа", "Работы"), ("парковка и гараж", "гараж и парковка"), ("налог", "налоги"), ("У", "у")]
        {
            assert!(same_words(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("гараж", "гараж и парковка"),
            ("газ", "газон"),
            ("рабочие", "работы"),
            ("у", "и"),
            ("рестницы", "ресницы"),
        ] {
            assert!(!same_words(a, b), "{a} {b}");
        }
    }

    #[test]
    fn letters_decide_between_equal_vectors() {
        let mut ix = Index::empty(1, &[String::from("health"), String::from("care")]);
        for (label, text) in [
            (0, "стоматолог"),
            (0, "терапевт"),
            (0, "узи"),
            (1, "стрижка"),
            (1, "стрижка бороды"),
            (1, "стрижка детская"),
        ] {
            ix.push(label, text, &[1.0]);
        }
        assert_eq!(ix.knn("Стрижка", &[1.0]).0, [1, 0]);
        assert_eq!(likeness(&pieces("Ёлка!"), &pieces("елка")), 1.0);
        assert_eq!(likeness(&pieces(""), &pieces("елка")), 0.0);
    }
}
