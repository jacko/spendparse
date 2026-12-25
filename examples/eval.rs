//! Quality of the model on tests/data, in the metrics usual for spoken language understanding.
//!
//!     cargo run --release --example eval          # Russian
//!     cargo run --release --example eval -- en    # English

use std::collections::{BTreeMap, HashSet};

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

/// A share with its 95% confidence interval (Wilson).
fn share(name: &str, right: usize, of: usize) {
    let (n, p, z) = (of as f64, right as f64 / of as f64, 1.96f64);
    let middle = (p + z * z / (2.0 * n)) / (1.0 + z * z / n);
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / (1.0 + z * z / n);
    let (low, high) = (100.0 * (middle - half), 100.0 * (middle + half));
    println!("  {name:<46} {:5.1}%  [{low:.1}, {high:.1}]  {right} of {of}", 100.0 * p);
}

/// How many were expected, found, and both.
#[derive(Default)]
struct Counts {
    want: usize,
    got: usize,
    right: usize,
}

impl Counts {
    fn f1(&self) -> f64 {
        200.0 * self.right as f64 / (self.want + self.got) as f64
    }

    fn print(&self, name: &str) {
        let of = |n: usize| 100.0 * self.right as f64 / n as f64;
        println!("  {name:<46} {:5.1}   precision {:.1}, recall {:.1}", self.f1(), of(self.got), of(self.want));
    }
}

/// "85 UAH 2026-12-24" against an item.
fn same_money_and_date(want: &[&str], got: &Item) -> bool {
    got.amount == want[0].parse().ok() && got.currency == want[1] && got.date.iso() == want[2]
}

fn main() {
    let language = std::env::args().nth(1).unwrap_or("ru".into());
    let data = |file: &str| rows(&format!("tests/data/{language}/{file}"));
    let p = Parser::load(&read(&format!("models/{language}.model"))).unwrap();
    let today = Date::parse("2026-12-24").unwrap();

    let phrases = data("phrases.tsv");
    let (mut money, mut whole, mut amounts) = (0, 0, Counts::default());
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
        amounts.want += want.len();
        amounts.got += got.len();
        let mut left: Vec<f64> = got.iter().filter_map(|g| g.amount).collect();
        for w in &want {
            let amount: f64 = w[0].parse().unwrap();
            if let Some(i) = left.iter().position(|&x| x == amount) {
                left.swap_remove(i);
                amounts.right += 1;
            }
        }
    }
    println!("Phrases");
    share("Exact match", whole, phrases.len());
    share("Exact match without the categories", money, phrases.len());
    let dates = data("dates.tsv");
    let right = dates.iter().filter(|r| {
        let got = p.parse(&r[1], Date::parse(&r[0]).unwrap()).items;
        got.len() == r.len() - 2
            && got.iter().zip(&r[2..]).all(|(g, w)| same_money_and_date(&w.split(' ').collect::<Vec<_>>(), g))
    });
    share("Exact match of years and foreign currencies", right.count(), dates.len());
    amounts.print("F1 of the amounts");

    let known: HashSet<&str> = p.examples.texts.iter().map(String::as_str).collect();
    let (mut all, mut all_first, mut new, mut first, mut third) = (0, 0, 0, 0, 0);
    let mut by_category: BTreeMap<String, Counts> = BTreeMap::new();
    for r in data("descriptions.tsv") {
        let item = p
            .parse(&format!("{} {}.", r[1], if language == "ru" { "500 гривен" } else { "20 dollars" }), today)
            .items
            .into_iter()
            .next();
        let got = item.as_ref().and_then(|i| i.category.as_deref()).map(top_of);
        let right = got == Some(r[0].as_str());
        all += 1;
        all_first += right as usize;
        if known.contains(r[1].replace('ё', "е").as_str()) {
            continue;
        }
        new += 1;
        first += right as usize;
        third += item.iter().flat_map(|i| &i.top3).any(|c| top_of(c) == r[0]) as usize;
        if let Some(c) = got {
            by_category.entry(c.to_string()).or_default().got += 1;
        }
        let want = by_category.entry(r[0].clone()).or_default();
        want.want += 1;
        want.right += right as usize;
    }
    println!("\nCategory of a description that is not among the examples");
    share("Accuracy", first, new);
    share("Accuracy of the first three", third, new);
    let mean = by_category.values().map(Counts::f1).sum::<f64>() / by_category.len() as f64;
    println!("  {:<46} {mean:5.1}   {} categories", "Macro F1", by_category.len());
    let mut worst: Vec<_> = by_category.iter().map(|(name, c)| (c.f1(), name, c.want)).collect();
    worst.sort_by(|a, b| a.0.total_cmp(&b.0));
    let worst: Vec<String> = worst.iter().take(3).map(|(f, name, n)| format!("{name} {f:.1} (of {n})")).collect();
    println!("  {:<46} {}", "Lowest F1", worst.join(", "));
    println!("\nCategory of any description");
    share("Accuracy", all_first, all);
}
