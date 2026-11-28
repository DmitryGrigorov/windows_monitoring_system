// Copies the built installers and the portable exe into ./release so they are easy to find.
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const target = join(root, "src-tauri", "target", "release");
const out = join(root, "release");

// Clear the files, not the folder itself: it may be open in Explorer.
// Keep "aida": the user's own AIDA64 copy lives there (docs/AIDA64.md).
mkdirSync(out, { recursive: true });
for (const f of readdirSync(out)) if (f.toLowerCase() !== "aida") rmSync(join(out, f), { recursive: true, force: true });

const files = [
  [join(target, "material-hud.exe"), "Material HUD (portable).exe"],
  ...["nsis", "msi"].flatMap((dir) => {
    const d = join(target, "bundle", dir);
    return existsSync(d) ? readdirSync(d).filter((f) => /\.(exe|msi)$/i.test(f)).map((f) => [join(d, f), f]) : [];
  }),
];

for (const [src, name] of files) {
  if (!existsSync(src)) continue;
  copyFileSync(src, join(out, name));
  console.log("release/" + name);
}
