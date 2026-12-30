import { access, readFile, writeFile } from "node:fs/promises";
import { constants } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseReleaseTag } from "./sync-release-version.mjs";

const PLATFORM_SPECS = [
  {
    dir: "coplayer-release-windows",
    target: "windows-x86_64",
    asset: "Coplayer-Windows-x86_64-setup.exe",
  },
  {
    dir: "coplayer-release-linux",
    target: "linux-x86_64",
    asset: "Coplayer-Linux-x86_64.AppImage",
  },
  {
    dir: "coplayer-release-macos",
    target: "darwin-aarch64",
    asset: "Coplayer-macOS-ARM64.app.tar.gz",
  },
];

async function fileExists(path) {
  try {
    await access(path, constants.R_OK);

    return true;
  } catch {
    return false;
  }
}

export async function generateUpdaterManifest({
  tag,
  repo,
  notes = "",
  assetsDir = "release-assets",
  outputPath = join(assetsDir, "latest.json"),
  pubDate = new Date().toISOString(),
}) {
  const version = parseReleaseTag(tag);
  if (typeof repo !== "string" || !repo.includes("/")) {
    throw new Error("GitHub repository (owner/name) is required.");
  }

  const platforms = {};
  const resolvedAssetsDir = resolve(assetsDir);

  for (const spec of PLATFORM_SPECS) {
    const dir = join(resolvedAssetsDir, spec.dir);
    const assetPath = join(dir, spec.asset);
    const sigPath = `${assetPath}.sig`;

    if (!(await fileExists(assetPath)) || !(await fileExists(sigPath))) {
      continue;
    }

    const signature = (await readFile(sigPath, "utf8")).trim();
    if (!signature) {
      throw new Error(`Empty updater signature file: ${sigPath}`);
    }

    platforms[spec.target] = {
      signature,
      url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(spec.asset)}`,
    };
  }

  if (Object.keys(platforms).length === 0) {
    return null;
  }

  const manifest = {
    version,
    notes,
    pub_date: pubDate,
    platforms,
  };

  await writeFile(resolve(outputPath), `${JSON.stringify(manifest, null, 2)}\n`, "utf8");

  return manifest;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const tag = process.env.RELEASE_TAG ?? process.argv[2];
  const repo = process.env.GH_REPO ?? process.argv[3];
  const notes = process.env.RELEASE_NOTES ?? "";
  const assetsDir = process.env.RELEASE_ASSETS_DIR ?? "release-assets";
  const outputPath = process.env.UPDATER_MANIFEST_PATH ?? join(assetsDir, "latest.json");

  const manifest = await generateUpdaterManifest({
    tag,
    repo,
    notes,
    assetsDir,
    outputPath,
  });

  if (manifest) {
    console.log(
      `Generated updater manifest at ${outputPath} for ${Object.keys(manifest.platforms).join(", ")}`,
    );
  } else {
    console.log("No signed updater artifacts found; skipping latest.json generation.");
  }
}
