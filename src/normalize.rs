//! Amount, currency and date of tagged spans. Input: the span's tokens.

use alloc::string::String;
use alloc::vec::Vec;

use crate::english;
use crate::features::{is_digit, lower};
use crate::math::round2;
use crate::words::Words;

/// Of the ISO codes the ones the models know.
pub fn currency_code(code: &str) -> Option<&'static str> {
    ["UAH", "USD", "EUR", "GBP"].into_iter().find(|&c| c == code)
}

pub fn currency_of(ws: &Words, word: &str) -> Option<&'static str> {
    let w = lower(word);
    if ws.uah.has(&w) {
        Some("UAH")
    } else if ws.usd.has(&w) {
        Some("USD")
    } else if ws.eur.has(&w) {
        Some("EUR")
    } else if ws.gbp.has(&w) {
        Some("GBP")
    } else {
        None
    }
}

pub fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_digit)
}

/// "1.5к" -> (1.5, "к"); "2,50" -> (2.5, ""); "1.500" -> (1500, ""); "кофе" -> (None, "кофе").
pub fn split_number(w: &str) -> (Option<f64>, String) {
    let chars: Vec<char> = w.chars().collect();
    let mut i = 0;
    while i < chars.len() && (is_digit(chars[i]) || chars[i] == '.' || chars[i] == ',') {
        i += 1;
    }
    let num: String = chars[..i].iter().collect();
    let num = String::from(num.trim_end_matches(['.', ',']));
    let rest: String = chars[i..].iter().collect();
    let suffix = String::from(rest.trim_start_matches('-'));
    if num.is_empty() || !num.chars().next().is_some_and(is_digit) {
        return (None, String::from(w));
    }
    let dotted = num.replace(',', ".");
    let parts: Vec<&str> = dotted.split('.').collect();
    if parts.len() > 1 && parts[1..].iter().all(|p| p.chars().count() == 3) {
        let joined: String = parts.concat();
        return (joined.parse::<f64>().ok(), suffix); // 1.500 / 1,500,000: thousands separators
    }
    if let [first, middle @ .., cents] = &parts[..]
        && !middle.is_empty()
    {
        // 1,250.50: the last mark is another one than those before it
        let mut marks = num.chars().rev().filter(|c| !is_digit(*c));
        let mark = marks.next();
        if middle.iter().all(|p| p.chars().count() == 3) && marks.all(|c| Some(c) != mark) {
            return (alloc::format!("{first}{}.{cents}", middle.concat()).parse::<f64>().ok(), suffix);
        }
        return (None, String::from(w));
    }
    (dotted.parse::<f64>().ok(), suffix)
}

/// Amount of an AMOUNT span, or None.
/// With cents the span holds the currency too: «9 долларов 99 центов».
pub fn parse_amount(ws: &Words, tokens: &[&str]) -> Option<f64> {
    if ws.english {
        return english::parse_amount(ws, &tokens.iter().map(|t| lower(t)).collect::<Vec<_>>());
    }
    if let Some(i) = tokens.iter().position(|t| ws.cents.has(&lower(t))) {
        let k = tokens[..i].iter().rposition(|t| currency_of(ws, t).is_some()).map_or(0, |j| j + 1);
        let whole = parse_amount(ws, &tokens[..k]).unwrap_or(0.0);
        let v = round2(whole + parse_amount(ws, &tokens[k..i]).unwrap_or(0.0) / 100.0);
        return if v > 0.0 { Some(v) } else { None };
    }
    if let [first, rest @ ..] = tokens
        && ws.thousand_first.has(&lower(first))
        && rest.first().is_some_and(|t| !ws.thousand_first.has(&lower(t)))
    {
        return parse_amount(ws, &[rest, &[*first]].concat());
    }
    let mut total = 0.0f64;
    let mut cur: Option<f64> = None; // the group being built (before a multiplier)
    let mut last_plain_digits = false;
    for t in tokens {
        let w = lower(t);
        let (num, suffix) = split_number(&w);
        if let Some(num) = num {
            if last_plain_digits && cur.is_some() && w.chars().count() == 3 && suffix.is_empty() && all_digits(&w) {
                cur = Some(cur.unwrap_or(0.0) * 1000.0 + num); // "2 500" spoken/written with a gap
            } else {
                cur = Some(cur.unwrap_or(0.0) + num);
            }
            last_plain_digits = suffix.is_empty();
            if ws.thousand.has(&suffix) {
                total += cur.unwrap_or(0.0) * 1000.0;
                cur = None;
            } else if ws.million.has(&suffix) {
                total += cur.unwrap_or(0.0) * 1_000_000.0;
                cur = None;
            }
            continue;
        }
        last_plain_digits = false;
        if let Some(v) = ws.units.get(&w) {
            cur = Some(cur.unwrap_or(0.0) + v as f64);
        } else if ws.half.has(&w) {
            cur = Some(cur.unwrap_or(0.0) + 1.5);
        } else if ws.point_five.has(&w) {
            cur = Some(cur.unwrap_or(0.0) + 0.5);
        } else if ws.thousand.has(&w) {
            total += cur.unwrap_or(1.0) * 1000.0;
            cur = None;
        } else if ws.million.has(&w) {
            total += cur.unwrap_or(1.0) * 1_000_000.0;
            cur = None;
        } else if ws.hundred_slang.has(&w) {
            total += cur.unwrap_or(1.0) * 100.0;
            cur = None;
        } else if let Some(v) = ws.fixed.get(&w) {
            total += v as f64;
        }
    }
    let v = round2(total + cur.unwrap_or(0.0));
    if v > 0.0 { Some(v) } else { None }
}

pub fn parse_currency(ws: &Words, tokens: &[&str]) -> Option<&'static str> {
    for t in tokens {
        if let Some(c) = currency_of(ws, t) {
            return Some(c);
        }
        let (num, suffix) = split_number(&lower(t));
        if num.is_some()
            && !suffix.is_empty()
            && let Some(c) = currency_of(ws, &suffix)
        {
            return Some(c);
        }
    }
    None
}

/// A calendar date (proleptic Gregorian).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    pub fn new(y: i32, m: u32, d: u32) -> Option<Date> {
        if (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m) { Some(Date { y, m, d }) } else { None }
    }

    /// "2026-12-07".
    pub fn parse(s: &str) -> Option<Date> {
        let mut it = s.trim().split('-');
        let y = it.next()?.parse().ok()?;
        let m = it.next()?.parse().ok()?;
        let d = it.next()?.parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        Date::new(y, m, d)
    }

    /// Days since 1970-01-01.
    pub fn days(self) -> i64 {
        let y = self.y as i64 - (self.m <= 2) as i64;
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (self.m as i64 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + self.d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub fn from_days(z: i64) -> Date {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = (yoe + era * 400 + (m <= 2) as i64) as i32;
        Date { y, m, d }
    }

    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.days() + n)
    }

    /// 0 = Monday.
    pub fn weekday(self) -> i64 {
        (self.days() + 3).rem_euclid(7) // 1970-01-01 was a Thursday
    }

    pub fn iso(self) -> String {
        let mut s = String::new();
        let _ = core::fmt::write(&mut s, format_args!("{:04}-{:02}-{:02}", self.y, self.m, self.d));
        s
    }
}

pub fn prev_month(y: i32, m: u32) -> (i32, u32) {
    if m == 1 { (y - 1, 12) } else { (y, m - 1) }
}

/// Day d of the month, or its last day.
pub fn same_day(y: i32, m: u32, d: u32) -> Option<Date> {
    Date::new(y, m, d.min(days_in_month(y, m)))
}

/// (year, first word, word after the last) of the year said in a date, or None.
fn said_year(words: &Words, ws: &[String], this_year: i32) -> Option<(i32, usize, usize)> {
    let month = ws.iter().position(|w| words.month_num.get(w).is_some()).unwrap_or(ws.len());
    let is_year = |k: usize| ws.get(k).is_some_and(|w| words.year.has(w));
    for (i, w) in ws.iter().enumerate() {
        if let Some(back) = words.year_back.get(w)
            && is_year(i + 1)
        {
            return Some((this_year - back as i32, i, i + 2));
        }
        let n = w.chars().take_while(|&c| is_digit(c)).count(); // ASCII: also the byte length
        let end = w[n..].trim_start_matches('-');
        let named = words.year.has(end) || is_year(i + 1);
        if (n == 2 || n == 4)
            && (end.is_empty() || words.year_ends.has(end) || words.year.has(end))
            && (n == 4 || named || i > month)
        {
            let year: i32 = w[..n].parse().ok()?;
            let next = named && !words.year.has(end);
            return Some((if n == 2 { year + 2000 } else { year }, i, i + 1 + next as usize));
        }
        // (две тысячи) двадцать пятого (года)
        let mut k = i;
        let thousands = words.units.get(w) == Some(2) && ws.get(i + 1).is_some_and(|x| words.thousand.has(x));
        if thousands {
            k += 2;
        }
        let mut year = 2000;
        if k + 1 < ws.len() && words.tens.has(&ws[k]) && words.ordinal.get(&ws[k + 1]).unwrap_or(10) < 10 {
            year += words.units.get(&ws[k]).unwrap_or(0);
            k += 1;
        }
        if let Some(o) = ws.get(k).and_then(|x| words.ordinal.get(x)) {
            let named = is_year(k + 1);
            if thousands || named || i > month {
                return Some(((year + o) as i32, i, k + 1 + named as usize));
            }
        }
    }
    None
}

/// The most days, weeks, months or years a number before «назад» can mean.
pub const MAX_AGO: f64 = 40_000.0;

/// Date of a DATE span relative to today, or None (the caller falls back to today).
pub fn parse_date(words: &Words, tokens: &[&str], today: Date) -> Option<Date> {
    let mut ws: Vec<String> = tokens.iter().map(|t| lower(t)).collect();
    if words.english {
        return english::parse_date(words, ws, today);
    }
    if let Some(back) = ws.iter().filter_map(|w| words.days_back.get(w)).max() {
        return Some(today.add_days(-(back as i64)));
    }

    let mut year: Option<i32> = None;
    if let Some(ago) = ws.iter().position(|w| words.ago.has(w)) {
        let mut n: Option<i64> = None;
        let mut days = 1;
        let mut months = 0;
        for w in &ws[..ago] {
            let (num, _) = split_number(w);
            if let Some(num) = num {
                n = Some(n.unwrap_or(0) + num.min(MAX_AGO) as i64);
            } else if let Some(v) = words.units.get(w) {
                n = Some(n.unwrap_or(0) + v as i64);
            } else if words.week.has(w) {
                days = 7;
            } else if words.month.has(w) {
                months = 1;
            } else if words.year.has(w) {
                months = 12;
            }
        }
        if months == 12 && ws[ago..].iter().any(|w| words.month_num.get(w).is_some()) {
            year = Some(today.y - n.unwrap_or(1).max(1) as i32); // «два года назад 9 мая»
            ws.drain(..=ago);
        } else if months > 0 {
            let k = today.y as i64 * 12 + today.m as i64 - 1 - n.unwrap_or(1).max(1) * months;
            return same_day(k.div_euclid(12) as i32, k.rem_euclid(12) as u32 + 1, today.d);
        } else {
            return Some(today.add_days(-(n.unwrap_or(1) * days)));
        }
    }

    if year.is_none()
        && let Some((y, a, b)) = said_year(words, &ws, today.y)
    {
        year = Some(y);
        ws.drain(a..b);
    }

    let has_month = ws.iter().any(|w| words.month_num.get(w).is_some());
    for w in &ws {
        if let Some(wd) = words.weekday_num.get(w).filter(|_| !has_month) {
            let wd = wd as i64;
            if ws.iter().any(|x| words.prev_prefixes.iter().any(|p| x.starts_with(p))) {
                let monday = today.add_days(-today.weekday());
                return Some(monday.add_days(-7 + wd));
            }
            let back = (today.weekday() - wd).rem_euclid(7);
            return Some(today.add_days(-(if back == 0 { 7 } else { back })));
        }
    }

    let is_prev = |w: &String| words.prev_prefixes.iter().any(|p| w.starts_with(p));
    let has_day = ws.iter().any(|w| words.ordinal.get(w).is_some() || w.starts_with(is_digit));
    for p in ws.windows(2).filter(|p| is_prev(&p[0])) {
        if words.week.has(&p[1]) {
            return Some(today.add_days(-7));
        }
        if words.month.has(&p[1]) && !has_day {
            let (y, m) = prev_month(today.y, today.m);
            return same_day(y, m, today.d);
        }
    }

    // day number: digits, "5-го", or (tens) + ordinal word
    let mut day: Option<u32> = None;
    let mut month: Option<u32> = None;
    for (i, w) in ws.iter().enumerate() {
        let (num, _) = split_number(w);
        if num.is_some() && day.is_none() {
            let raw = w.split('-').next().unwrap_or("");
            if raw.contains('.') || raw.contains(',') {
                let r = raw.replace(',', ".");
                let (a, b) = match r.find('.') {
                    Some(k) => (&r[..k], &r[k + 1..]),
                    None => (r.as_str(), ""),
                };
                if all_digits(a) && all_digits(b) {
                    day = a.parse().ok();
                    month = b.parse().ok();
                }
            } else if all_digits(raw) {
                day = raw.parse().ok();
            }
        } else if let Some(o) = words.ordinal.get(w) {
            let tens = if i > 0 && words.tens.has(&ws[i - 1]) { words.units.get(&ws[i - 1]).unwrap_or(0) } else { 0 };
            day = Some(o + tens);
        } else if let Some(m) = words.month_num.get(w) {
            month = Some(m);
        } else if w.split('.').count() == 3 && w.split('.').all(all_digits) {
            // 05.12.2025
            let p: Vec<u32> = w.split('.').filter_map(|p| p.parse().ok()).collect();
            if let [d, m, y] = p[..] {
                day = Some(d);
                month = Some(m);
                year = Some(if y < 100 { y + 2000 } else { y } as i32);
            }
        }
    }
    match (day, month, year) {
        (None, Some(month), _) => {
            let y = year.unwrap_or(today.y - (month > today.m) as i32);
            return if (y, month) == (today.y, today.m) { Some(today) } else { Date::new(y, month, 1) };
        }
        (None, None, Some(y)) => return same_day(y, today.m, today.d),
        (Some(day), Some(month), Some(y)) => return Date::new(y, month, day),
        _ => {}
    }
    if let Some(day) = day {
        if let Some(month) = month {
            let mut d = Date::new(today.y, month, day);
            if d.is_some_and(|x| x > today) {
                d = Date::new(today.y - 1, month, day);
            }
            return d;
        }
        let mut d = Date::new(today.y, today.m, day);
        if d.is_none_or(|x| x > today) {
            let (y, m) = prev_month(today.y, today.m);
            d = Date::new(y, m, day);
        }
        return d;
    }

    if ws.iter().any(|w| words.today.has(w)) {
        return Some(today);
    }
    None
}
