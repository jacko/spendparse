# spendparse

A small model for mobile apps that turns a spoken expense into data. You say what you spent, it finds the amount, currency, date and category.

It runs on the phone itself: no server, no internet, and nothing leaves the device. The model is one 24 MB file, the library is written in Rust with no dependencies.

It works with **Russian** for now.

> вчера кофе восемьдесят пять и такси двести пятьдесят

```json
[
  {"amount": 85,  "currency": "UAH", "date": "2026-12-24", "desc": "кофе", "category": "dining_fastfood"},
  {"amount": 250, "currency": "UAH", "date": "2026-12-24", "spoken": "такси", "category": "transport_taxi"}
]
```

(Shortened: the real output also has a confidence and the next best categories.)

The input is text. For speech, put a recognizer in front of it, for example [tinyasr](https://github.com/dkaraush/tinyasr).

## Try it

```bash
cargo run --release --example parse -- models/ru.model "вчера кофе 85 и такси 250"
```

## Use it

Rust:

```toml
[dependencies]
spendparse = { git = "https://github.com/jacko/spendparse" }
```

```rust
let mut parser = spendparse::Parser::load(&model_bytes)?;
let today = spendparse::Date::parse("2026-12-25").unwrap();

for item in parser.parse("корм коту 400", today).items {
    println!("{:?} {} {:?}", item.amount, item.currency, item.category);
}

// Teach it a category of your own. No training needed.
parser.add_example("глина", "Pottery");
```

C, Swift and others, through [`include/spendparse.h`](include/spendparse.h):

```bash
cargo rustc --release --lib --features c-api --crate-type staticlib
```

## The model

| | |
|---|---|
| Type | Transformer encoder that tags words, plus a nearest-neighbour search for the category |
| Size | 19 M parameters, 4 layers |
| Weights | INT8 |
| File | `ru.model`, 24 MB |
| Speed | about 30 ms per phrase on an Apple M1 Pro, one thread |

The transformer finds the amounts, dates and descriptions in a phrase. The file also holds 41,556 examples: short descriptions with their categories. A new description gets the category of the closest ones. That is why a new category needs only examples, not training.

## Quality

The test phrases were written separately from the training data. Some descriptions turned out to be in both, so the last row counts only the new ones. Run it yourself: `cargo run --release --example eval`.

| Test | Correct |
|---|---|
| Whole phrase: every amount, currency and date | 95.3% |
| Whole phrase: the same, and every category | 91.3% |
| Category of a description | 95.5% |
| Category of a description that is not among the examples | 92.8% |

The test phrases are written, not recorded. With real speech, expect recognition mistakes on top.

## Versions

Every language has its own count: `ru-1`, `ru-2`, `en-1`. The file in `models/` is always the newest, older ones stay in the releases.

| Model | Date | Whole phrases correct | What changed |
|---|---|---|---|
| `ru-1` | 2026-12-25 | 91.3% | First release |

An app can learn about a new model from one small file:

```
https://raw.githubusercontent.com/jacko/spendparse/main/models/models.json
```

1. Compare `version` with `parser.version()`. If they are the same, there is nothing to do.
2. Compare `format` with `spendparse::FORMAT`. If they differ, the new model needs a newer library, so keep the old one.
3. Download the file, check its `sha256`, load it, and only then replace the old one.

Category names are never renamed or reused, so saved expenses keep their category. New ones may appear.

## Categories

`groceries` `dining_fastfood` `alcohol_tobacco` `transport_taxi` `auto` `housing` `home` `telecom` `health_pharmacy` `personal_care` `sport` `clothing` `electronics` `leisure` `hobby` `travel` `children` `pets` `education` `gifts` `finance` `dacha` `other_misc`

Some have subcategories, such as `auto/fuel_gasoline` or `housing/rent`.

## Limits

- Currencies: hryvnia, US dollar and euro. If none is named, it is hryvnia.
- It expects expenses. Income and debts come out as expenses too.
- A side remark with a number in it is sometimes taken for one more expense.

## How it was trained

On 300,000 generated phrases, built from the descriptions in the examples and about 4,400 sentence patterns, both written with the help of an AI assistant. No recordings were used. To learn which words are close in meaning, the model copied the vectors of a large one, [Harrier 27B](https://huggingface.co/microsoft/harrier-oss-v1-27b) (MIT), on the descriptions and on common nouns from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) (CC BY-SA 4.0). The training data is not part of this repository.

## License

Copyright © 2026 jacko. [GPL-3.0 or later](LICENSE), for the code and the model files. You can use them in a commercial app too, as long as you publish the source code of that app.
