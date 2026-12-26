// Build-time verification; the shipped application has no Node dependency.
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";
import { access, open, readFile, readdir } from "node:fs/promises";
import { constants } from "node:fs";
import { execFileSync } from "node:child_process";
import { join, resolve } from "node:path";
import { runtimeManifest } from "./runtime-manifest.mjs";

if (process.platform !== "win32" || process.arch !== "x64") {
  throw new Error("Verifique o instalador Windows dentro do build Windows x86_64.");
}

const manifest = runtimeManifest();
const windowsConfig = JSON.parse(
  await readFile(new URL("../src-tauri/tauri.windows.conf.json", import.meta.url), "utf8"),
);
if (windowsConfig?.bundle?.resources?.["runtime/codex.exe"] !== "runtime/codex.exe") {
  throw new Error("tauri.windows.conf.json não mapeia runtime/codex.exe.");
}

async function verifyPeX64(path) {
  await access(path, constants.R_OK);
  const file = await open(path, "r");
  try {
    const dosHeader = Buffer.alloc(64);
    await file.read(dosHeader, 0, dosHeader.length, 0);
    if (dosHeader.subarray(0, 2).toString("ascii") !== "MZ") {
      throw new Error(`Executável sem cabeçalho MZ/PE: ${path}`);
    }

    const peOffset = dosHeader.readUInt32LE(60);
    const peHeader = Buffer.alloc(6);
    await file.read(peHeader, 0, peHeader.length, peOffset);
    if (peHeader.subarray(0, 4).toString("ascii") !== "PE\0\0" || peHeader.readUInt16LE(4) !== 0x8664) {
      throw new Error(`Executável não é PE x86_64: ${path}`);
    }
  } finally {
    await file.close();
  }
}

const nsisDir = resolve("src-tauri/target/release/bundle/nsis");
const installers = (await readdir(nsisDir)).filter((name) => name.toLowerCase().endsWith(".exe"));
if (installers.length !== 1) {
  throw new Error(`Esperado exatamente um instalador NSIS em ${nsisDir}, encontrados: ${installers.length}.`);
}

await access(join(nsisDir, installers[0]), constants.R_OK);

const appBinary = resolve("src-tauri/target/release/coplayer.exe");
await verifyPeX64(appBinary);

const runtimeBinary = resolve("src-tauri/runtime/codex.exe");
await verifyPeX64(runtimeBinary);

const hash = createHash("sha256");
for await (const chunk of createReadStream(runtimeBinary)) hash.update(chunk);
const actualHash = hash.digest("hex");
if (actualHash !== manifest.executableSha256) {
  throw new Error(`Hash do runtime Windows diverge do manifesto: ${actualHash}.`);
}

const version = execFileSync(runtimeBinary, ["--version"], { encoding: "utf8", timeout: 15_000 }).trim();
if (version !== `codex-cli ${manifest.version}`) {
  throw new Error(`Versão inesperada do runtime Windows: ${version}`);
}

console.log(
  `Pacote Windows verificado: instalador NSIS (${installers[0]}), PE x86_64, runtime ${manifest.version} íntegro e executável. Não comprova interface, assinatura, captura ou overlay no dispositivo.`,
);
