//! Amounts and dates said the English way. Input: the words of the span, lowercase.

use alloc::string::String;
use alloc::vec::Vec;

use crate::features::is_digit;
use crate::math::round2;
use crate::normalize::{Date, MAX_AGO, all_digits, currency_of, prev_month, same_day, split_number};
use crate::words::Words;

/// Whether a value has no fraction.
fn is_whole(v: f64) -> bool {
    v % 1.0 == 0.0
}

/// The number being read. Words fill the places below the last one («two hundred» «fifty»); a number that does not
/// fit there is cents: «twelve fifty» 12.50, «four ninety nine» 4.99, «one oh five» 1.05.
#[derive(Default)]
struct Number {
    total: f64,
    cur: Option<f64>,
    cents: Option<f64>,
    /// What is below this still fits.
    room: f64,
    cents_room: f64,
    /// `cur` is only «a».
    article: bool,
}

impl Number {
    fn value(&self, empty: f64) -> f64 {
        match (self.cur, self.cents) {
            (None, _) => empty,
            (Some(cur), None) => cur,
            (Some(cur), Some(cents)) if self.total > 0.0 => cur * 100.0 + cents, // «a thousand two fifty»
            (Some(cur), Some(cents)) => cur + cents / 100.0,
        }
    }

    fn multiply(&mut self, by: f64) {
        self.total += self.value(1.0) * by;
        (self.cur, self.cents, self.article) = (None, None, false);
    }
}

/// The number a run of words says, 0 if none.
fn number(w: &Words, ws: &[String]) -> f64 {
    let mut n = Number::default();
    let mut plain = false; // the last word was bare digits
    let mut times = 0.0;
    let multiplier = |x: &str| {
        if w.thousand.has(x) {
            Some(1e3)
        } else if w.million.has(x) {
            Some(1e6)
        } else {
            None
        }
    };
    for word in ws {
        if let (Some(num), suffix) = split_number(word) {
            let digits = if all_digits(word) { word.len() } else { 0 };
            match n.cur {
                Some(cur) if plain && digits == 3 => n.cur = Some(cur * 1000.0 + num),
                Some(cur) if !n.article => {
                    if n.cents.is_none() && num < n.room {
                        n.cur = Some(cur + num);
                    } else if n.cents.is_none() && digits == 2 && is_whole(cur) {
                        (n.cents, n.cents_room) = (Some(num), 0.0);
                    }
                }
                _ => n.cur = Some(num),
            }
            (n.article, n.room, plain) = (false, 0.0, suffix.is_empty());
            if let Some(by) = multiplier(&suffix) {
                n.multiply(by);
                times = by;
            }
            continue;
        }
        plain = false;
        if let Some(v) = w.units.get(word) {
            let fits = if v >= 20 && v % 10 == 0 { 10.0 } else { 0.0 };
            let v = v as f64;
            match (n.cur, n.cents) {
                (_, Some(cents)) => {
                    if v < n.cents_room {
                        (n.cents, n.cents_room) = (Some(cents + v), 0.0);
                    }
                }
                (Some(cur), None) if !n.article => {
                    if v < n.room {
                        (n.cur, n.room) = (Some(cur + v), fits);
                    } else if v >= 10.0 && is_whole(cur) {
                        (n.cents, n.cents_room) = (Some(v), fits);
                    }
                }
                _ => (n.cur, n.room, n.article) = (Some(v), fits, false),
            }
        } else if w.oh.has(word) {
            if n.cur.is_some() && n.cents.is_none() && !n.article {
                (n.cents, n.cents_room) = (Some(0.0), 10.0);
            }
        } else if w.article.has(word) {
            if n.cur.is_none() && n.total == 0.0 {
                (n.cur, n.room, n.article) = (Some(1.0), 0.0, true);
            }
        } else if w.hundred.has(word) {
            (n.cur, n.room, n.article) = (Some(n.value(1.0) * 100.0), 100.0, false);
            n.cents = None;
        } else if w.point_five.has(word) {
            if n.cur.is_none() && n.total > 0.0 {
                n.total += times / 2.0; // «a grand and a half»
            } else {
                n.cur = Some(n.cur.filter(|_| !n.article).unwrap_or(0.0) + 0.5);
                n.article = false;
            }
        } else if let Some(by) = multiplier(word) {
            n.multiply(by);
            times = by;
        }
    }
    n.total + n.value(0.0)
}

/// Amount of an AMOUNT span, or None. The span may hold the currency: «four dollars fifty», «5 dollars 99 cents».
pub fn parse_amount(w: &Words, ws: &[String]) -> Option<f64> {
    // «80p» is one word
    let glued = |x: &str| split_number(x).0.filter(|_| w.cents.has(&split_number(x).1));
    let v = if let Some(i) = ws.iter().position(|x| w.cents.has(x) || glued(x).is_some()) {
        let k = ws[..i].iter().rposition(|x| currency_of(w, x).is_some()).map_or(0, |j| j + 1);
        number(w, &ws[..k]) + glued(&ws[i]).unwrap_or_else(|| number(w, &ws[k..i])) / 100.0
    } else {
        let k = (1..ws.len()).find(|&k| currency_of(w, &ws[k]).is_some()).unwrap_or(ws.len());
        let after = ws.get(k + 1..).unwrap_or_default();
        let (v, rest) = (number(w, &ws[..k]), number(w, after));
        if v > 0.0 && after.iter().any(|x| w.point_five.has(x)) {
            v + 0.5 // «a buck and a half»
        } else if v > 0.0 && rest < 100.0 {
            v + rest / 100.0
        } else {
            v
        }
    };
    let v = round2(v);
    if v > 0.0 { Some(v) } else { None }
}

/// The latest such day that is not after today.
fn last(day: u32, month: u32, today: Date) -> Option<Date> {
    Date::new(today.y, month, day)
        .map_or_else(|| None, |d| if d > today { Date::new(today.y - 1, month, day) } else { Some(d) })
}

/// A year in digits: «2025» or, in a date like 3/5/25, «25».
fn year_of(s: &str, short: bool) -> Option<i32> {
    let y: i32 = Some(s).filter(|s| all_digits(s) && (s.len() == 4 || short && s.len() == 2))?.parse().ok()?;
    let y = if s.len() == 2 { y + 2000 } else { y };
    Some(y).filter(|y| (1900..=2100).contains(y))
}

/// (year, first word, word after the last), or None.
fn said_year(w: &Words, ws: &[String], this_year: i32) -> Option<(i32, usize, usize)> {
    let unit = |k: usize| ws.get(k).and_then(|x| w.units.get(x));
    for (i, word) in ws.iter().enumerate() {
        if let Some(back) = w.year_back.get(word)
            && ws.get(i + 1).is_some_and(|x| w.year.has(x))
        {
            return Some((this_year - back as i32, i, i + 2));
        }
        if let Some(y) = year_of(word, false) {
            return Some((y, i, i + 1));
        }
        // twenty twenty-five; two thousand (and) twenty five
        let mut k = i + 1;
        if unit(i) == Some(2) && ws.get(k).is_some_and(|x| w.thousand.has(x)) {
            k += 1;
        } else if unit(i) != Some(20) || !unit(k).is_some_and(|v| (10..100).contains(&v)) {
            continue;
        }
        let mut year = 2000;
        loop {
            if let Some(v) = unit(k) {
                year += v as i32;
            } else if !(ws.get(k).is_some_and(|x| x == "and") && unit(k + 1).is_some()) {
                break;
            }
            k += 1;
        }
        return Some((year, i, k));
    }
    None
}

/// Date of a DATE span relative to today, or None (the caller falls back to today).
pub fn parse_date(w: &Words, mut ws: Vec<String>, today: Date) -> Option<Date> {
    // 3/5, 3/5/2025: the month first, unless it cannot be one
    for i in 1..ws.len().saturating_sub(1) {
        if ws[i] == "/" && all_digits(&ws[i - 1]) && all_digits(&ws[i + 1]) {
            let (mut month, mut day): (u32, u32) = (ws[i - 1].parse().ok()?, ws[i + 1].parse().ok()?);
            if month > 12 {
                (month, day) = (day, month);
            }
            return match ws.get(i + 3) {
                Some(y) if ws[i + 2] == "/" && all_digits(y) => Date::new(year_of(y, true)?, month, day),
                _ => last(day, month, today),
            };
        }
    }

    if let Some(back) = ws.iter().filter_map(|x| w.days_back.get(x)).max() {
        return Some(today.add_days(-(back as i64)));
    }
    let is_month = |x: &String| w.month_num.get(x).is_some();
    let is_prev = |x: &String| w.prev_prefixes.iter().any(|p| x.starts_with(p));
    let has_month = ws.iter().any(is_month);
    let has_weekday = ws.iter().any(|x| w.weekday_num.get(x).is_some());
    let months_back = |n: i64| {
        let k = today.y as i64 * 12 + today.m as i64 - 1 - n;
        same_day(k.div_euclid(12) as i32, k.rem_euclid(12) as u32 + 1, today.d)
    };

    let mut year: Option<i32> = None;
    if let Some(ago) = ws.iter().position(|x| w.ago.has(x)) {
        let before = &ws[..ago];
        let count: Vec<String> = before.iter().filter(|x| !w.article.has(x)).cloned().collect();
        let n = (number(w, &count).min(MAX_AGO) as i64).max(1);
        if before.iter().any(|x| w.year.has(x)) {
            if !has_month {
                return months_back(n * 12);
            }
            year = Some(today.y - n as i32);
            if ws[ago..].iter().any(is_month) {
                ws.drain(..=ago);
            } else {
                ws.truncate(ago);
                ws.retain(|x| w.units.get(x).is_none() || is_month(x));
            }
        } else if before.iter().any(|x| w.month.has(x)) {
            return months_back(n);
        } else {
            let days = if before.iter().any(|x| w.week.has(x)) { 7 } else { 1 };
            return Some(today.add_days(-n * days));
        }
    }
    let has_day = ws.iter().any(|x| w.ordinal.get(x).is_some() || x.starts_with(is_digit));
    for p in ws.windows(2).filter(|p| is_prev(&p[0])) {
        if w.night.has(&p[1]) {
            return Some(today.add_days(-1));
        }
        if w.week.has(&p[1]) && !has_weekday {
            return Some(today.add_days(-7));
        }
        if w.month.has(&p[1]) && !has_day {
            return months_back(1);
        }
    }

    if year.is_none()
        && let Some((y, a, b)) = said_year(w, &ws, today.y)
    {
        year = Some(y);
        ws.drain(a..b);
    }
    if !has_month && let Some(wd) = ws.iter().find_map(|x| w.weekday_num.get(x)) {
        let wd = wd as i64;
        if ws.iter().any(is_prev) {
            return Some(today.add_days(wd - 7 - today.weekday()));
        }
        let back = (today.weekday() - wd).rem_euclid(7);
        return Some(today.add_days(-(if back == 0 { 7 } else { back })));
    }

    let mut day: Option<u32> = None;
    let mut month: Option<u32> = None;
    for (i, x) in ws.iter().enumerate() {
        let tens = match i {
            0 => 0,
            _ => w.units.get(&ws[i - 1]).filter(|_| w.tens.has(&ws[i - 1])).unwrap_or(0),
        };
        let with_tens = |v: u32| v + if v < 10 { tens } else { 0 };
        if let (Some(num), suffix) = split_number(x) {
            if day.is_none() && is_whole(num) && (suffix.is_empty() || w.day_ends.has(&suffix)) {
                day = Some(num as u32);
            }
        } else if let Some(o) = w.ordinal.get(x) {
            day = Some(with_tens(o));
        } else if let Some(m) = w.month_num.get(x) {
            month = Some(m);
        } else if let Some(v) = w.units.get(x).filter(|_| has_month) {
            day = Some(with_tens(v));
        }
    }
    match (day, month, year) {
        (None, Some(month), _) => {
            // "last December" in December is the one a year ago
            let last = ws.windows(2).any(|p| is_prev(&p[0]) && w.month_num.get(&p[1]) == Some(today.m));
            let y = year.unwrap_or(today.y - (month > today.m || last) as i32);
            if (y, month) == (today.y, today.m) { Some(today) } else { Date::new(y, month, 1) }
        }
        (None, None, Some(y)) => same_day(y, today.m, today.d),
        (Some(day), Some(month), Some(y)) => Date::new(y, month, day),
        (Some(day), Some(month), None) => last(day, month, today),
        (Some(day), None, _) => {
            let last_month = ws.windows(2).any(|p| is_prev(&p[0]) && w.month.has(&p[1]));
            Date::new(today.y, today.m, day).filter(|d| *d <= today && !last_month).or_else(|| {
                let (y, m) = prev_month(today.y, today.m);
                Date::new(y, m, day)
            })
        }
        (None, None, None) => Some(today).filter(|_| ws.iter().any(|x| w.today.has(x))),
    }
}
