//! Quality of the model on the phrases in tests/data.
//!
//!     cargo run --release --example eval

use spendparse::categories::top_of;
use spendparse::{Date, Item, Parser};

fn read(file: &str) -> Vec<u8> {
    let path = format!("{}/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The columns of every line that is not a comment.
fn rows(file: &str) -> Vec<Vec<String>> {
    let text = String::from_utf8(read(file)).unwrap();
    let lines = text.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines.map(|l| l.split('\t').map(String::from).collect()).collect()
}

fn print(name: &str, right: usize, of: usize) {
    println!("{name:<52} {:5.1}%  {right} of {of}", 100.0 * right as f64 / of as f64);
}

/// "85 UAH 2026-12-24" against an item.
fn same_money_and_date(want: &[&str], got: &Item) -> bool {
    got.amount == want[0].parse().ok() && got.currency == want[1] && got.date.iso() == want[2]
}

fn main() {
    let p = Parser::load(&read("models/ru.model"), Some(&read("models/ru.index"))).unwrap();
    let today = Date::parse("2026-12-24").unwrap();

    let phrases = rows("tests/data/phrases.tsv");
    let (mut money, mut whole) = (0, 0);
    for r in &phrases {
        let got = p.parse(&r[0], today).items;
        let want: Vec<Vec<&str>> = r[1..].iter().map(|x| x.split(' ').collect()).collect();
        let fits = got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| same_money_and_date(w, g));
        let named = got
            .iter()
            .zip(&want)
            .all(|(g, w)| g.category.as_deref().is_some_and(|c| w[3].split(',').any(|x| x == top_of(c))));
        money += fits as usize;
        whole += (fits && named) as usize;
    }
    print("Whole phrases: items, amounts, currencies, dates", money, phrases.len());
    print("Whole phrases: the same and every category", whole, phrases.len());

    let dates = rows("tests/data/dates.tsv");
    let right = dates.iter().filter(|r| {
        let got = p.parse(&r[1], Date::parse(&r[0]).unwrap()).items;
        got.len() == r.len() - 2
            && got.iter().zip(&r[2..]).all(|(g, w)| same_money_and_date(&w.split(' ').collect::<Vec<_>>(), g))
    });
    print("Phrases with years and foreign currencies", right.count(), dates.len());

    let known: std::collections::HashSet<&str> = p.index.iter().flat_map(|i| &i.texts).map(String::as_str).collect();
    let (mut n, mut first, mut third, mut new, mut new_first) = (0, 0, 0, 0, 0);
    for r in rows("tests/data/descriptions.tsv") {
        let item = p.parse(&format!("{} 500 гривен.", r[1]), today).items.into_iter().next();
        let top3 = item.as_ref().map_or(&[][..], |i| &i.top3);
        let right = item.as_ref().and_then(|i| i.category.as_deref()).is_some_and(|c| top_of(c) == r[0]);
        n += 1;
        first += right as usize;
        third += top3.iter().any(|c| top_of(c) == r[0]) as usize;
        if !known.contains(r[1].replace('ё', "е").as_str()) {
            new += 1;
            new_first += right as usize;
        }
    }
    print("Category of a description", first, n);
    print("Category of a description, among the first three", third, n);
    print("Category of a description that is not in the index", new_first, new);
}
