// What the stack checks take as a healthy Doctor (lib/doctor.sh).
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const LIB = fileURLToPath(new URL("../lib", import.meta.url)).replaceAll("\\", "/");
const check = (id, ok) => ({ id, label: "a", ok, severity: "warning", message: "", resolves: [{ at: "settings", plugin: "manager" }, { at: "store", capability: "a" }] });
const doctor = (health, ...failing) => JSON.stringify({ health, checks: [check("storage", true), ...failing.map((id) => check(id, false))] });
const healthy = (answer, words) => spawnSync("bash", ["-c", `. "${LIB}/doctor.sh"; doctor_healthy "$1" "$2"`, "-", answer, words]).status === 0;

test("a plugin whose provider was left out for want of settings may say what it needs, and no other may", () => {
  const unmet = doctor("amber", "needs:manager");
  assert.ok(!healthy(unmet, "no-demo"));
  assert.ok(healthy(unmet, "no-demo without:manager"));
  assert.ok(!healthy(unmet, "no-demo without:other"));
  assert.ok(!healthy(unmet, "no-demo without:manage"));
  assert.ok(!healthy(doctor("amber", "needs:manager", "plugin:manager"), "no-demo without:manager"));
  assert.ok(!healthy(doctor("red", "needs:manager"), "no-demo without:manager"));
  assert.ok(healthy(doctor("green"), "no-demo without:manager"));
});

test("a stack with everything set up is green, or it isn't healthy", () => {
  assert.ok(healthy(doctor("green"), "no-demo"));
  assert.ok(!healthy(doctor("amber", "plugin-config:any"), "no-demo"));
  assert.ok(healthy(doctor("amber", "plugin-config:any"), "no-demo every-plugin"));
});
