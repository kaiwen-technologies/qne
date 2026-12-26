import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:https";
import { join } from "node:path";
import { temporaryDirectory } from "./app.mjs";

// Git for Windows brings it.
const git = join(process.env.ProgramFiles, "Git");
const openssl = [join(git, "mingw64/bin/openssl.exe"), join(git, "usr/bin/openssl.exe")].find(
  existsSync,
);

/**
 * An HTTPS server on this computer for `hosts`, and the variable that leads a dev-modules build to it
 * for every name, trusting only its authority. Without `answer` it answers `hi`, but never on the
 * path `/hold`.
 */
export async function serveHttps(
  hosts,
  answer = (request, response) => {
    if (request.url !== "/hold") response.end("hi");
  },
) {
  const directory = temporaryDirectory("https");
  const file = (name) => join(directory, name);
  writeFileSync(file("none.cnf"), "[req]\ndistinguished_name=dn\n[dn]\n");
  writeFileSync(file("ca.ext"), "basicConstraints=critical,CA:TRUE\n");
  writeFileSync(file("leaf.ext"), `subjectAltName=${hosts.map((host) => `DNS:${host}`)}\n`);
  const run = (...args) =>
    execFileSync(openssl, args, {
      cwd: directory,
      stdio: "pipe",
      env: { ...process.env, OPENSSL_CONF: file("none.cnf") },
    });
  const key = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes"];
  run("req", "-new", ...key, "-keyout", "ca.key", "-subj", "/CN=Qne test", "-out", "ca.csr");
  run(
    "x509",
    "-req",
    "-in",
    "ca.csr",
    "-signkey",
    "ca.key",
    "-extfile",
    "ca.ext",
    "-out",
    "ca.pem",
  );
  run("x509", "-in", "ca.pem", "-outform", "der", "-out", "ca.der");
  run("req", "-new", ...key, "-keyout", "leaf.key", "-subj", `/CN=${hosts[0]}`, "-out", "leaf.csr");
  const issuer = ["-CA", "ca.pem", "-CAkey", "ca.key", "-set_serial", "2"];
  run("x509", "-req", "-in", "leaf.csr", ...issuer, "-extfile", "leaf.ext", "-out", "leaf.pem");

  const requests = [];
  const options = { key: readFileSync(file("leaf.key")), cert: readFileSync(file("leaf.pem")) };
  const server = createServer(options, async (request, response) => {
    const { method, url: path, headers } = request;
    const seen = { method, path, headers, body: "", closed: false };
    request.socket.on("close", () => {
      seen.closed = true;
    });
    request.on("error", () => {});
    for await (const chunk of request) seen.body += chunk;
    requests.push(seen);
    answer(request, response);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const env = { QNE_DEV_NETWORK: `127.0.0.1:${server.address().port},${file("ca.der")}` };
  return { requests, env };
}
