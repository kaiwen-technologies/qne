// A registry for tests: signs a root and catalogs with keys made for this run, and packs modules.
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { crc32 } from "node:zlib";

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

function newKey() {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const raw = publicKey.export({ type: "spki", format: "der" }).subarray(-32);
  const entry = { algorithm: "ed25519", publicKey: raw.toString("base64") };
  return { privateKey, id: sha256(raw), entry };
}

/** A DSSE envelope. */
function envelope(kind, value, key) {
  const type = `application/vnd.qne.${kind}.v1+json`;
  const payload = Buffer.from(JSON.stringify(value));
  const signed = Buffer.concat([
    Buffer.from(`DSSEv1 ${type.length} ${type} ${payload.length} `),
    payload,
  ]);
  const sig = sign(null, signed, key.privateKey).toString("base64");
  const signatures = [{ keyid: key.id, sig }];
  return JSON.stringify({ payloadType: type, payload: payload.toString("base64"), signatures });
}

/** An uncompressed ZIP archive. */
function zip(files) {
  const local = [];
  const central = [];
  let offset = 0;
  for (const [name, content] of Object.entries(files)) {
    const data = Buffer.from(content);
    const shared = Buffer.alloc(26);
    shared.writeUInt16LE(20, 0);
    shared.writeUInt16LE(0x21, 8);
    shared.writeUInt32LE(crc32(data), 10);
    shared.writeUInt32LE(data.length, 14);
    shared.writeUInt32LE(data.length, 18);
    shared.writeUInt16LE(name.length, 22);
    const head = Buffer.concat([Buffer.from("PK\x03\x04"), shared, Buffer.from(name), data]);
    const rest = Buffer.alloc(14);
    rest.writeUInt32LE(offset, 10);
    central.push(Buffer.from("PK\x01\x02\x14\x00"), shared, rest, Buffer.from(name));
    local.push(head);
    offset += head.length;
  }
  const directory = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.write("PK\x05\x06");
  end.writeUInt16LE(Object.keys(files).length, 8);
  end.writeUInt16LE(Object.keys(files).length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...local, directory, end]);
}

const COUNTER = `const button = document.querySelector("#add");
let count = 0;
button.addEventListener("click", () => { button.textContent = String(++count); });`;

export class Registry {
  #root = newKey();
  #catalog = newKey();
  #version = 0;
  #modules = {};
  #rootVersion = 0;

  /** `packages` is the address of the folder with the packages. */
  constructor(directory, packages = "https://downloads.example.invalid/") {
    this.packages = packages;
    this.directory = directory;
    mkdirSync(directory, { recursive: true });
    this.#publishRoot("root.dsse.json");
  }

  /** Replaces the key of the catalog, as after a theft. */
  rotate() {
    this.#catalog = newKey();
    this.#version = 0;
    this.#publishRoot(`${this.#rootVersion + 1}.root.dsse.json`);
  }

  #publishRoot(name) {
    const role = (key) => ({ keyIds: [key.id], threshold: 1 });
    const root = {
      schemaVersion: 1,
      version: ++this.#rootVersion,
      expiresAt: this.#days(30),
      keys: Object.fromEntries([this.#root, this.#catalog].map((key) => [key.id, key.entry])),
      roles: { root: role(this.#root), catalog: role(this.#catalog) },
    };
    writeFileSync(join(this.directory, name), envelope("root", root, this.#root));
  }

  /** Packs a version. `script` replaces the well-behaved one, `manifest` adds to the manifest. */
  add(id, version, { script = COUNTER, manifest: extra = {} } = {}) {
    const manifest = {
      schemaVersion: 1,
      id,
      publisher: "test",
      version,
      nameKey: "module.name",
      icon: "icon.png",
      sdkRange: ">=0.0.0",
      coreRange: ">=0.0.0",
      platforms: ["windows-x64"],
      runtime: { tier: "isolated", entrypoint: "ui/index.html" },
      ...extra,
    };
    const bytes = JSON.stringify(manifest);
    const page = `<!doctype html><title>${version}</title><p id="version">${version}</p>
<button id="add" type="button">0</button><script type="module" src="main.js"></script>`;
    const text = JSON.stringify({ "module.name": `Test ${id.split(".")[1]}` });
    const files = { "manifest.json": bytes, "ui/index.html": page, "ui/main.js": script };
    const archive = zip({ ...files, "locales/en.json": text, "locales/tr.json": text });
    writeFileSync(join(this.directory, `${id}-${version}.wmod`), archive);
    this.#modules[id] ??= [];
    this.#modules[id].push({
      version,
      sha256: sha256(archive),
      size: archive.length,
      url: `${this.packages}${id}-${version}.wmod`,
      manifestSha256: sha256(bytes),
      sdkRange: manifest.sdkRange,
      coreRange: manifest.coreRange,
      platforms: manifest.platforms,
      permissions: manifest.permissions ?? [],
      publishedAt: this.#days(-1),
      sourceRevision: "0".repeat(40),
    });
  }

  /** Signs a newer catalog. `key` replaces the trusted one, to forge it. */
  publish({ revocations = [], forged = false } = {}) {
    const day = this.#days(-1);
    const catalog = {
      schemaVersion: 1,
      version: ++this.#version,
      generatedAt: day,
      expiresAt: this.#days(20),
      publishers: [{ id: "test", displayName: "Test", official: false }],
      modules: Object.entries(this.#modules).map(([id, releases]) => ({
        id,
        publisher: "test",
        category: "tools",
        tags: [],
        firstPublishedAt: day,
        updatedAt: day,
        releases,
      })),
      revocations: revocations.map(([moduleId, versions]) => ({
        moduleId,
        versions,
        reason: "test",
        revokedAt: day,
      })),
    };
    const key = forged ? { ...newKey(), id: this.#catalog.id } : this.#catalog;
    writeFileSync(join(this.directory, "catalog.dsse.json"), envelope("catalog", catalog, key));
  }

  #days(count) {
    return new Date(Date.now() + count * 86_400_000).toISOString();
  }
}
