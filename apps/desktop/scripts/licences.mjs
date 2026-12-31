// The licences of the software of others that Qne contains, for the page that shows them. The build
// fails on a licence that nobody has looked at, or if a text is missing.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const DESKTOP = fileURLToPath(new URL("..", import.meta.url));
/** They allow use in a program of any licence. Whoever changes MPL-2.0 files has to share those. */
const KNOWN = new Set([
  "0BSD",
  "Apache-2.0",
  "BSD-3-Clause",
  "CC0-1.0",
  "CDLA-Permissive-2.0",
  "ISC",
  "MIT",
  "MIT-0",
  "MPL-2.0",
  "OFL-1.1",
  "Unicode-3.0",
  "Unlicense",
  "WTFPL",
  "Zlib",
  "blessing",
]);
/** Compiled into Qne by the build script of another package, which cargo does not count as part. */
const NATIVE = { "sqlcipher-src": ["sqlcipher"], "openssl-src": ["openssl"] };
/** Of packages that come without their text, from their repositories. */
const TEXTS = { "https://github.com/wravery/webview2-rs": "webview2-rs.txt" };

const isText = (name) => /^(licen[cs]e|copying|notice|copyright|unlicense)/i.test(name);

function textsIn(folder) {
  return readdirSync(folder)
    .filter((name) => isText(name) && statSync(join(folder, name)).isFile())
    .sort()
    .map((name) => readFileSync(join(folder, name), "utf8").replaceAll("\r\n", "\n").trim());
}

function rust() {
  const args = ["metadata", "--locked", "--format-version", "1"];
  args.push("--filter-platform", "x86_64-pc-windows-msvc", "--features", "custom-protocol");
  const cwd = join(DESKTOP, "src-tauri");
  const { packages, resolve } = JSON.parse(
    execFileSync("cargo", args, { cwd, encoding: "utf8", maxBuffer: 2 ** 28 }),
  );
  const byId = new Map(packages.map((one) => [one.id, one]));
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]));
  const found = new Set();
  const follow = (id) => {
    if (found.has(id)) return;
    found.add(id);
    for (const { pkg, dep_kinds } of nodes.get(id).deps) {
      const { name, targets } = byId.get(pkg);
      // Macros and build scripts run while Qne is built and are not in it.
      const inside =
        dep_kinds.some(({ kind }) => kind === null) &&
        !targets.some(({ kind }) => kind.includes("proc-macro"));
      if (inside || name in NATIVE) follow(pkg);
    }
  };
  follow(packages.find(({ name }) => name === "qne-desktop").id);
  // Without a source it is Qne itself, and Qore is by the same people.
  const others = [...found]
    .map((id) => byId.get(id))
    .filter(({ source }) => source && !source.includes("github.com/kaiwen-technologies/"));
  const all = others.map(({ name, version, license, repository, manifest_path }) => {
    const folder = dirname(manifest_path);
    const texts = [folder, ...(NATIVE[name] ?? []).map((part) => join(folder, part))].flatMap(
      textsIn,
    );
    return { name, version, license, repository, texts };
  });
  const standard = (start) =>
    all.flatMap(({ texts }) => texts).find((text) => text.trimStart().startsWith(start));
  const apache = standard("Apache License");
  const mozilla = standard("Mozilla Public License Version 2.0");
  const own = (file) => readFileSync(join(DESKTOP, "licences", file), "utf8").trim();
  for (const one of all) {
    if (one.texts.length) continue;
    const sibling = all.find(
      (a) => a.texts.length && a.repository === one.repository && a.license === one.license,
    );
    const file = TEXTS[one.repository];
    if (file) one.texts = [own(file)];
    else if (sibling) one.texts = sibling.texts;
    else if (/Apache-2\.0/.test(one.license) && !/ AND /.test(one.license)) one.texts = [apache];
    else if (one.license === "MPL-2.0") one.texts = [mozilla];
  }
  // Its loader is a finished library inside the package webview2-com-sys.
  const { version } = all.find(({ name }) => name === "webview2-com-sys");
  all.push({
    name: "Microsoft WebView2 SDK",
    version: `in webview2-com-sys ${version}`,
    license: "BSD-3-Clause",
    repository: "https://www.nuget.org/packages/Microsoft.Web.WebView2",
    texts: [own("webview2-sdk.txt")],
  });
  all.push({
    name: "Rust standard library",
    version: execFileSync("rustc", ["--version"], { cwd, encoding: "utf8" }).split(" ")[1],
    license: "MIT OR Apache-2.0",
    repository: "https://github.com/rust-lang/rust",
    texts: [apache],
  });
  return all;
}

function web() {
  const read = (folder) => JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
  const found = new Map();
  const follow = (name, from) => {
    let at = realpathSync(from);
    while (!existsSync(join(at, "node_modules", name, "package.json"))) {
      if (dirname(at) === at) throw new Error(`${name} is not installed`);
      at = dirname(at);
    }
    const folder = realpathSync(join(at, "node_modules", name));
    if (found.has(folder)) return;
    const { version, license, repository, dependencies = {} } = read(folder);
    const url = typeof repository === "string" ? repository : repository?.url;
    found.set(folder, { name, version, license, repository: url, texts: textsIn(folder) });
    for (const other of Object.keys(dependencies)) follow(other, folder);
  };
  for (const name of Object.keys(read(DESKTOP).dependencies)) follow(name, DESKTOP);
  // Its base styles are in the style sheet.
  follow("tailwindcss", DESKTOP);
  return [...found.values()];
}

/** Each text once, because many packages have the same. */
export function licences() {
  const texts = [];
  const all = [...rust(), ...web()].map(({ name, version, license, repository, texts: own }) => {
    const names = license?.match(/[A-Za-z0-9][\w.-]*/g)?.filter((word) => !/^(AND|OR)$/.test(word));
    const unknown = names?.filter((word) => !KNOWN.has(word));
    if (!names || unknown.length) throw new Error(`look at the licence of ${name}: ${license}`);
    if (!own.length || own.some((text) => !text)) throw new Error(`no licence text for ${name}`);
    const numbers = own.map((text) => {
      if (!texts.includes(text)) texts.push(text);
      return texts.indexOf(text);
    });
    return {
      name,
      version,
      license,
      source: repository?.replace(/^git\+/, "") ?? null,
      texts: numbers,
    };
  });
  all.sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version));
  return { packages: all, texts };
}
