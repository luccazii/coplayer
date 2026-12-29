// Copy only reviewed search labels from the local package, never note bodies or player data.
import { readFile, writeFile } from "node:fs/promises";

const packagePath = process.argv[2];
if (!packagePath) throw new Error("Pass the path to poe2.notes.json");

const source = JSON.parse(await readFile(packagePath, "utf8"));
if (source.game_id !== "poe2" || source.source_kind !== "curated_notes") {
  throw new Error("Expected the Path of Exile 2 curated notes package");
}

const entries = source.entities.map(({ key, aliases }) => {
  if (!/^[a-z0-9_]+$/.test(key)) throw new Error("Invalid entity key");

  const labels = new Set([key, key.replaceAll("_", " ")]);
  for (const { language, term } of aliases) {
    if (!["en", "pt-BR"].includes(language) || !term.trim()) {
      throw new Error(`Invalid alias for ${key}`);
    }

    labels.add(term.toLowerCase());
  }

  return [key, [...labels].sort()];
});

const vocabulary = Object.fromEntries(entries.sort(([a], [b]) => a.localeCompare(b, "en")));
if (!entries.length || Object.keys(vocabulary).length !== entries.length) {
  throw new Error("Expected distinct PoE2 entities");
}

const target = new URL("../src-tauri/src/knowledge/games/poe2.json", import.meta.url);
await writeFile(target, JSON.stringify(vocabulary, null, 2) + "\n");
