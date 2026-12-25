//! Labelled example descriptions and the category guess: the k-NN vote among them.
//!
//! The last section of the model file, little endian:
//!     "EXMP" u32 n | n entries: u16 label, u16 text_len, text (utf8) | f32 scale | i8 vectors [n, vec]  (value = q * scale)

use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;
use crate::categories::{full_lower, is_alnum, lower_eq};
use crate::model::Reader;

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
        } else if is_alnum(c) {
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

/// The share of common pieces, 0 to 1 (Dice), of two texts with so many pieces each.
fn likeness(common: usize, a: usize, b: usize) -> f32 {
    2.0 * common as f32 / (a + b).max(1) as f32
}

/// The rules by which two descriptions name the same thing in one language.
#[derive(Clone)]
pub struct Same {
    /// Words that say nothing about the category: «сделал причёску» is «причёска», «сходил к врачу» is «врач».
    links: Vec<String>,
    verbs: Vec<String>,
    /// The first of these that leaves three letters is cut. Empty: the Russian endings.
    endings: Vec<String>,
    /// Groups of letters that sound alike.
    alike: Vec<String>,
}

fn cut_russian(word: &str) -> &str {
    let cut = |w: &str, n: usize| w.chars().count() >= n;
    let w = word.strip_suffix("ся").or(word.strip_suffix("сь")).filter(|w| cut(w, 4)).unwrap_or(word);
    let s = w.trim_end_matches(|c| "аеиоуыэюяйь".contains(c));
    if cut(s, 3) { s } else { w }
}

/// Whether the words are the same or differ in one letter, which is lost, added or sounds alike.
fn word_sounds_like(alike: &[String], a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (la, lb) = (a.chars().count(), b.chars().count());
    if la.min(lb) < 6 || la.abs_diff(lb) > 1 {
        return false;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let i = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if a.len() == b.len() {
        return a[i + 1..] == b[i + 1..] && alike.iter().any(|s| s.contains(a[i]) && s.contains(b[i]));
    }
    let (long, short) = if a.len() > b.len() { (a, b) } else { (b, a) };
    long[i + 1..] == short[i..]
}

impl Same {
    pub fn new(links: Vec<String>, verbs: Vec<String>, endings: Vec<String>, alike: Vec<String>) -> Same {
        let mut s = Same { links, verbs, endings, alike };
        s.links = s.links.iter().map(|w| String::from(s.stem(w))).collect();
        s.verbs = s.verbs.iter().map(|w| String::from(s.stem(w))).collect();
        s
    }

    /// For the models whose file does not bring these lists.
    pub fn russian() -> Same {
        const LINKS: &str = "а в во для до еще за и из к ко мне на нам о от по про с себ со там тут у же";
        const VERBS: &str = "брал был взял делал ездил заехал заказал заплатил заскочил зашел зашл купил оплат оплатил покупал покупк потратил пошел пошл приобрел сбегал сделал сходил съездил ходил";
        const ALIKE: &str = "аеиоуыэюяй бп вф гк дт жш зс шщ чщ цс тц";
        let list = |s: &str| s.split(' ').map(String::from).collect();
        Same::new(list(LINKS), list(VERBS), Vec::new(), list(ALIKE))
    }

    /// Only the forms of the words: the verbs and the letters that sound alike come with a model.
    #[cfg(feature = "c-api")]
    fn english() -> Same {
        const LINKS: &str = "a an and at by for from in it my new of on our that the their this to up with your";
        let list = |s: &str| s.split(' ').map(String::from).collect();
        Same::new(list(LINKS), Vec::new(), list("ies ie es s y e"), Vec::new())
    }

    /// A word without its ending: «ресница», «ресницы» and «ресниц» are one, so are «подстригся» and «подстриг».
    fn stem<'a>(&self, word: &'a str) -> &'a str {
        if self.endings.is_empty() {
            return cut_russian(word);
        }
        if word.ends_with("ss") {
            return word; // «dress»
        }
        let cut = |e: &String| word.strip_suffix(e.as_str()).filter(|s| s.chars().count() >= 3);
        self.endings.iter().find_map(cut).unwrap_or(word)
    }

    /// The words of a description without endings, sorted: (all but the links, those without the common verbs too).
    fn keys(&self, text: &str) -> (String, String) {
        let text = full_lower(text).replace('ё', "е");
        let mut words: Vec<&str> = text
            .split(|c: char| !is_alnum(c))
            .filter(|w| !w.is_empty())
            .map(|w| self.stem(w))
            .filter(|w| !self.links.iter().any(|l| l == w))
            .collect();
        words.sort_unstable();
        let all = words.join(" ");
        words.retain(|w| !self.verbs.iter().any(|v| v == w));
        (all, words.join(" "))
    }

    /// Whether two names are the same words in any form: «работа» and «Работы».
    pub fn words(&self, a: &str, b: &str) -> bool {
        let (x, y) = (self.keys(a).0, self.keys(b).0);
        if x.is_empty() { full_lower(a.trim()) == full_lower(b.trim()) } else { x == y }
    }

    /// The same in any language there is a model for: their alphabets differ, so the endings of one do not touch the other.
    #[cfg(feature = "c-api")]
    pub fn words_of_any_language(a: &str, b: &str) -> bool {
        Same::russian().words(a, b) || Same::english().words(a, b)
    }

    /// Whether the speech recognition could hear one for the other: «касметолог», «стришка», «рестница». Short words must
    /// be the same.
    fn sounds_like(&self, a: &str, b: &str) -> bool {
        let (mut x, mut y) = (a.split(' '), b.split(' '));
        loop {
            match (x.next(), y.next()) {
                (None, None) => return true,
                (Some(a), Some(b)) if word_sounds_like(&self.alike, a, b) => (),
                _ => return false,
            }
        }
    }
}

/// Piece -> the examples that hold it, in their order. A hash table with open addressing (alloc has no HashMap);
/// a slot is free while its list number is 0.
#[derive(Default)]
struct Holders {
    keys: Vec<u64>,
    list: Vec<u32>,
    lists: Vec<Vec<u32>>,
}

impl Holders {
    fn slot(&self, piece: u64) -> usize {
        let mask = self.keys.len() - 1;
        let mut i = (piece.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as usize & mask;
        while self.list[i] != 0 && self.keys[i] != piece {
            i = (i + 1) & mask;
        }
        i
    }

    fn get(&self, piece: u64) -> &[u32] {
        if self.keys.is_empty() {
            return &[];
        }
        match self.list[self.slot(piece)] {
            0 => &[],
            l => &self.lists[l as usize - 1],
        }
    }

    fn push(&mut self, piece: u64, example: u32) {
        if self.lists.len() * 2 >= self.keys.len() {
            let n = (self.keys.len() * 2).max(1024);
            let keys = core::mem::replace(&mut self.keys, vec![0; n]);
            let list = core::mem::replace(&mut self.list, vec![0; n]);
            for (k, l) in keys.into_iter().zip(list).filter(|x| x.1 != 0) {
                let i = self.slot(k);
                (self.keys[i], self.list[i]) = (k, l);
            }
        }
        let i = self.slot(piece);
        if self.list[i] == 0 {
            self.lists.push(Vec::new());
            (self.keys[i], self.list[i]) = (piece, self.lists.len() as u32);
        }
        self.lists[self.list[i] as usize - 1].push(example);
    }
}

pub struct Examples {
    pub dim: usize,
    /// Label names: the model's labels first, then any the app added.
    pub labels: Vec<String>,
    pub entry_label: Vec<u16>,
    pub texts: Vec<String>,
    /// The vectors of the examples of the model file as they are in it (value = q * scale), then the user's own.
    shipped_vecs: Vec<i8>,
    scale: f32,
    own_vecs: Vec<f32>,
    /// The examples that hold each piece, and how many pieces each example has.
    holders: Holders,
    n_pieces: Vec<u32>,
    same: Same,
    keys: Vec<(String, String)>,
    /// How many entries came with the model file; those after them are the user's own.
    shipped: usize,
}

impl Examples {
    pub fn empty(dim: usize, labels: &[String], same: &Same) -> Examples {
        Examples {
            dim,
            same: same.clone(),
            labels: labels.to_vec(),
            entry_label: Vec::new(),
            texts: Vec::new(),
            shipped_vecs: Vec::new(),
            scale: 1.0,
            own_vecs: Vec::new(),
            holders: Holders::default(),
            n_pieces: Vec::new(),
            keys: Vec::new(),
            shipped: 0,
        }
    }

    pub(crate) fn read(r: &mut Reader, dim: usize, labels: &[String], same: &Same) -> Result<Examples, Error> {
        if r.take(4)? != b"EXMP" {
            return Err(Error::Format("the model file has no examples"));
        }
        let n = r.u32()? as usize;
        let mut e = Examples { shipped: n, ..Examples::empty(dim, labels, same) };
        (e.entry_label, e.texts, e.n_pieces, e.keys) = (r.room(n), r.room(n), r.room(n), r.room(n));
        for _ in 0..n {
            let label = r.u16()?;
            if label as usize >= labels.len() {
                return Err(Error::Format("an example with an unknown label"));
            }
            let len = r.u16()? as usize;
            let text = r.str(len)?;
            e.add_pieces(&text);
            e.keys.push(e.same.keys(&text));
            e.texts.push(text);
            e.entry_label.push(label);
        }
        e.scale = r.f32s(1)?[0];
        let q = r.take(n.checked_mul(dim).ok_or(Error::Format("bad size"))?)?;
        e.shipped_vecs = q.iter().map(|&b| b as i8).collect();
        Ok(e)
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
        self.own_vecs.extend_from_slice(vec);
        self.add_pieces(text);
        self.keys.push(self.same.keys(text));
    }

    fn add_pieces(&mut self, text: &str) {
        let p = pieces(text);
        let i = self.n_pieces.len() as u32;
        for &piece in &p {
            self.holders.push(piece, i);
        }
        self.n_pieces.push(p.len() as u32);
    }

    /// The examples that name the same thing as the text: the very text, else the same words in any form, else those
    /// without the common verbs, else those that sound like them.
    fn same_thing(&self, text: &str, among: impl Iterator<Item = usize> + Clone) -> Vec<usize> {
        let lower = full_lower(text.trim());
        let (all, content) = self.same.keys(text);
        let pick = |f: &dyn Fn(usize) -> bool| among.clone().filter(|&i| f(i)).collect::<Vec<usize>>();
        let mut found = pick(&|i| lower_eq(self.texts[i].trim(), &lower));
        if found.is_empty() && !all.is_empty() {
            found = pick(&|i| self.keys[i].0 == all);
        }
        if found.is_empty() && !content.is_empty() {
            found = pick(&|i| self.keys[i].1 == content);
            if found.is_empty() {
                found = pick(&|i| self.same.sounds_like(&self.keys[i].1, &content));
            }
        }
        found
    }

    /// The label the user last gave to this description, in any form of its words.
    pub fn own_label(&self, text: &str) -> Option<usize> {
        self.same_thing(text, self.shipped..self.len()).last().map(|&i| self.entry_label[i] as usize)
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
            self.same.words(&text[..end], name).then(|| (label, &text[end..]))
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
        // Eight examples at a time: each sum adds its products in order, but the eight do not wait for one another.
        const ROWS: usize = 8;
        let dim = self.dim;
        let (q, scale) = (&q[..dim], self.scale);
        let mut sims = vec![0.0f32; n];
        let (shipped, own) = sims.split_at_mut(self.shipped);
        for (rows, out) in self.shipped_vecs.chunks(ROWS * dim).zip(shipped.chunks_mut(ROWS)) {
            let mut sum = [-0.0f32; ROWS];
            if out.len() == ROWS {
                for j in 0..dim {
                    for k in 0..ROWS {
                        sum[k] += rows[k * dim + j] as f32 * scale * q[j];
                    }
                }
            } else {
                for (k, row) in rows.chunks(dim).enumerate() {
                    sum[k] = row.iter().zip(q).map(|(&a, b)| a as f32 * scale * b).sum();
                }
            }
            out.copy_from_slice(&sum[..out.len()]);
        }
        for (row, out) in self.own_vecs.chunks(dim).zip(own) {
            *out = row.iter().zip(q).map(|(a, b)| a * b).sum();
        }
        let mut common = vec![0u32; n];
        for piece in &p {
            for &i in self.holders.get(*piece) {
                common[i as usize] += 1;
            }
        }
        for (i, s) in sims.iter_mut().enumerate() {
            *s += LETTERS * likeness(common[i] as usize, self.n_pieces[i] as usize, p.len());
        }
        // An example that names the same thing shares a piece with the text: the start of a word or, if the first
        // letters were misheard, a later part of it (such words have six letters or more).
        let mut voters = if p.is_empty() {
            self.same_thing(text, 0..n)
        } else {
            self.same_thing(text, (0..n).filter(|&i| common[i] > 0))
        };
        if voters.is_empty() {
            voters = (0..n).collect();
        }
        // top-k by similarity, highest first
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

    #[cfg(feature = "c-api")]
    #[test]
    fn words_in_any_form() {
        let same = Same::words_of_any_language;
        assert!(same("работа", "Работы") && same("Hobby", "hobbies") && same("The cars", "car"));
        assert!(same("Pets", "pet") && !same("car", "cat") && !same("кафе", "cafe"));
    }

    #[test]
    fn own_label_is_the_last_correction() {
        let labels = [String::from("a"), String::from("b")];
        let mut ix = Examples::empty(1, &labels, &Same::russian());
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
        let mut ix = Examples::empty(1, &labels, &Same::russian());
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
        let ru = Same::russian();
        for (a, b) in [
            ("Ресница", "ресницы"),
            ("подстриглась", "Подстригся"),
            ("пива", "пиво"),
            ("сделал причёску", "прическа"),
            ("была у врача", "врач"),
        ] {
            assert!(ru.sounds_like(&ru.keys(a).1, &ru.keys(b).1), "{a} {b}");
        }
        for (a, b) in
            [("рестницы", "ресницы"), ("касметолог", "косметолог"), ("стришка", "стрижка"), ("постригся", "подстригся")]
        {
            assert!(ru.sounds_like(&ru.keys(a).1, &ru.keys(b).1), "{a} {b}");
        }
        for (a, b) in [
            ("лестница", "ресница"),
            ("коробки", "коронки"),
            ("крестины", "креатин"),
            ("кот", "кит"),
            ("пиво", "пиво с рыбой"),
        ] {
            assert!(!ru.sounds_like(&ru.keys(a).1, &ru.keys(b).1), "{a} {b}");
        }
        assert_eq!(ru.keys("купил").1, "");
        for (a, b) in [("работа", "Работы"), ("парковка и гараж", "гараж и парковка"), ("налог", "налоги"), ("У", "у")]
        {
            assert!(ru.words(a, b), "{a} {b}");
        }
        for (a, b) in [
            ("гараж", "гараж и парковка"),
            ("газ", "газон"),
            ("рабочие", "работы"),
            ("у", "и"),
            ("рестницы", "ресницы"),
        ] {
            assert!(!ru.words(a, b), "{a} {b}");
        }
    }

    #[test]
    fn english_forms_are_the_same() {
        let list = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let en = Same::new(list("a the my this"), list("got bought"), list("ies ie es s y e"), list("aeiouy sz"));
        for (a, b) in [
            ("Groceries", "grocery"),
            ("movie", "movies"),
            ("two boxes", "two box"),
            ("dress", "the dress"),
            ("this", "a"),
        ] {
            assert_eq!(en.keys(a).0, en.keys(b).0, "{a} {b}");
        }
        assert_eq!(en.keys("got my nails").1, en.keys("nail").1);
        assert!(en.sounds_like(&en.keys("dentest").1, &en.keys("dentist").1));
        assert!(!en.words("gas", "gate"));
    }

    #[test]
    fn letters_decide_between_equal_vectors() {
        let mut ix = Examples::empty(1, &[String::from("health"), String::from("care")], &Same::russian());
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
        assert_eq!(pieces("Ёлка!"), pieces("елка"));
    }

    #[test]
    fn the_same_thing_shares_a_piece() {
        let ru = Same::russian();
        for (a, b) in [
            ("У", "у"),
            ("ТВ", "тв"),
            ("ёж", "еж"),
            ("сделал причёску", "прическа"),
            ("фетеринар", "ветеринар"),
            ("етеринар", "ветеринар"),
            ("атопление", "отопление"),
            ("билеты кино", "кина билет"),
        ] {
            assert!(ru.words(a, b) || ru.sounds_like(&ru.keys(a).1, &ru.keys(b).1), "{a} {b}");
            assert!(pieces(a).iter().any(|p| pieces(b).contains(p)), "{a} {b}");
        }
    }
}
