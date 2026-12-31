// Puts each module of Qne together in a folder of its own: `node build.mjs <new folder>`.
// Its content is what a package holds. Nothing is signed or published here.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = fileURLToPath(new URL(".", import.meta.url));
const FONTS = ["funnel-sans", "funnel-display"];

export function build(target) {
  // A file of an earlier run would end up in the package.
  if (existsSync(target)) throw new Error(`${target} exists already`);
  const { resolve } = createRequire(import.meta.url);
  const modules = readdirSync(HERE).filter((name) => existsSync(join(HERE, name, "manifest.json")));
  return modules.map((name) => {
    const { id } = JSON.parse(readFileSync(join(HERE, name, "manifest.json"), "utf8"));
    const folder = join(target, id);
    mkdirSync(folder, { recursive: true });
    cpSync(join(HERE, "shared"), folder, { recursive: true });
    cpSync(join(HERE, name), folder, { recursive: true });
    for (const font of FONTS) {
      const from = join(resolve(`@fontsource-variable/${font}/package.json`), "..");
      for (const part of ["latin", "latin-ext"]) {
        const file = `${font}-${part}-wght-normal.woff2`;
        cpSync(join(from, "files", file), join(folder, "ui", "fonts", file));
      }
      cpSync(join(from, "LICENSE"), join(folder, "ui", "fonts", `${font}-license.txt`));
    }
    return { id, folder };
  });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [target] = process.argv.slice(2);
  if (!target) throw new Error("usage: node build.mjs <new folder>");
  for (const { folder } of build(target)) console.log(folder);
}
