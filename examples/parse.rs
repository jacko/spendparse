//! Parse phrases from the command line or stdin, one JSON line per phrase.
//!
//!     cargo run --release --example parse -- models/ru.model --index models/ru.index "вчера кофе 85"
//!     echo "вчера кофе 85" | cargo run --release --example parse -- models/ru.model --index models/ru.index
//!
//! Options: --index FILE, --today YYYY-MM-DD (default: today, UTC), --debug (tokens, tags, logits, vectors),
//! --embed (each line is a description; prints its vector, as in the index).
//! A stdin line "YYYY-MM-DD<TAB>phrase" sets today for that phrase. stdout is flushed after every line, so a
//! long-running process can serve requests.

use std::io::{BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use spendparse::{Date, Parser};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut model = None;
    let mut index = None;
    let mut today = None;
    let mut debug = false;
    let mut embed = false;
    let mut phrases = Vec::new();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--index" => index = args.next(),
            "--today" => today = args.next().and_then(|d| Date::parse(&d)),
            "--debug" => debug = true,
            "--embed" => embed = true,
            _ if model.is_none() => model = Some(a),
            _ => phrases.push(a),
        }
    }
    let Some(model) = model else {
        eprintln!("usage: parse <model> [--index FILE] [--today YYYY-MM-DD] [--debug] [--embed] [phrase ...]");
        std::process::exit(2);
    };
    let read = |p: &str| std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"));
    let t0 = std::time::Instant::now();
    let p = Parser::load(&read(&model), index.as_deref().map(read).as_deref()).unwrap_or_else(|e| panic!("{e}"));
    eprintln!(
        "loaded in {:.0} ms: d {}, layers {}, buckets {}, {} index examples",
        t0.elapsed().as_secs_f64() * 1e3,
        p.model.config.d,
        p.model.config.layers,
        p.model.config.n_buckets,
        p.index.as_ref().map_or(0, |i| i.len())
    );
    let today = today.unwrap_or_else(|| {
        let s = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Date::from_days((s / 86_400) as i64)
    });
    let out = std::io::stdout();
    let mut out = out.lock();
    let mut run = |line: &str| {
        if embed {
            let _ = writeln!(out, "{:?}", p.embed(line).unwrap_or_default());
            return;
        }
        let (d, text) = match line.split_once('\t') {
            Some((d, t)) if Date::parse(d).is_some() => (Date::parse(d).unwrap(), t),
            _ => (today, line),
        };
        let _ = writeln!(out, "{}", p.parse(text, d).to_json(&p, debug));
        let _ = out.flush();
    };
    if phrases.is_empty() {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            run(&line);
        }
    } else {
        for ph in &phrases {
            run(ph);
        }
    }
}
