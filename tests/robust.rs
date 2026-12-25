//! Broken files and strange phrases must not stop the app.

use spendparse::{Date, Parser};

fn read(file: &str) -> Vec<u8> {
    std::fs::read(format!("{}/models/{file}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

/// Every byte of the model's header and word lists replaced in turn (with a step): an error or a working parser.
#[test]
fn broken_files_are_errors() {
    let (model, index) = (read("ru.model"), read("ru.index"));
    let today = Date::parse("2026-12-25").unwrap();
    let words = model.windows(4).rposition(|w| w == b"WORD").unwrap();
    let places = (0..200).chain((words..words + 3000).step_by(97)).chain((words + 3000..model.len()).step_by(3001));
    for at in places {
        for value in [0, 255] {
            let mut broken = model.clone();
            broken[at] = value;
            if let Ok(p) = Parser::load(&broken, None) {
                p.parse("вчера кофе 85 и на продукты 250", today);
            }
        }
    }
    for at in 0..40 {
        let mut broken = index.clone();
        broken[at] = 255;
        assert!(Parser::load(&model, Some(&broken)).is_err() || at >= 20, "{at}");
    }
    for part in [0, 3, 100, words, model.len() - 1] {
        assert!(Parser::load(&model[..part], None).is_err());
    }
    assert!(Parser::load(&model, Some(&index[..index.len() / 2])).is_err());
}

#[test]
fn strange_phrases() {
    let p = Parser::load(&read("ru.model"), Some(&read("ru.index"))).unwrap();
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
