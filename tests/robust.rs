//! Broken files and strange phrases must not stop the app.

use spendparse::{Date, Parser};

fn read(file: &str) -> Vec<u8> {
    std::fs::read(format!("{}/models/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Bytes in the header, the word lists and the examples replaced in turn: an error or a working parser.
#[test]
fn broken_files_are_errors() {
    let model = read("ru.model");
    let today = Date::parse("2026-12-25").unwrap();
    let find = |name: &[u8]| model.windows(4).rposition(|w| w == name).unwrap();
    let (words, examples) = (find(b"WORD"), find(b"EXMP"));
    let places = (0..64).chain((words..words + 3000).step_by(197)).chain((words + 3000..examples).step_by(3001));
    for at in places.chain(examples..examples + 16) {
        for value in [0, 255] {
            let mut broken = model.clone();
            broken[at] = value;
            if let Ok(p) = Parser::load(&broken) {
                p.parse("вчера кофе 85 и на продукты 250", today);
            }
        }
    }
    for part in [0, 3, 100, words, examples, examples + 1000, model.len() - 1] {
        assert!(Parser::load(&model[..part]).is_err());
    }
    let mut longer = model;
    longer.push(0);
    assert!(Parser::load(&longer).is_err());
}

#[test]
fn strange_phrases() {
    let p = Parser::load(&read("ru.model")).unwrap();
    let huge = "9".repeat(400);
    let phrases = [
        "",
        " ",
        ".",
        "🙂",
        "0",
        "кофе",
        "кофе 0",
        "\u{0}",
        "e\u{301} 5",
        &format!("кофе {huge}"),
        &format!("кофе 50 {huge} дней назад"),
        &format!("кофе 50 {huge} месяцев назад"),
        &format!("кофе 50 {huge} лет назад 9 мая"),
        &format!("5 февраля {huge} года кофе 50"),
        "31.02.2025 кофе 50",
        "99.99.9999 кофе 50",
        "32 декабря кофе 50",
        "1.2.3.4 кофе",
        &"кофе 50 и ".repeat(100),
    ];
    for text in phrases {
        for today in ["2026-12-25", "2024-02-29", "2026-01-01"] {
            let r = p.parse(text, Date::parse(today).unwrap());
            r.to_json(&p, true);
        }
    }
}
