//! Offline parser of spoken expenses with no dependencies: a transcript in (from tinyASR or typed), expense items out.
//!
//! «вчера кофе 85 и такси 250» -> two items, each with amount, currency, date, description and category.
//!
//! A model is one file the caller hands over as bytes, like `models/ru.model`. It holds
//! - the tagger and description encoder (int8 weights),
//! - the word lists of the rules (number words, months, currencies, date words, spoken category names),
//! - labelled example descriptions: a description's category is the k-NN vote among them. The app may add its own
//!   ([`Parser::add_example`]), also for categories the model never saw.
//!
//! The category: if the speaker named it («на продукты хлеб 50») it is taken as is (a named top category may only be
//! refined to one of its subcategories); otherwise it is guessed from the description.
//!
//! ```no_run
//! # let read = |p: &str| std::fs::read(p).unwrap();
//! let p = spendparse::Parser::load(&read("models/ru.model")).unwrap();
//! let today = spendparse::Date::parse("2026-12-07").unwrap();
//! println!("{}", p.parse("вчера кофе 85", today).to_json(&p, false));
//! ```

#![cfg_attr(all(not(feature = "std"), not(test)), no_std)]
#![deny(unsafe_code)]
#![allow(clippy::needless_range_loop)]

#[macro_use]
extern crate alloc;

pub mod assemble;
pub mod categories;
mod english;
pub mod examples;
pub mod features;
#[cfg(feature = "c-api")]
mod ffi;
mod json;
mod math;
pub mod model;
#[cfg(all(not(feature = "std"), feature = "c-api", not(test)))]
mod no_std_runtime;
pub mod normalize;
pub mod words;

use alloc::string::String;
use alloc::vec::Vec;

pub use examples::Examples;
pub use model::{FORMAT, Model};
pub use normalize::Date;

use categories::{resolve_label, top_of};
use json::Json;
use model::Reader;

#[derive(Debug)]
pub enum Error {
    /// The file is not what it should be.
    Format(&'static str),
    /// A tensor or word list the runtime needs is not in the file.
    Missing(String),
    /// A tensor has an unexpected shape.
    Shape(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Format(s) => write!(f, "{s}"),
            Error::Missing(s) => write!(f, "missing {s}"),
            Error::Shape(s) => write!(f, "unexpected shape of {s}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// One expense.
#[derive(Clone, Debug)]
pub struct Item {
    pub amount: Option<f64>,
    /// "UAH", "USD", "EUR" or "GBP"; the default one when none was said ([`Parser::set_default_currency`]).
    pub currency: &'static str,
    pub date: Date,
    /// The description as said (None if there is none).
    pub desc: Option<String>,
    /// Final category label (None when there is neither a name nor a description).
    pub category: Option<String>,
    /// The category the speaker named, if any.
    pub named: Option<String>,
    /// The words that named it, in the nominative, when there is no description: a title for the expense, and what to
    /// remember if the user picks another category.
    pub spoken: Option<String>,
    /// How sure the guess from the description is, 0..1 (None without a description).
    pub confidence: Option<f32>,
    /// The final label, then the next guesses (inside the named category, if one was named); at most 3.
    pub top3: Vec<String>,
    /// No amount, or no way to tell the category.
    pub needs_review: bool,
    /// Token indices of the description.
    pub desc_idx: Vec<usize>,
    /// The description vector (what the examples are compared with).
    pub vec: Option<Vec<f32>>,
}

/// The result for one phrase.
pub struct Parsed {
    pub text: String,
    pub tokens: Vec<String>,
    /// Tag id per token (names: [`Parser::tag_names`]).
    pub tags: Vec<usize>,
    pub items: Vec<Item>,
    features: features::Features,
    logits: Vec<f32>,
}

pub struct Parser {
    pub model: Model,
    pub examples: Examples,
}

impl Parser {
    pub fn load(model: &[u8]) -> Result<Parser, Error> {
        let mut r = Reader { b: model, p: 0 };
        let model = Model::read(&mut r)?;
        let examples = Examples::read(&mut r, model.config.vec, &model.words.labels, &model.words.same)?;
        if r.p != r.b.len() {
            return Err(Error::Format("something after the end of the model"));
        }
        Ok(Parser { model, examples })
    }

    /// The version of the model, like "ru-1".
    pub fn version(&self) -> &str {
        &self.model.words.version
    }

    /// The currency of an amount said without one: "UAH", "USD", "EUR" or "GBP". False (and no change) for any other.
    pub fn set_default_currency(&mut self, code: &str) -> bool {
        let known = normalize::currency_code(code);
        self.model.words.default_currency = known.unwrap_or(self.model.words.default_currency);
        known.is_some()
    }

    pub fn tag_names(&self) -> &[String] {
        &self.model.words.tags
    }

    pub fn parse(&self, text: &str, today: Date) -> Parsed {
        let m = &self.model;
        let w = &m.words;
        let chars: Vec<char> = text.chars().collect();
        let f = features::featurize(w, &chars, m.config.max_tokens, m.config.max_tri);
        let nt = m.config.n_tags;
        if f.tokens.is_empty() {
            return Parsed {
                text: String::from(text),
                tokens: Vec::new(),
                tags: Vec::new(),
                items: Vec::new(),
                features: f,
                logits: Vec::new(),
            };
        }
        let h = m.encode(&f);
        let logits = m.tag_logits(&h);
        let tags: Vec<usize> = logits
            .chunks(nt)
            .map(|row| {
                let mut best = 0;
                for (i, &v) in row.iter().enumerate() {
                    if v > row[best] {
                        best = i;
                    }
                }
                best
            })
            .collect();
        let raw = assemble::assemble(w, &chars, &f.spans, &f.tokens, &tags, today);
        let labels = &self.examples.labels;
        let items = raw
            .into_iter()
            .map(|mut it| {
                let own = |text: Option<&str>| text.and_then(|t| self.examples.own_label(t));
                let title = |s: String| categories::nominative(w, &s).map(String::from).unwrap_or(s);
                // the user's own word («аптека», if that is a subcategory now) goes before the category name we know
                if let Some(l) = own(it.spoken.as_deref()) {
                    it.named = Some(l);
                    if it.desc.is_none() {
                        (it.desc, it.named) = (it.spoken.take().map(title), None);
                    }
                }
                it.spoken = it.spoken.map(title);
                let mut known = own(it.desc.as_deref());
                if known.is_none()
                    && it.named.is_none()
                    && let Some((l, rest)) = it.desc.as_deref().and_then(|d| self.examples.own_category(d))
                {
                    it.named = Some(l);
                    known = own(Some(rest)).filter(|&r| top_of(&labels[r]) == labels[l]).or(Some(l));
                }
                let vec = m.desc_vector(&h, &it.desc_idx);
                let (mut ranked, mut conf) = match &vec {
                    Some(v) => {
                        let (ranked, conf) = self.examples.knn(it.desc.as_deref().unwrap_or(""), v);
                        (ranked, Some(conf))
                    }
                    None => (Vec::new(), None),
                };
                if let Some(l) = known {
                    ranked.retain(|&r| r != l);
                    ranked.insert(0, l);
                    conf = Some(1.0);
                }
                let ranked: Vec<&str> = ranked.iter().map(|&l| labels[l].as_str()).collect();
                let named = it.named.map(|l| labels[l].as_str());
                let category = resolve_label(named, &ranked);
                let mut top3: Vec<String> = category.iter().map(|&s| String::from(s)).collect();
                for &lab in &ranked {
                    if top3.len() >= 3 {
                        break;
                    }
                    let inside = match named {
                        None => true,
                        Some(n) => !n.contains('/') && top_of(lab) == n,
                    };
                    if Some(lab) != category && inside {
                        top3.push(String::from(lab));
                    }
                }
                Item {
                    amount: it.amount,
                    currency: it.currency,
                    date: it.date,
                    category: category.map(String::from),
                    named: named.map(String::from),
                    spoken: if it.desc.is_none() { it.spoken } else { None },
                    confidence: conf,
                    top3,
                    desc: it.desc,
                    needs_review: it.needs_review,
                    desc_idx: it.desc_idx,
                    vec,
                }
            })
            .collect();
        Parsed { text: String::from(text), tokens: f.tokens.clone(), tags, items, features: f, logits }
    }

    /// Description vector of a text read as a whole description (as the examples are).
    pub fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let m = &self.model;
        let chars: Vec<char> = text.chars().collect();
        let f = features::featurize(&m.words, &chars, m.config.max_tokens, m.config.max_tri);
        let h = m.encode(&f);
        let idx: Vec<usize> = (0..f.tokens.len()).collect();
        m.desc_vector(&h, &idx)
    }

    /// Adds a labelled example (the user's confirmed expense, or an example of a new category).
    pub fn add_example(&mut self, text: &str, label: &str) -> bool {
        let Some(v) = self.embed(text) else {
            return false;
        };
        let label = self.examples.label_id(label);
        self.examples.push(label, text, &v);
        true
    }
}

impl Parsed {
    /// {"text", "items": [{amount, currency, date, desc, category, named, confidence, top3, needs_review}]}; with
    /// debug also the tokens, their features, tags and logits, and each item's description tokens and vector.
    pub fn to_json(&self, p: &Parser, debug: bool) -> String {
        let mut j = Json::default();
        j.open_obj();
        j.key("text");
        j.str(&self.text);
        j.key("items");
        j.open_arr();
        for it in &self.items {
            j.open_obj();
            j.key("amount");
            j.opt_num(it.amount);
            j.key("currency");
            j.str(it.currency);
            j.key("date");
            j.str(&it.date.iso());
            j.key("desc");
            j.opt_str(it.desc.as_deref());
            j.key("category");
            j.opt_str(it.category.as_deref());
            j.key("named");
            j.opt_str(it.named.as_deref());
            j.key("spoken");
            j.opt_str(it.spoken.as_deref());
            j.key("confidence");
            j.opt_num(it.confidence.map(|c| (c as f64 * 1000.0 + 0.5) as i64 as f64 / 1000.0));
            j.key("top3");
            j.open_arr();
            for l in &it.top3 {
                j.str(l);
            }
            j.close_arr();
            j.key("needs_review");
            j.bool(it.needs_review);
            if debug {
                j.key("desc_idx");
                j.open_arr();
                for &i in &it.desc_idx {
                    j.int(i as i64);
                }
                j.close_arr();
                j.key("vec");
                match &it.vec {
                    Some(v) => {
                        j.open_arr();
                        for &x in v {
                            j.num(x as f64);
                        }
                        j.close_arr();
                    }
                    None => j.null(),
                }
            }
            j.close_obj();
        }
        j.close_arr();
        if debug {
            let tags = p.tag_names();
            j.key("tokens");
            j.open_arr();
            for t in &self.tokens {
                j.str(t);
            }
            j.close_arr();
            j.key("tags");
            j.open_arr();
            for &t in &self.tags {
                j.str(&tags[t]);
            }
            j.close_arr();
            let nb = p.model.config.n_buckets as u32;
            j.key("word");
            j.open_arr();
            for &x in &self.features.word {
                j.int((x % nb) as i64);
            }
            j.close_arr();
            j.key("tri");
            j.open_arr();
            for t in &self.features.tri {
                j.open_arr();
                for &x in t {
                    j.int((x % nb) as i64);
                }
                j.close_arr();
            }
            j.close_arr();
            j.key("flags");
            j.open_arr();
            for fl in &self.features.flags {
                j.open_arr();
                for &x in fl {
                    j.int(x as i64);
                }
                j.close_arr();
            }
            j.close_arr();
            j.key("logits");
            j.open_arr();
            for row in self.logits.chunks(p.model.config.n_tags.max(1)) {
                j.open_arr();
                for &x in row {
                    j.num(x as f64);
                }
                j.close_arr();
            }
            j.close_arr();
        }
        j.close_obj();
        j.s
    }
}
