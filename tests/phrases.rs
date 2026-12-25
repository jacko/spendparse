use spendparse::{Date, Parser};

fn parser() -> Parser {
    let read = |f: &str| std::fs::read(format!("{}/models/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    Parser::load(&read("ru.model")).unwrap()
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
    let cases: [(&str, &[Want]); 18] = [
        ("вчера кофе восемьдесят пять гривен", &[(85.0, "UAH", "2026-12-24", "dining_fastfood")]),
        (
            "вчера кофе 85 и такси 250",
            &[(85.0, "UAH", "2026-12-24", "dining_fastfood"), (250.0, "UAH", "2026-12-24", "transport_taxi")],
        ),
        (
            "кофе вчера 85, потом такси 250",
            &[(85.0, "UAH", "2026-12-24", "dining_fastfood"), (250.0, "UAH", "2026-12-24", "transport_taxi")],
        ),
        ("на продукты хлеб 50", &[(50.0, "UAH", "2026-12-25", "groceries")]),
        ("корм коту полторы тысячи", &[(1500.0, "UAH", "2026-12-25", "pets")]),
        ("5 февраля 2025 года продукты 1000 гривен", &[(1000.0, "UAH", "2025-02-05", "groceries")]),
        ("в прошлом году 27 декабря подарок маме 40 евро", &[(40.0, "EUR", "2025-12-27", "gifts")]),
        ("подписка на нетфликс 9 долларов 99 центов", &[(9.99, "USD", "2026-12-25", "telecom/subscriptions")]),
        ("Хлеб 38, кефир 54.", &[(38.0, "UAH", "2026-12-25", "groceries"), (54.0, "UAH", "2026-12-25", "groceries")]),
        (
            "Кроссовки, 2500 гривен. Такси, 140 гривен.",
            &[(2500.0, "UAH", "2026-12-25", "clothing"), (140.0, "UAH", "2026-12-25", "transport_taxi")],
        ),
        ("на прошлой неделе бензин 1200", &[(1200.0, "UAH", "2026-12-18", "auto/fuel_gasoline")]),
        ("в прошлом месяце стоматолог тысяч пять", &[(5000.0, "UAH", "2026-11-25", "health_pharmacy")]),
        ("сигареты сотню", &[(100.0, "UAH", "2026-12-25", "alcohol_tobacco")]),
        ("Такси 250 гривен домой.", &[(250.0, "UAH", "2026-12-25", "transport_taxi")]),
        ("Цветы 95 жене.", &[(95.0, "UAH", "2026-12-25", "gifts")]),
        ("2 кофе 170", &[(170.0, "UAH", "2026-12-25", "dining_fastfood")]),
        ("яблоки 2 кг 90", &[(90.0, "UAH", "2026-12-25", "groceries")]),
        ("обед 180грн", &[(180.0, "UAH", "2026-12-25", "dining_fastfood")]),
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

/// The model file with one more word list.
fn with_list(model: &[u8], name: &str, word: &str) -> Vec<u8> {
    let at = model.windows(4).position(|w| w == b"WORD").unwrap() + 4;
    let n = u32::from_le_bytes(model[at..at + 4].try_into().unwrap()) + 1;
    let mut list = n.to_le_bytes().to_vec();
    list.extend((name.len() as u16).to_le_bytes());
    list.extend(name.as_bytes());
    list.push(0);
    list.extend(1u32.to_le_bytes());
    list.extend((word.len() as u16).to_le_bytes());
    list.extend(word.as_bytes());
    [&model[..at], &list, &model[at + 4..]].concat()
}

#[test]
fn default_currency() {
    let model = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/models/ru.model")).unwrap();
    let today = Date::parse("2026-12-24").unwrap();
    let currencies = |model: &[u8]| {
        let items = Parser::load(model).unwrap().parse("кофе 85 и такси 20 евро", today).items;
        items.iter().map(|i| i.currency).collect::<Vec<_>>()
    };
    assert_eq!(currencies(&model), ["UAH", "EUR"]);
    assert_eq!(currencies(&with_list(&model, "default_currency", "USD")), ["USD", "EUR"]);
    assert!(Parser::load(&with_list(&model, "default_currency", "XXX")).is_err());

    let mut p = Parser::load(&model).unwrap();
    assert!(p.set_default_currency("GBP"));
    assert!(!p.set_default_currency("XXX"));
    let items = p.parse("кофе 85 и такси 20 евро", today).items;
    assert_eq!(items.iter().map(|i| i.currency).collect::<Vec<_>>(), ["GBP", "EUR"]);
}
