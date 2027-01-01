// Each server setting the chart takes from a value is documented with it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { chartValues, scriptInputs, undocumentedChartValues, unmatchedScriptVariables, verifySteps } from "../check-config-docs.mjs";

const template = `
          env:
            - { name: PORT, value: "8080" }
            {{- with .Values.server.admins }}
            - name: PALANTARR_ADMINS
              value: {{ join "," . | quote }}
            {{- end }}
            - name: PALANTARR_SECRET_KEY
              valueFrom:
                secretKeyRef:
                  name: {{ .Values.server.secretKey.existingSecret | default $name }}
            - name: PALANTARR_ALLOWED
              value: {{ join "," (.Values.server.allowed | default (list "x")) | quote }}
            {{- if .Values.server.installer.enabled }}
            - { name: PALANTARR_INSTALLER, value: "true" }
            {{- end }}
`;

test("an env's value is its with's, or the one its value names; a Secret's is none", () => {
  assert.deepEqual(chartValues(template), [
    ["PALANTARR_ADMINS", "server.admins"],
    ["PALANTARR_ALLOWED", "server.allowed"],
  ]);
});

test("a setting is documented with its value in its own row", () => {
  const doc = [
    "| Variable | Default | Chart value | Purpose |",
    "| `PALANTARR_ADMINS` | *(unset)* | `server.admins` | Admins. |",
    "| `PALANTARR_ALLOWED` | *(unset)* | | Hosts; see `server.allowed`. |",
  ].join("\n");
  assert.deepEqual(undocumentedChartValues(chartValues(template), doc), []);
});

test("a value missing from its row, or a row missing, is named", () => {
  const doc = "| `PALANTARR_ADMINS` | *(unset)* | | Admins. |\n`server.admins` elsewhere";
  assert.deepEqual(undocumentedChartValues(chartValues(template), doc), [
    "PALANTARR_ADMINS is set from the chart's server.admins, not in its row",
    "PALANTARR_ALLOWED is set from the chart's server.allowed, not in its row",
  ]);
});

const script = `
# FROM_A_COMMENT=x \${NOT_READ}
HERE="\${TOOL_HOME:-$(cd "$(dirname "\${BASH_SOURCE[0]}")" && pwd)}"
PROFILE="\${TOOL_PROFILE:-dev}"
case "$1" in a) KIND=one ;; esac
for ITEM in "$KIND"; do echo "$ITEM"; done
  TOOL_LOCKED="$PROFILE" TOOL_COMMIT="x" bash "$HERE/x.sh"
  [ "\${TOOL_ACCEPT:-}" = yes ] || die "run with TOOL_ACCEPT=yes"
  docker build --build-arg TOOL_ACCEPT=yes . "$TMPDIR" "\${TOOL_LOCKED:-}" "\${TOOL_COMMIT:-}"
verify() {
  deploy
  assert_stack persist || rc=1
  if x; then
    assert_login || rc=1
  fi
}
assert_unused() { :; }
`;

test("a script's inputs: what it reads and never sets, but the shell's and comments", () => {
  assert.deepEqual(scriptInputs(script), ["TOOL_ACCEPT", "TOOL_HOME", "TOOL_PROFILE"]);
});

test("the variables table holds exactly the script's inputs", () => {
  const doc = [
    "### Its variables",
    "",
    "| Variable | Default | |",
    "|---|---|---|",
    "| `TOOL_PROFILE`, `TOOL_GONE` | `dev` | The profile |",
    "| `TOOL_HOME` | | The checkout |",
    "",
    "## Next",
    "| `TOOL_ACCEPT` | | elsewhere |",
  ].join("\n");
  assert.deepEqual(unmatchedScriptVariables(scriptInputs(script), doc), [
    "TOOL_ACCEPT is read by palantarr.sh but not in the dev loop's variables table",
    "TOOL_GONE is in the dev loop's variables table but not read by palantarr.sh",
  ]);
});

test("verify's steps are the assert_ functions it calls", () => {
  assert.deepEqual(verifySteps(script), ["assert_stack", "assert_login"]);
});
