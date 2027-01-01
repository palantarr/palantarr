// The installed app's journeys' run.sh: E2E_PORT is this machine's port for the way
// to the server, the device's own staying localhost:8080. docker, adb and
// uname are stand-ins, the first two saying what they were asked. And its
// way to adb (adb.mjs), which outlasts connections never answered.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { Adb } from "../../../tests/e2e/app/adb.mjs";

const SCRIPT = fileURLToPath(new URL("../../../tests/e2e/app/run.sh", import.meta.url));

/** run.sh on the system `on`, with a server given, so no stack is started. */
function run(on, port, more = {}) {
  const dir = mkdtempSync(join(tmpdir(), "android-e2e-"));
  const says = (name, script) => writeFileSync(join(dir, name), `#!/usr/bin/env bash\n${script}\n`, { mode: 0o755 });
  for (const name of ["docker", "adb"]) says(name, `printf "${name} %s\\n" "$*" >> "$SAID"`);
  says("uname", `echo ${on}`);
  const env = { ...process.env, E2E_OPEN_SERVER: "127.0.0.1:9", ...more };
  delete env.E2E_PORT;
  delete env.ADB;
  if (port) env.E2E_PORT = port;
  const { status, stderr } = spawnSync("bash", ["-c", 'export PATH="$PWD:$PATH" SAID="$PWD/said"; bash "$1"; rc=$?; cat said >&2; exit $rc', "bash", SCRIPT], { cwd: dir, env, encoding: "utf8" });
  return { status, said: stderr };
}

test("the way to the server is port 8080, on this machine too", () => {
  const { status, said } = run("Darwin");
  assert.equal(status, 0, said);
  assert.match(said, /adb -e reverse tcp:8080 tcp:8080/);
  assert.match(said, /-p 127\.0\.0\.1:8080:8080/);
});

test("E2E_PORT: another on this machine, the device's still 8080", () => {
  const { status, said } = run("Darwin", "18080");
  assert.equal(status, 0, said);
  assert.match(said, /adb -e reverse tcp:8080 tcp:18080/);
  assert.match(said, /-p 127\.0\.0\.1:18080:8080/);
  assert.match(said, /adb -e reverse --remove tcp:8080/);
});

test("on Linux, where the tests share this machine's ports, it's refused", () => {
  const { status, said } = run("Linux", "18080");
  assert.notEqual(status, 0);
  assert.match(said, /E2E_PORT/);
  assert.doesNotMatch(said, /docker run/);
  assert.equal(run("Linux").status, 0);
});

test("the Windows app is on this machine: its port isn't another, and it is there to start", () => {
  const windows = { E2E_DEVICE: "windows" };
  const elsewhere = run("MINGW64_NT", "18080", windows);
  assert.notEqual(elsewhere.status, 0);
  assert.match(elsewhere.said, /E2E_PORT/);
  const none = run("MINGW64_NT", null, { ...windows, E2E_APP: "none.exe" });
  assert.notEqual(none.status, 0);
  assert.match(none.said, /E2E_APP/);
  // Any file will do: it's started by the journeys, which don't run here.
  const { status, said } = run("MINGW64_NT", null, { ...windows, E2E_APP: SCRIPT });
  assert.equal(status, 0, said);
  assert.match(said, /docker run .*E2E_WINDOWS_HOST=host\.docker\.internal:\d+ /);
  assert.doesNotMatch(said, /adb /);
});

/** What a server that leaves its first `left` connections unanswered, closed
 *  or (`silent`) open, says through the way to adb: each request it's sent. */
async function through(left, silent) {
  const adb = net.createServer((s) => {
    s.on("error", () => {});
    s.once("data", (d) => {
      if (left-- > 0) return silent || s.destroy();
      s.write(`said ${d}`);
      s.on("data", (more) => s.end(`, said ${more}`));
    });
  });
  await new Promise((resolve) => { adb.listen(0, "127.0.0.1", resolve); });
  const way = new Adb("127.0.0.1", adb.address().port);
  const client = net.connect(await way.open(), "127.0.0.1");
  client.write("one");
  let all = "";
  client.on("data", (d) => { if (!all) client.write("two"); all += d; });
  await new Promise((resolve) => { client.on("close", resolve); });
  await way.close();
  adb.close();
  return all;
}

test("adb's answer gets through, and what follows it once", async () => {
  assert.equal(await through(0), "said one, said two");
  assert.equal(await through(3), "said one, said two", "its first connections closed");
  assert.equal(await through(2, true), "said one, said two", "its first connections left open");
});
