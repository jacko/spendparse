# spendparse

A small model for mobile apps that turns a spoken expense into data. You say what you spent, it finds the amount, currency, date and category.

It runs on the phone itself: no server, no internet, and nothing leaves the device. The model of a language is one file of about 24 MB, the library is written in Rust with no dependencies.

It works with **English** and **Russian**.

> Yesterday coffee four fifty and a taxi eighteen dollars

```json
[
  {"amount": 4.5, "currency": "USD", "date": "2026-12-24", "desc": "coffee", "category": "dining_fastfood"},
  {"amount": 18,  "currency": "USD", "date": "2026-12-24", "spoken": "taxi", "category": "transport_taxi"}
]
```

(Shortened: the real output also has a confidence and the next best categories.)

The input is text. For speech, put a recognizer in front of it, for example [tinyasr](https://github.com/dkaraush/tinyasr).

## Try it

In the browser: **[jacko.github.io/spendparse/web](https://jacko.github.io/spendparse/web/)**. The model runs in the page, your phrases stay there. (The code is in [`web/`](web), `web/build.sh` builds it.)

In the terminal:

```bash
cargo run --release --example parse -- models/en.model "yesterday coffee 4.50 and a taxi 18"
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

for item in parser.parse("cat food 22", today).items {
    println!("{:?} {} {:?}", item.amount, item.currency, item.category);
}

// Where your user is, "lunch 12" means pounds.
parser.set_default_currency("GBP");

// Teach it a category of your own. No training needed.
parser.add_example("glazing clay", "Pottery");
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
| Files | `en.model`, 23 MB; `ru.model`, 24 MB |
| Speed | about 5 ms per phrase on an Apple M1 Pro, one thread |

The transformer finds the amounts, dates and descriptions in a phrase. The file also holds about 40,000 examples: short descriptions with their categories. A new description gets the category of the closest ones. That is why a new category needs only examples, not training.

## Quality

Measured with the metrics usual for spoken language understanding, as in [MASSIVE](https://arxiv.org/abs/2204.08582) and [MTOP](https://arxiv.org/abs/2008.09335). The range is the 95% confidence interval. Run it yourself: `cargo run --release --example eval -- en` (or `ru`).

| Metric | English | Range | Russian | Range |
|---|---|---|---|---|
| Exact match: every amount, currency, date and category is right | 97.7% | 95.3–98.9 | 91.7% | 88.0–94.3 |
| Exact match without the categories | 98.3% | 96.2–99.3 | 97.3% | 94.8–98.6 |
| F1 of the amounts | 99.4 | | 98.8 | |
| Category accuracy | 97.3% | 95.8–98.3 | 94.7% | 93.2–95.9 |
| Category accuracy, first three guesses | 99.2% | 98.2–99.7 | 97.5% | 96.4–98.3 |
| Category macro F1, 23 categories | 97.4 | | 94.6 | |

The first three rows: 300 phrases in each language, with 403 expenses in English and 369 in Russian. The category rows: descriptions that are not among the examples in the model, 637 in English and 1,094 in Russian. Every language has its own tests, so do not compare the two columns.

What these numbers do not show:

- The phrases are written, not recorded, and an AI assistant helped to write both them and the training data. Expect lower results on real speech: on 300 looser phrases, with side remarks, slang and half-sentences, `en-1` gets 85% exactly right and `ru-1` 80%.
- Every phrase has an expense in it. How often the model finds one in other talk is not measured.
- With 300 phrases, a difference of a point or two between models means nothing.

## Versions

Every language has its own count: `ru-1`, `ru-2`, `en-1`. The file in `models/` is always the newest, older ones stay in the releases.

| Model | Date | Exact match | What changed |
|---|---|---|---|
| `en-1` | 2026-12-25 | 97.7% | First English model |
| `ru-1` | 2026-12-26 | 91.7% | First release |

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

- Currencies: US dollar, pound, euro and hryvnia. If none is named, it is dollars in English and hryvnias in Russian, unless you set another one.
- It expects expenses. Income and debts come out as expenses too.
- A side remark, or a number that is not a price, is sometimes taken for one more expense.
- Russian: in a list typed without commas ("тетради 14 вино 23") an amount is sometimes lost. With commas this is rare.
- English: "two fifty" is always 2.50, "3/5" is March 5, and holidays ("on Christmas") are not understood as dates.

## How it was trained

On 300,000 generated phrases, built from the descriptions in the examples and 6,000 (Russian) or 6,500 (English) sentence patterns, both written with the help of an AI assistant. No recordings were used. To learn which words are close in meaning, the model copied the vectors of a large one, [Harrier 27B](https://huggingface.co/microsoft/harrier-oss-v1-27b) (MIT), on the descriptions and on common nouns from [FrequencyWords](https://github.com/hermitdave/FrequencyWords) (CC BY-SA 4.0). The training data is not part of this repository.

## License

Copyright © 2026 jacko. [GPL-3.0 or later](LICENSE), for the code and the model files. You can use them in a commercial app too, as long as you publish the source code of that app.
