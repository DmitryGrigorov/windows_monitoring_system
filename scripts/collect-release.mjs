// Collects the current version into ./release under the same names as the GitHub release assets:
//   MaterialHUD-<version>-setup.exe, MaterialHUD-<version>-x64.msi, MaterialHUD-<version>-portable.exe
// Only the current version is kept: older installers are removed from ./release and from the
// Tauri bundle folders (tauri build never cleans them, so every past version piled up there).
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const target = join(root, "src-tauri", "target", "release");
const out = join(root, "release");
const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;

// Clear the files, not the folder itself: it may be open in Explorer.
// Keep "aida": the user's own AIDA64 copy lives there (docs/AIDA64.md).
mkdirSync(out, { recursive: true });
for (const f of readdirSync(out)) if (f.toLowerCase() !== "aida") rmSync(join(out, f), { recursive: true, force: true });

const bundle = (dir, ext) => {
  const d = join(target, "bundle", dir);
  if (!existsSync(d)) return null;
  let current = null;
  for (const f of readdirSync(d)) {
    if (!f.toLowerCase().endsWith(ext)) continue;
    if (f.includes(`_${version}_`)) current = join(d, f);
    else rmSync(join(d, f), { force: true }); // an installer of an older version
  }
  return current;
};

const files = [
  [bundle("nsis", ".exe"), `MaterialHUD-${version}-setup.exe`],
  [bundle("msi", ".msi"), `MaterialHUD-${version}-x64.msi`],
  [join(target, "material-hud.exe"), `MaterialHUD-${version}-portable.exe`],
];

for (const [src, name] of files) {
  if (!src || !existsSync(src)) {
    console.warn("missing: " + name);
    continue;
  }
  copyFileSync(src, join(out, name));
  console.log("release/" + name);
}
