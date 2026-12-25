// spendparse in a worker, so that the page never waits for it. The language is in the address: parser.js?en
// In: {text, today}. Out: {progress, size} while the model loads, {version, bytes}, then {text, items, ms} for every phrase.
let lib, parser;

const memory = () => new Uint8Array(lib.memory.buffer);

function put(bytes) {
  const at = lib.spendparse_alloc(bytes.length);
  if (!at) throw new Error("not enough memory");
  memory().set(bytes, at);
  return at;
}

/** Calls f with the address of the text as a C string. */
function withText(text, f) {
  const bytes = new TextEncoder().encode(text.replaceAll("\0", "") + "\0");
  const at = put(bytes);
  try {
    return f(at);
  } finally {
    lib.spendparse_dealloc(at, bytes.length);
  }
}

/** The text at an address the library gave, which is freed. */
function take(at) {
  if (!at) return null;
  const all = memory();
  const text = new TextDecoder().decode(all.slice(at, all.indexOf(0, at)));
  lib.spendparse_string_free(at);
  return text;
}

async function get(url) {
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`${url}: ${answer.status}`);
  return answer;
}

async function load() {
  const lang = location.search.slice(1);
  const file = (await (await get("../models/models.json")).json())[lang];
  if (!file) throw new Error(`no model for "${lang}"`);
  const wasm = await (await get("spendparse.wasm")).arrayBuffer();
  lib = (await WebAssembly.instantiate(wasm)).instance.exports;
  if (lib.spendparse_format() !== file.format) throw new Error("the model needs another version of the library");

  const model = new Uint8Array(file.size);
  const reader = (await get(`../models/${lang}.model`)).body.getReader();
  let size = 0;
  for (let part = await reader.read(); !part.done; part = await reader.read()) {
    model.set(part.value, size);
    size += part.value.length;
    postMessage({ progress: size / file.size, size: file.size });
  }
  const at = put(model.subarray(0, size));
  parser = lib.spendparse_new(at, size);
  lib.spendparse_dealloc(at, size);
  if (!parser) throw new Error("the model file is broken");
  postMessage({ version: take(lib.spendparse_version(parser)), bytes: size });
}

const loaded = load();
loaded.catch((error) => postMessage({ error: error.message }));

onmessage = async ({ data: { text, today } }) => {
  await loaded;
  const start = performance.now();
  const json = withText(text, (t) => withText(today, (d) => take(lib.spendparse_parse(parser, t, d))));
  postMessage({ text, items: json ? JSON.parse(json).items : [], ms: performance.now() - start });
};
