//! The word lists of the rules, read from the "WORD" section of the model file, next to the weights
//! trained with them.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;
use crate::examples::Same;
use crate::model::Reader;

/// A sorted word set.
#[derive(Default)]
pub struct Set(Vec<String>);

impl Set {
    pub fn has(&self, w: &str) -> bool {
        self.0.binary_search_by(|x| x.as_str().cmp(w)).is_ok()
    }
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

/// A sorted word -> number map.
#[derive(Default)]
pub struct Map(Vec<(String, u32)>);

impl Map {
    pub fn get(&self, w: &str) -> Option<u32> {
        self.0.binary_search_by(|(k, _)| k.as_str().cmp(w)).ok().map(|i| self.0[i].1)
    }
}

pub struct Words {
    /// The name of the model, like "ru-1". Empty in a file without one.
    pub version: String,
    /// Tag names; a tag id is its position.
    pub tags: Vec<String>,
    /// Category labels; a label id is its position (also in the examples).
    pub labels: Vec<String>,
    pub hash_space: u32,
    /// Whether amounts and dates are read the English way, not the Russian one.
    pub english: bool,
    pub stem_len: usize,
    pub spaces: Vec<char>,
    pub apostrophes: Vec<char>,
    // token flags
    pub number_words: Set,
    pub months: Set,
    pub weekdays: Set,
    pub rel_date: Set,
    pub currency: Set,
    // amounts and currencies
    pub units: Map,
    pub thousand: Set,
    pub million: Set,
    /// Before a number: «тысяч пять» is about 5000.
    pub thousand_first: Set,
    pub hundred_slang: Set,
    pub fixed: Map,
    pub half: Set,
    pub point_five: Set,
    pub cents: Set,
    pub uah: Set,
    pub usd: Set,
    pub eur: Set,
    /// Empty in a model that does not know pounds.
    pub gbp: Set,
    /// The currency of an amount said without one.
    pub default_currency: &'static str,
    // dates
    pub month_num: Map,
    pub weekday_num: Map,
    pub ordinal: Map,
    pub days_back: Map,
    pub ago: Set,
    pub week: Set,
    pub month: Set,
    pub year: Set,
    pub year_back: Map,
    pub year_ends: Set,
    pub prev_prefixes: Set,
    pub tens: Set,
    pub today: Set,
    // only in English
    pub article: Set,
    pub oh: Set,
    pub hundred: Set,
    pub night: Set,
    pub day_ends: Set,
    /// When two descriptions name the same thing.
    pub same: Same,
    // spoken category names
    /// By three: a name in the nominative, the accusative and the genitive. Empty in older model files.
    pub names: Vec<String>,
    pub name_forms: Map,
    pub name_stems: Vec<(String, Vec<u16>)>,
    pub name_preps: Set,
}

enum List {
    Words(Vec<String>),
    Map(Vec<(String, u32)>),
    Multi(Vec<(String, Vec<u16>)>),
}

struct Lists(Vec<(String, Option<List>)>);

impl Lists {
    fn take(&mut self, name: &str) -> Result<List, Error> {
        self.0
            .iter_mut()
            .find(|(n, _)| n == name)
            .and_then(|(_, l)| l.take())
            .ok_or_else(|| Error::Missing(alloc::format!("word list {name}")))
    }
    fn ordered(&mut self, name: &str) -> Result<Vec<String>, Error> {
        match self.take(name)? {
            List::Words(v) => Ok(v),
            _ => Err(Error::Format("word list of the wrong kind")),
        }
    }
    fn set(&mut self, name: &str) -> Result<Set, Error> {
        let mut v = self.ordered(name)?;
        v.sort_unstable();
        v.dedup();
        Ok(Set(v))
    }
    fn chars(&mut self, name: &str) -> Result<Vec<char>, Error> {
        Ok(self.ordered(name)?.iter().filter_map(|s| s.chars().next()).collect())
    }
    fn map(&mut self, name: &str) -> Result<Map, Error> {
        match self.take(name)? {
            List::Map(mut v) => {
                v.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                Ok(Map(v))
            }
            _ => Err(Error::Format("word list of the wrong kind")),
        }
    }
    fn multi(&mut self, name: &str) -> Result<Vec<(String, Vec<u16>)>, Error> {
        match self.take(name)? {
            List::Multi(mut v) => {
                v.sort_unstable_by(|a, b| a.0.cmp(&b.0));
                Ok(v)
            }
            _ => Err(Error::Format("word list of the wrong kind")),
        }
    }
}

impl Words {
    pub(crate) fn read(r: &mut Reader) -> Result<Words, Error> {
        if r.take(4)? != b"WORD" {
            return Err(Error::Format("the model file has no word lists"));
        }
        let n = r.u32()? as usize;
        let mut lists = Vec::new();
        for _ in 0..n {
            let nl = r.u16()? as usize;
            let name = r.str(nl)?;
            let kind = r.u8()?;
            let count = r.u32()? as usize;
            let list = match kind {
                0 => List::Words(
                    (0..count)
                        .map(|_| {
                            let l = r.u16()? as usize;
                            r.str(l)
                        })
                        .collect::<Result<_, _>>()?,
                ),
                1 => List::Map(
                    (0..count)
                        .map(|_| {
                            let l = r.u16()? as usize;
                            Ok((r.str(l)?, r.u32()?))
                        })
                        .collect::<Result<_, Error>>()?,
                ),
                2 => List::Multi(
                    (0..count)
                        .map(|_| {
                            let l = r.u16()? as usize;
                            let w = r.str(l)?;
                            let k = r.u16()? as usize;
                            Ok((w, (0..k).map(|_| r.u16()).collect::<Result<_, _>>()?))
                        })
                        .collect::<Result<_, Error>>()?,
                ),
                _ => return Err(Error::Format("unknown word list kind")),
            };
            lists.push((name, Some(list)));
        }
        let mut l = Lists(lists);
        let consts = l.map("consts")?;
        let words = Words {
            version: l.ordered("version").ok().and_then(|v| v.into_iter().next()).unwrap_or_default(),
            tags: l.ordered("tags")?,
            labels: l.ordered("labels")?,
            hash_space: consts.get("hash_space").ok_or(Error::Format("no hash_space"))?,
            stem_len: consts.get("stem_len").ok_or(Error::Format("no stem_len"))? as usize,
            english: match consts.get("grammar") {
                None => false,
                Some(1) => true,
                Some(_) => return Err(Error::Format("unknown grammar")),
            },
            spaces: l.chars("spaces")?,
            apostrophes: l.chars("apostrophes")?,
            number_words: l.set("number_words")?,
            months: l.set("months")?,
            weekdays: l.set("weekdays")?,
            rel_date: l.set("rel_date")?,
            currency: l.set("currency")?,
            units: l.map("units")?,
            thousand: l.set("thousand")?,
            million: l.set("million")?,
            thousand_first: l.set("thousand_first").unwrap_or_default(),
            hundred_slang: l.set("hundred_slang")?,
            fixed: l.map("fixed")?,
            half: l.set("half")?,
            point_five: l.set("point_five")?,
            cents: l.set("cents")?,
            uah: l.set("uah")?,
            usd: l.set("usd")?,
            eur: l.set("eur")?,
            gbp: l.set("gbp").unwrap_or_default(),
            default_currency: match l.ordered("default_currency").ok().and_then(|v| v.into_iter().next()).as_deref() {
                None | Some("UAH") => "UAH",
                Some("USD") => "USD",
                Some("EUR") => "EUR",
                Some("GBP") => "GBP",
                Some(_) => return Err(Error::Format("unknown default currency")),
            },
            month_num: l.map("month_num")?,
            weekday_num: l.map("weekday_num")?,
            ordinal: l.map("ordinal")?,
            days_back: l.map("days_back")?,
            ago: l.set("ago")?,
            week: l.set("week")?,
            month: l.set("month")?,
            year: l.set("year")?,
            year_back: l.map("year_back")?,
            year_ends: l.set("year_ends")?,
            prev_prefixes: l.set("prev_prefixes")?,
            tens: l.set("tens")?,
            today: l.set("today")?,
            article: l.set("article").unwrap_or_default(),
            oh: l.set("oh").unwrap_or_default(),
            hundred: l.set("hundred").unwrap_or_default(),
            night: l.set("night").unwrap_or_default(),
            day_ends: l.set("day_ends").unwrap_or_default(),
            same: match (l.ordered("links"), l.ordered("verbs"), l.ordered("endings"), l.ordered("alike")) {
                (Ok(links), Ok(verbs), Ok(endings), Ok(alike)) => Same::new(links, verbs, endings, alike),
                _ => Same::russian(),
            },
            names: l.ordered("names").unwrap_or_default(),
            name_forms: l.map("name_forms")?,
            name_stems: l.multi("name_stems")?,
            name_preps: l.set("name_preps")?,
        };
        let known = |l: u32| (l as usize) < words.labels.len();
        let named = words.name_forms.0.iter().all(|x| known(x.1))
            && words.name_stems.iter().flat_map(|x| &x.1).all(|&l| known(l as u32));
        if words.hash_space == 0 || !named {
            return Err(Error::Format("broken word lists"));
        }
        Ok(words)
    }
}
