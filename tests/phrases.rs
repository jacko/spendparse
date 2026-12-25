use spendparse::{Date, Parser};

fn parser() -> Parser {
    let read = |f: &str| std::fs::read(format!("{}/models/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Parser::load(&read("ru.model"), Some(&read("ru.index"))).unwrap()
}

/// Amount, currency, date and category of every item, with today = 2026-12-25 (a Friday).
fn items(p: &Parser, text: &str) -> Vec<(f64, &'static str, String, String)> {
    let r = p.parse(text, Date::parse("2026-12-25").unwrap());
    r.items.into_iter().map(|i| (i.amount.unwrap(), i.currency, i.date.iso(), i.category.unwrap())).collect()
}

#[test]
fn phrases() {
    let p = parser();
    type Want = (f64, &'static str, &'static str, &'static str);
    let cases: [(&str, &[Want]); 7] = [
        ("вчера кофе восемьдесят пять гривен", &[(85.0, "UAH", "2026-12-24", "dining_fastfood")]),
        (
            "вчера кофе 85 и такси 250",
            &[(85.0, "UAH", "2026-12-24", "dining_fastfood"), (250.0, "UAH", "2026-12-24", "transport_taxi")],
        ),
        ("на продукты хлеб 50", &[(50.0, "UAH", "2026-12-25", "groceries")]),
        ("корм коту полторы тысячи", &[(1500.0, "UAH", "2026-12-25", "pets")]),
        ("5 февраля 2025 года продукты 1000 гривен", &[(1000.0, "UAH", "2025-02-05", "groceries")]),
        ("в прошлом году 27 декабря подарок маме 40 евро", &[(40.0, "EUR", "2025-12-27", "gifts")]),
        ("подписка на нетфликс 9 долларов 99 центов", &[(9.99, "USD", "2026-12-25", "telecom/subscriptions")]),
    ];
    for (text, want) in cases {
        let want: Vec<_> = want.iter().map(|&(a, c, d, l)| (a, c, d.to_string(), l.to_string())).collect();
        assert_eq!(items(&p, text), want, "{text}");
    }
}

#[test]
fn own_examples() {
    let mut p = parser();
    assert!(p.add_example("глина", "Керамика"));
    assert_eq!(items(&p, "глина 300")[0].3, "Керамика");
    assert_eq!(items(&p, "купил глину 300")[0].3, "Керамика");
}
