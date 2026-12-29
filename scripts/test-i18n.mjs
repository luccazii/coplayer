import assert from "node:assert/strict";
import test from "node:test";
import { build } from "vite";

const bundle = await build({
  configFile: false,
  logLevel: "silent",
  resolve: {
    alias: {
      "@tauri-apps/api/core": "data:text/javascript,export const invoke=async()=>null;export const isTauri=()=>false;",
      "@tauri-apps/api/event": "data:text/javascript,export const listen=async()=>()=>{};",
    },
  },
  build: {
    write: false,
    minify: false,
    lib: {
      entry: "src/i18n/index.ts",
      formats: ["es"],
    },
    rollupOptions: {
      external: ["vue"],
    },
  },
});

const enBundle = await build({
  configFile: false,
  logLevel: "silent",
  build: {
    write: false,
    lib: {
      entry: "src/i18n/messages/en.ts",
      formats: ["es"],
    },
  },
});

const ptBundle = await build({
  configFile: false,
  logLevel: "silent",
  build: {
    write: false,
    lib: {
      entry: "src/i18n/messages/pt-BR.ts",
      formats: ["es"],
    },
  },
});

async function loadCatalog(result, exportName) {
  const code = result[0].output[0].code;
  const mod = await import(`data:text/javascript;base64,${Buffer.from(code).toString("base64")}`);

  return mod[exportName];
}

const en = await loadCatalog(enBundle, "en");
const ptBR = await loadCatalog(ptBundle, "ptBR");

function placeholders(text) {
  return [...text.matchAll(/\{(\w+)\}/g)].map((match) => match[1]).sort();
}

test("en and pt-BR message catalogs have 100% key parity, non-empty values, and matching placeholders", () => {
  const enKeys = Object.keys(en).sort();
  const ptKeys = Object.keys(ptBR).sort();

  assert.deepEqual(ptKeys, enKeys);
  assert.ok(enKeys.length > 200);

  for (const key of enKeys) {
    assert.ok(en[key].trim().length > 0, `Empty en value for ${key}`);
    assert.ok(ptBR[key].trim().length > 0, `Empty pt-BR value for ${key}`);
    assert.deepEqual(
      placeholders(ptBR[key]),
      placeholders(en[key]),
      `Placeholder mismatch for ${key}`,
    );
  }
});

test("detectSystemLocale maps pt* to pt-BR and all other locales to en", () => {
  const code = bundle[0].output[0].code;
  const fnMatch = code.match(/function detectSystemLocale\([\s\S]*?return "en";\s*\}/);
  assert.ok(fnMatch, "detectSystemLocale should be bundled");

  const detect = new Function(`${fnMatch[0]}; return detectSystemLocale;`)();
  assert.equal(detect("pt-BR"), "pt-BR");
  assert.equal(detect("pt-PT"), "pt-BR");
  assert.equal(detect("pt"), "pt-BR");
  assert.equal(detect("PT_BR"), "pt-BR");
  assert.equal(detect("en-US"), "en");
  assert.equal(detect("en"), "en");
  assert.equal(detect("de-DE"), "en");
  assert.equal(detect(""), "en");
});
