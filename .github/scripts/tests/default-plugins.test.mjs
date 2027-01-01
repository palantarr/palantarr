// A release's first start installs each default plugin from its pinned
// index, signature-checked, and registers it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { defaultsProblems } from "../default-plugins.mjs";

const d = (c) => `sha256:${c.repeat(64)}`;
const ids = ["library", "calendar"];
const hosted = (id, c) => ({ id, version: "1.2.0", source: `ghcr.io/o/plugin-${id}-wasm@${d(c)}`, sha256: d("f"), managed_by: "ui" });
const registered = (id, c) => ({
  id,
  name: id,
  trust: { signed: true, issuer: "https://issuer.example", identity: "https://repo.example/ci", digest: d(c), trusted_signer: true },
});
const doctorLine = (ok, message) =>
  JSON.stringify({ id: "default-plugins", label: "Default plugins", ok, severity: "warning", message });
const doctor = (ok = true, message = "2 installed") =>
  [JSON.stringify({ id: "server", label: "Server", ok: true, message: "" }), doctorLine(ok, message), '{"health":"green"}'].join("\n");
const host = { enabled: true, mode: "wasm", plugins: [hosted("library", "a"), hosted("calendar", "b")] };
const plugins = [registered("library", "a"), registered("calendar", "b")];

test("every default installed from the pinned index, verified and registered, passes", () => {
  assert.deepEqual(defaultsProblems("library,calendar@1.2.0", plugins, host, doctor()), []);
});

test("an index naming a missing digest fails: not installed, not registered, the Doctor's reason given", () => {
  const why = "calendar (manifest unknown: ghcr.io/o/plugin-calendar-wasm@sha256:ccc…)";
  const problems = defaultsProblems(
    ids.join(","),
    [registered("library", "a")],
    { ...host, plugins: [hosted("library", "a")] },
    doctor(false, `Not installed yet, tried again every minute: ${why}`),
  );
  assert.deepEqual(problems, [
    `the Doctor's default plugins: Not installed yet, tried again every minute: ${why}`,
    "calendar: not installed",
    "calendar: not registered",
  ]);
});

test("an unsigned default, or one by a signer not trusted, fails", () => {
  const unsigned = { ...registered("library", "a"), trust: { signed: false, trusted_signer: false } };
  const untrusted = { ...registered("calendar", "b"), trust: { ...registered("calendar", "b").trust, trusted_signer: false } };
  assert.deepEqual(defaultsProblems(ids.join(","), [unsigned, untrusted], host, doctor()), [
    "library: its signature wasn't verified",
    "calendar: signed by https://repo.example/ci, not a trusted signer",
  ]);
});

test("a default not from a pinned index, or verified at another digest, fails", () => {
  const loose = { ...host, plugins: [{ ...hosted("library", "a"), source: "ghcr.io/o/plugin-library-wasm:main" }, hosted("calendar", "e")] };
  const problems = defaultsProblems(ids.join(","), plugins, loose, doctor());
  assert.equal(problems.length, 2);
  assert.match(problems[0], /^library: not from a pinned index/);
  assert.match(problems[1], /^calendar: verified sha256:b{64}, not the index's/);
});

test("no defaults, or a Doctor without their check, fails", () => {
  assert.deepEqual(defaultsProblems("", plugins, host, doctor()), ["the stack has no default plugins"]);
  assert.deepEqual(defaultsProblems("library", plugins, host, '{"health":"green"}'), ["the Doctor has no default-plugins check"]);
});
