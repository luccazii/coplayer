import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { generateUpdaterManifest } from "./generate-updater-manifest.mjs";
import { parseReleaseTag, syncReleaseVersion } from "./sync-release-version.mjs";

test("parseReleaseTag strips leading v and rejects invalid SemVer tags", () => {
  assert.equal(parseReleaseTag("v0.1.4-windows.1"), "0.1.4-windows.1");
  assert.equal(parseReleaseTag("0.2.0"), "0.2.0");
  assert.throws(() => parseReleaseTag("not-a-version"));
  assert.throws(() => parseReleaseTag(""));
});

test("syncReleaseVersion updates package.json, tauri.conf.json, Cargo.toml, and Cargo.lock", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "coplayer-sync-version-"));
  t.after(() => rm(root, { recursive: true, force: true }));

  await mkdir(join(root, "src-tauri"), { recursive: true });
  await writeFile(
    join(root, "package.json"),
    JSON.stringify({ name: "coplayer", version: "0.1.0" }, null, 2),
  );
  await writeFile(
    join(root, "src-tauri/tauri.conf.json"),
    JSON.stringify({ productName: "Coplayer", version: "0.1.0" }, null, 2),
  );
  await writeFile(
    join(root, "src-tauri/Cargo.toml"),
    '[package]\nname = "coplayer"\nversion = "0.1.0"\nedition = "2024"\n',
  );
  await writeFile(
    join(root, "src-tauri/Cargo.lock"),
    '[[package]]\nname = "other"\nversion = "1.0.0"\n\n[[package]]\nname = "coplayer"\nversion = "0.1.0"\n',
  );

  const synced = await syncReleaseVersion("v0.1.4-windows.1", root);
  assert.equal(synced, "0.1.4-windows.1");

  const pkg = JSON.parse(await readFile(join(root, "package.json"), "utf8"));
  assert.equal(pkg.version, "0.1.4-windows.1");

  const conf = JSON.parse(await readFile(join(root, "src-tauri/tauri.conf.json"), "utf8"));
  assert.equal(conf.version, "0.1.4-windows.1");

  const toml = await readFile(join(root, "src-tauri/Cargo.toml"), "utf8");
  assert.match(toml, /version = "0\.1\.4-windows\.1"/);

  const lock = await readFile(join(root, "src-tauri/Cargo.lock"), "utf8");
  assert.match(lock, /name = "coplayer"\nversion = "0\.1\.4-windows\.1"/);
  assert.match(lock, /name = "other"\nversion = "1\.0\.0"/);
});

test("generateUpdaterManifest builds single-platform and all-platform latest.json", async (t) => {
  const root = await mkdtemp(join(tmpdir(), "coplayer-manifest-"));
  t.after(() => rm(root, { recursive: true, force: true }));

  const emptyResult = await generateUpdaterManifest({
    tag: "v0.1.4-windows.1",
    repo: "luccazii/coplayer",
    assetsDir: root,
  });
  assert.equal(emptyResult, null);

  await mkdir(join(root, "coplayer-release-windows"), { recursive: true });
  await writeFile(join(root, "coplayer-release-windows/Coplayer-Windows-x86_64-setup.exe"), "bin");
  await writeFile(
    join(root, "coplayer-release-windows/Coplayer-Windows-x86_64-setup.exe.sig"),
    "WIN_SIG\n",
  );

  const singleOut = join(root, "single.json");
  const single = await generateUpdaterManifest({
    tag: "v0.1.4-windows.1",
    repo: "luccazii/coplayer",
    notes: "Windows hotfix",
    assetsDir: root,
    outputPath: singleOut,
    pubDate: "2026-12-30T12:00:00Z",
  });

  assert.equal(single.version, "0.1.4-windows.1");
  assert.equal(single.notes, "Windows hotfix");
  assert.deepEqual(Object.keys(single.platforms), ["windows-x86_64"]);
  assert.equal(single.platforms["windows-x86_64"].signature, "WIN_SIG");
  assert.equal(
    single.platforms["windows-x86_64"].url,
    "https://github.com/luccazii/coplayer/releases/download/v0.1.4-windows.1/Coplayer-Windows-x86_64-setup.exe",
  );

  await mkdir(join(root, "coplayer-release-linux"), { recursive: true });
  await writeFile(join(root, "coplayer-release-linux/Coplayer-Linux-x86_64.AppImage"), "bin");
  await writeFile(
    join(root, "coplayer-release-linux/Coplayer-Linux-x86_64.AppImage.sig"),
    "LIN_SIG",
  );

  await mkdir(join(root, "coplayer-release-macos"), { recursive: true });
  await writeFile(join(root, "coplayer-release-macos/Coplayer-macOS-ARM64.app.tar.gz"), "bin");
  await writeFile(
    join(root, "coplayer-release-macos/Coplayer-macOS-ARM64.app.tar.gz.sig"),
    "MAC_SIG",
  );

  const allOut = join(root, "latest.json");
  const all = await generateUpdaterManifest({
    tag: "v0.2.0",
    repo: "luccazii/coplayer",
    notes: "Unified release",
    assetsDir: root,
    outputPath: allOut,
    pubDate: "2026-12-30T12:00:00Z",
  });

  assert.deepEqual(Object.keys(all.platforms).sort(), [
    "darwin-aarch64",
    "linux-x86_64",
    "windows-x86_64",
  ]);
  const parsedDisk = JSON.parse(await readFile(allOut, "utf8"));
  assert.deepEqual(parsedDisk, all);
});
