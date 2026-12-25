const $ = (id) => document.getElementById(id);
const phrase = $("phrase"), state = $("state"), language = $("language");

// label: name, colour in the light and in the dark theme
const CATEGORIES = {
  groceries: ["Groceries", "#257DE0", "#2D84E8"],
  dining_fastfood: ["Cafés and restaurants", "#F47230", "#F2712E"],
  alcohol_tobacco: ["Alcohol and tobacco", "#940B59", "#BA3978"],
  transport_taxi: ["Transport", "#6A4CE2", "#7358EE"],
  auto: ["Car", "#F2A600", "#E89F00"],
  housing: ["Housing", "#893704", "#AC562D"],
  home: ["Home", "#00B894", "#00B793"],
  telecom: ["Phone and subscriptions", "#5DBBEC", "#57B5E6"],
  health_pharmacy: ["Health", "#008A17", "#1A9425"],
  personal_care: ["Personal care", "#BC7DEB", "#BB7CE9"],
  sport: ["Sport", "#59D029", "#52CA1D"],
  clothing: ["Clothes", "#073DCA", "#2862F0"],
  electronics: ["Electronics", "#71839E", "#7788A4"],
  leisure: ["Entertainment", "#E33EB1", "#E642B4"],
  hobby: ["Hobby", "#950AAE", "#AD35C6"],
  travel: ["Travel", "#00767D", "#1C8289"],
  children: ["Children", "#DCA288", "#D59B81"],
  pets: ["Pets", "#A47B58", "#A9805D"],
  education: ["Education", "#414E85", "#5F6EA7"],
  gifts: ["Gifts and donations", "#EE7FAC", "#E97BA8"],
  finance: ["Finance", "#D02A56", "#DA365E"],
  dacha: ["Garden and cottage", "#626524", "#737736"],
  other_misc: ["Other", "#B4B7BD", "#62666E"],
};

// phrase, translation
const EXAMPLES = {
  en: [
    ["Yesterday coffee $4.50 and a taxi 18"],
    ["Dinner with friends on Friday, 64 dollars"],
    ["Paid the plumber 150 pounds last Monday"],
    ["Headphones for 60 euros and a phone case 15"],
    ["So I got the car washed, that was 12, and then lunch for 9.50, don't ask"],
    ["Cat food 22 and the vet 90"],
    ["January 1st 2025, a winter jacket for $120"],
  ],
  ru: [
    ["вчера кофе 85 и такси 250", "Yesterday coffee 85 and a taxi 250"],
    ["в пятницу ужинали в ресторане на 1400", "On Friday we had dinner at a restaurant for 1400"],
    ["абонемент в зал полторы тысячи", "Gym membership, one and a half thousand"],
    ["наушники 45 долларов и чехол 300", "Headphones 45 dollars and a case 300"],
    ["корм коту 400 и ветеринар 900", "Cat food 400 and the vet 900"],
    ["1 января 2025 года куртка 3500", "On 1 January 2025 a jacket for 3500"],
  ],
};

const make = (tag, text = "", className = "") => Object.assign(document.createElement(tag), { textContent: text, className });

// What is shown

const day = (date) => `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;

function when(iso) {
  const now = new Date();
  if (iso === day(now)) return "today";
  now.setDate(now.getDate() - 1);
  if (iso === day(now)) return "yesterday";
  return new Date(`${iso}T12:00`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
}

const money = (amount, currency) =>
  new Intl.NumberFormat("en", { style: "currency", currency, currencyDisplay: "narrowSymbol", minimumFractionDigits: amount % 1 ? 2 : 0 }).format(amount);

const top = (label) => label?.split("/")[0];
const isDark = matchMedia("(prefers-color-scheme: dark)");
const color = (label) => (CATEGORIES[top(label)] ?? CATEGORIES.other_misc)[isDark.matches ? 2 : 1];

const name = (label) => CATEGORIES[top(label)]?.[0] ?? label;

function row(item) {
  const line = make("div", "", "row");
  line.style.setProperty("--color", color(item.category));
  const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  icon.setAttribute("aria-hidden", "true");
  icon.append(document.createElementNS("http://www.w3.org/2000/svg", "use"));
  icon.firstChild.setAttribute("href", `icons.svg#${CATEGORIES[top(item.category)] ? top(item.category) : "other_misc"}`);
  const about = make("div");
  const title = item.desc ?? item.spoken ?? (item.category ? name(item.category) : "No description");
  about.append(Object.assign(make("span", title), { lang: item.desc || item.spoken ? language.value : "en" }));
  about.append(make("small", `${item.category ? name(item.category) : "No category"} · ${when(item.date)}`));
  if (item.category && item.confidence !== null && item.confidence < 0.75) {
    const others = item.top3.filter((label) => top(label) !== top(item.category)).map(name);
    if (others.length) about.append(make("small", `Not sure. It could also be: ${others.join("; ")}`));
  }
  const amount = item.amount === null ? make("b", "no amount", "missing") : make("b", money(item.amount, item.currency));
  line.append(icon, about, amount);
  return line;
}

let shown = [];

function show(items) {
  shown = items;
  const place = $("expenses");
  place.replaceChildren();
  $("json").textContent = JSON.stringify(items, null, 2);
  const paid = items.filter((item) => item.amount !== null);
  if (!paid.length) {
    place.append(make("p", phrase.value.trim() ? "No amount in this phrase yet." : "Your expenses will show up here.", "none"));
    return;
  }
  const sums = new Map();
  for (const item of paid) sums.set(item.currency, (sums.get(item.currency) ?? 0) + item.amount);
  const total = make("div", "", "total");
  total.append(make("b", [...sums].map(([currency, sum]) => money(sum, currency)).join(" + ")));
  total.append(make("span", items.length === 1 ? "1 expense" : `${items.length} expenses`));
  place.append(total);
  if (sums.size === 1 && paid.length > 1) {
    const bar = make("div", "", "bar");
    for (const item of paid) {
      const part = make("i");
      part.style.cssText = `--color: ${color(item.category)}; flex: ${item.amount}`;
      bar.append(part);
    }
    place.append(bar);
  }
  place.append(...items.map(row));
}

isDark.addEventListener("change", () => show(shown));

// The parser: one phrase at a time, and after it only the latest one

let parser, isBusy, waiting, model;

function parse(text) {
  if (isBusy) return void (waiting = text);
  isBusy = true;
  parser.postMessage({ text, today: day(new Date()) });
}

function answer({ data }) {
  if (data.error) return void (state.textContent = `The model did not load: ${data.error}. Reload the page to try again.`);
  if (data.progress) return void (state.textContent = `Loading the model: ${Math.round(data.progress * 100)}% of ${Math.round(data.size / 1e6)} MB`);
  if (data.version) model = `Model ${data.version}`;
  if (data.items) {
    show(data.items);
    state.textContent = data.text.trim() ? `${model}, ${Math.max(1, Math.round(data.ms))} ms in your browser` : `${model} is ready`;
  }
  isBusy = false;
  if (waiting !== null) {
    const text = waiting;
    waiting = null;
    parse(text);
  }
}

/** The field is as tall as its text. */
function fit() {
  phrase.style.height = "auto";
  phrase.style.height = `${phrase.scrollHeight}px`;
}

function write(text, translation = "") {
  if (phrase.value !== text) phrase.value = text;
  fit();
  $("translation").textContent = translation;
  for (const button of document.querySelectorAll(".examples button")) button.ariaPressed = String(button.textContent === text);
  parse(text);
}

phrase.addEventListener("input", () => write(phrase.value));
addEventListener("resize", fit);

/** Another language is another model: a new worker with it, and the memory of the old one is free. */
function choose(lang) {
  language.value = lang;
  phrase.lang = lang;
  parser?.terminate();
  parser = new Worker(`parser.js?${lang}`);
  parser.onerror = () => (state.textContent = "This browser cannot run the model.");
  parser.onmessage = answer;
  isBusy = true;
  waiting = null;
  state.textContent = "Loading the model…";
  document.querySelector(".examples").replaceChildren(...EXAMPLES[lang].map(([text, translation = ""]) => {
    const button = Object.assign(make("button", text), { type: "button", lang, title: translation });
    button.addEventListener("click", () => {
      write(text, translation);
      phrase.scrollIntoView({ block: "nearest" });
    });
    return button;
  }));
  show([]);
  write(...EXAMPLES[lang][0]);
}

language.addEventListener("change", () => {
  history.replaceState(null, "", language.value === "en" ? location.pathname : `?lang=${language.value}`);
  choose(language.value);
});
choose(new URLSearchParams(location.search).get("lang") === "ru" ? "ru" : "en");
