// New versions of Qne on a server on this computer.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { temporaryDirectory } from "./app.mjs";
import { serveHttps } from "./https-server.mjs";
import { Releases } from "./registry.mjs";

/** `served.installer` is what the server sends as the installer, whatever was signed. */
export async function serveUpdates() {
  const host = "updates.invalid";
  const releases = new Releases(temporaryDirectory("releases"));
  const served = { installer: Buffer.alloc(0) };
  const { requests, env } = await serveHttps([host], (request, response) => {
    if (request.url === "/setup.exe") return response.end(served.installer);
    const file = join(releases.directory, request.url.slice(1));
    if (!existsSync(file)) return response.writeHead(404).end();
    response.end(readFileSync(file));
  });
  return {
    releases,
    served,
    requests,
    url: `https://${host}/setup.exe`,
    env: {
      ...env,
      QNE_DEV_UPDATES_URL: `https://${host}/`,
      QNE_DEV_UPDATES_ROOT: releases.root,
    },
  };
}
