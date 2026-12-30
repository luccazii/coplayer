import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SEMVER_RE =
  /^\d+\.\d+\.\d+(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;

export function parseReleaseTag(tag) {
  if (typeof tag !== "string" || !tag.trim()) {
    throw new Error("Release tag is required.");
  }

  const version = tag.trim().replace(/^v/, "");
  if (!SEMVER_RE.test(version)) {
    throw new Error(`Invalid SemVer release tag: ${tag}`);
  }

  return version;
}

export async function syncReleaseVersion(tag, rootDir = process.cwd()) {
  const version = parseReleaseTag(tag);

  const packageJsonPath = resolve(rootDir, "package.json");
  const packageJson = JSON.parse(await readFile(packageJsonPath, "utf8"));
  packageJson.version = version;
  await writeFile(packageJsonPath, `${JSON.stringify(packageJson, null, 2)}\n`, "utf8");

  const tauriConfPath = resolve(rootDir, "src-tauri/tauri.conf.json");
  const tauriConf = JSON.parse(await readFile(tauriConfPath, "utf8"));
  tauriConf.version = version;
  await writeFile(tauriConfPath, `${JSON.stringify(tauriConf, null, 2)}\n`, "utf8");

  const cargoTomlPath = resolve(rootDir, "src-tauri/Cargo.toml");
  const cargoToml = await readFile(cargoTomlPath, "utf8");
  const updatedCargoToml = cargoToml.replace(
    /(\[package\][\s\S]*?\nversion\s*=\s*")([^"]+)(")/,
    `$1${version}$3`,
  );
  if (updatedCargoToml === cargoToml && !cargoToml.includes(`version = "${version}"`)) {
    throw new Error("Could not locate [package] version in src-tauri/Cargo.toml.");
  }

  await writeFile(cargoTomlPath, updatedCargoToml, "utf8");

  const cargoLockPath = resolve(rootDir, "src-tauri/Cargo.lock");
  const cargoLock = await readFile(cargoLockPath, "utf8");
  const updatedCargoLock = cargoLock.replace(
    /(\[\[package\]\]\r?\nname = "coplayer"\r?\nversion = ")([^"]+)(")/,
    `$1${version}$3`,
  );
  if (
    updatedCargoLock === cargoLock &&
    !cargoLock.includes(`name = "coplayer"\nversion = "${version}"`) &&
    !cargoLock.includes(`name = "coplayer"\r\nversion = "${version}"`)
  ) {
    throw new Error('Could not locate coplayer package version in src-tauri/Cargo.lock.');
  }

  await writeFile(cargoLockPath, updatedCargoLock, "utf8");

  return version;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const tag = process.argv[2];
  const version = await syncReleaseVersion(tag);
  console.log(`Synchronized release version to ${version}`);
}
