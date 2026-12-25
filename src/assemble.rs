//! Word tags -> expense items.

use alloc::string::String;
use alloc::vec::Vec;

use crate::categories::{category_of, full_lower, name_exact};
use crate::normalize::{Date, parse_amount, parse_currency, parse_date};
use crate::words::Words;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Amount,
    Cur,
    Date,
    Desc,
    Cat,
    Sep,
}

fn kind_of(name: &str) -> Kind {
    match name {
        "AMOUNT" => Kind::Amount,
        "CUR" => Kind::Cur,
        "DATE" => Kind::Date,
        "DESC" => Kind::Desc,
        "CAT" => Kind::Cat,
        _ => Kind::Sep,
    }
}

type Span = (usize, usize);

/// [(kind, start, end)]. A stray I- starts a span.
pub fn spans_of(w: &Words, tags: &[usize]) -> Vec<(Kind, usize, usize)> {
    let mut out: Vec<(Kind, usize, usize)> = Vec::new();
    for (i, &t) in tags.iter().enumerate() {
        let t = w.tags[t].as_str();
        if t == "O" {
            continue;
        }
        if t == "SEP" {
            match out.last_mut() {
                Some(last) if last.0 == Kind::Sep && last.2 == i => last.2 = i + 1,
                _ => out.push((Kind::Sep, i, i + 1)),
            }
            continue;
        }
        let (bio, name) = t.split_once('-').unwrap_or(("B", t));
        let kind = kind_of(name);
        match out.last_mut() {
            Some(last) if bio == "I" && last.0 == kind && last.2 == i => last.2 = i + 1,
            _ => out.push((kind, i, i + 1)),
        }
    }
    out
}

#[derive(Default, Clone)]
struct Group {
    amount: Option<Span>,
    cur: Option<Span>,
    date: Option<Span>,
    cat: Option<Span>,
    desc: Vec<Span>,
}

impl Group {
    fn empty(&self) -> bool {
        self.amount.is_none() && self.desc.is_empty()
    }
}

/// Items plus the phrase-level date and category spans. A date or category said before anything else is the whole
/// phrase's; an item's own one wins over it.
fn group(w: &Words, tags: &[usize]) -> (Vec<Group>, Option<Span>, Option<Span>) {
    let mut items: Vec<Group> = Vec::new();
    let mut shared_date = None;
    let mut shared_cat = None;
    let mut cur = Group::default();

    fn push(items: &mut Vec<Group>, cur: &mut Group) {
        let g = core::mem::take(cur);
        if !g.empty() {
            items.push(g);
        } else if let (Some(c), Some(last)) = (g.cat, items.last_mut())
            && last.cat.is_none()
        {
            last.cat = Some(c); // «хлеб 30, в продукты»: a trailing name belongs to the item before
        }
    }

    let spans = spans_of(w, tags);
    for (k, &(kind, a, b)) in spans.iter().enumerate() {
        match kind {
            Kind::Sep => push(&mut items, &mut cur),
            Kind::Date => {
                if items.is_empty() && cur.empty() && cur.date.is_none() {
                    shared_date = Some((a, b));
                } else if cur.date.is_none() {
                    cur.date = Some((a, b));
                }
            }
            Kind::Amount => {
                if cur.amount.is_some() {
                    push(&mut items, &mut cur);
                }
                cur.amount = Some((a, b));
            }
            Kind::Cur => {
                if cur.cur.is_some() && cur.amount.is_some() {
                    push(&mut items, &mut cur);
                }
                cur.cur = Some((a, b));
            }
            Kind::Cat => {
                if items.is_empty() && cur.empty() && cur.date.is_none() && shared_cat.is_none() && cur.cat.is_none() {
                    shared_cat = Some((a, b));
                } else if cur.cat.is_none() {
                    cur.cat = Some((a, b));
                } else {
                    push(&mut items, &mut cur);
                    cur.cat = Some((a, b));
                }
            }
            Kind::Desc => {
                // «такси 250 домой»: an I- after the amount goes on with the description, unless it has a price too
                let priced = matches!(spans.get(k + 1), Some((Kind::Amount | Kind::Cur, ..)));
                let goes_on = w.tags[tags[a]].starts_with("I-") && !priced;
                if !cur.desc.is_empty() && cur.amount.is_some() && !goes_on {
                    push(&mut items, &mut cur);
                }
                cur.desc.push((a, b));
            }
        }
    }
    push(&mut items, &mut cur);
    (items, shared_date, shared_cat)
}

/// One expense as the tagger and the rules see it, before the category guess.
#[derive(Clone, Debug)]
pub struct RawItem {
    pub amount: Option<f64>,
    pub currency: &'static str,
    pub date: Date,
    pub desc: Option<String>,
    /// Token indices of the description (for the description vector).
    pub desc_idx: Vec<usize>,
    /// Label id of a spoken category name.
    pub named: Option<usize>,
    /// The words that named it.
    pub spoken: Option<String>,
    pub needs_review: bool,
}

fn strs(tokens: &[String], s: Span) -> Vec<&str> {
    tokens[s.0..s.1].iter().map(String::as_str).collect()
}

fn lowers(tokens: &[String], a: usize, b: usize) -> Vec<String> {
    tokens[a..b].iter().map(|t| full_lower(t)).collect()
}

pub fn assemble(
    w: &Words,
    chars: &[char],
    spans: &[(usize, usize)],
    tokens: &[String],
    tags: &[usize],
    today: Date,
) -> Vec<RawItem> {
    let (items, shared, shared_cat) = group(w, tags);
    let mut out = Vec::with_capacity(items.len());
    // «в кафе 700, аптека 200»: the name has an amount of its own, so it is not about what follows;
    // «на продукты: хлеб 50, молоко 40»: it is
    let is_spent = items.first().is_some_and(|it| it.amount.is_some() && it.cat.is_none() && it.desc.is_empty());
    let mut said = shared; // a date said once holds for the expenses after it
    for it in items {
        said = it.date.or(said);
        let amount = it.amount.and_then(|s| parse_amount(w, &strs(tokens, s)));
        let mut currency = it.cur.and_then(|s| parse_currency(w, &strs(tokens, s)));
        if currency.is_none()
            && let Some(s) = it.amount
        {
            currency = parse_currency(w, &strs(tokens, s));
        }
        let date = said.and_then(|s| parse_date(w, &strs(tokens, s), today));
        let cspan = it.cat.or(shared_cat.filter(|_| !is_spent || it.desc.is_empty()));
        let mut named = cspan.and_then(|(a, b)| category_of(w, &lowers(tokens, a, b)));
        let words = |a: usize, b: usize| chars[spans[a].0..spans[b - 1].1].iter().collect::<String>();
        let mut spoken = named.and(cspan).map(|(a, b)| words(a, b));
        let mut desc_idx: Vec<usize> = it.desc.iter().flat_map(|&(a, b)| a..b).collect();
        if let Some((ca, cb)) = cspan
            && named.is_none()
            && (it.cat.is_some() || desc_idx.is_empty())
        {
            // a name we do not have («на путешествия»): its words help guess the category
            desc_idx.extend(ca..cb);
            desc_idx.sort_unstable();
            desc_idx.dedup();
        }
        if named.is_none() {
            // a description that is exactly a category name («такси 250», or a category added after training,
            // which the tagger reads as description) names the category
            for &(a, b) in &it.desc {
                named = name_exact(w, &lowers(tokens, a, b));
                if named.is_some() {
                    spoken = Some(words(a, b));
                    desc_idx.retain(|&i| !(a <= i && i < b));
                    break;
                }
            }
        }
        let desc = if desc_idx.is_empty() {
            None
        } else {
            let parts: Vec<String> = it.desc.iter().map(|&(a, b)| words(a, b)).collect();
            Some(String::from(parts.join(" ").trim()))
        };
        out.push(RawItem {
            amount,
            currency: currency.unwrap_or(w.default_currency),
            date: date.unwrap_or(today),
            desc,
            needs_review: amount.is_none() || (named.is_none() && desc_idx.is_empty()),
            desc_idx,
            named,
            spoken,
        });
    }
    out
}
