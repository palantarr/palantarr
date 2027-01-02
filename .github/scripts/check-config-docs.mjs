// Every environment variable palantarr reads is documented: each one named
// in a component's code (its tests aside) appears in that component's docs.
// A plugin's own settings (`PALANTARR_<PLUGIN>_*`) are its README's,
// generated from its manifest, so Compose's are only palantarr's own. Every
// server setting documented is one each deployment can set, and one the
// chart sets from a value names that value in its row. palantarr.sh's
// variables are its dev loop page's table, no more and no fewer, and the
// page names each check `verify` runs.
// Run from the repository root (CI does).
import { execSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const config = 'docs/administering/configuration.md';
const devLoop = 'docs/developing/palantarr/dev-loop.md';
// What a script reads that is the shell's or the system's, not its own.
const shellOwn = new Set(['BASH_SOURCE', 'RANDOM', 'TMPDIR']);
const serverTemplate = 'deploy/helm/palantarr/templates/server.yaml';
const components = [
  { code: ['crates/server/src', 'crates/sdk/src', 'crates/store/src', 'desktop/src', 'web/nginx.conf.template'], docs: [config] },
  { code: ['crates/cli/src'], docs: ['docs/operating/cli.md'] },
  { code: ['crates/corpus/src'], docs: ['docs/developing/plugins/rust.md'] },
  { code: ['compose*.yaml'], docs: [config, 'docs/administering/docker.md', 'docs/administering/storage.md'], plugins: true },
];
// The server settings each deployment sets otherwise than from its own
// configuration (Compose's .env, the chart's values), and how.
const otherwise = {
  'compose*.yaml': {
    PORT: "the image's",
    PLUGIN_PORT: "the image's",
    PALANTARR_DATA_DIR: "the image's /data",
    PALANTARR_K8S_INSTALLER: 'Kubernetes only',
    PALANTARR_K8S_NAMESPACE: 'Kubernetes only',
    PALANTARR_K8S_PLUGIN_POD: 'Kubernetes only',
    PALANTARR_K8S_API_URL: 'Kubernetes only',
    PALANTARR_UPDATE_CHECK: "blank turns it off, so Compose can't leave it to its default",
  },
  [serverTemplate]: {
    PALANTARR_DATA_DIR: "the image's /data",
    PALANTARR_PLUGIN_TOKEN_KEY_FILE: "the chart's Secret instead",
    PALANTARR_EXPECTED_PLUGINS: "it starts every plugin it deploys",
    PALANTARR_PLUGIN_TOKEN_DIR: "the bootstrap Job's tokens Secret instead",
    PALANTARR_SECRET_KEY_FILE: "the chart's Secret instead",
    PALANTARR_LOGIN_SECRET: "the bootstrap Job's login Secret, behind a login (palantarr.loginSecretEnv)",
    PALANTARR_K8S_API_URL: "the pod's own",
  },
};

// The template's env entries set from a value, as [env, value path]: the
// value its `value:` names, or else the `with` around it. One from a Secret
// (`valueFrom`), or under an `if` alone, isn't a value's.
export function chartValues(template) {
  const out = [];
  let within = null;
  let env = null;
  const found = (name, value) => {
    const path = value.match(/\.Values\.([A-Za-z0-9_.]+)/)?.[1] ?? within;
    if (path) out.push([name, path]);
  };
  for (const line of template.replace(/\r/g, '').split('\n')) {
    const w = line.match(/\{\{-? *with \.Values\.([A-Za-z0-9_.]+) *\}\}/);
    if (w) within = w[1];
    else if (/\{\{-? *end *\}\}/.test(line)) within = null;
    const inline = line.match(/- \{ *name: ([A-Z0-9_]+), *value: (.*)\}$/);
    const named = line.match(/^ *- name: ([A-Z0-9_]+) *$/);
    if (inline) found(inline[1], inline[2]);
    else if (named) env = named[1];
    else if (env && /^ *value: /.test(line)) found(env, line);
    if (!named && /^ *value(From)?: /.test(line)) env = null;
  }
  return out;
}

// What of `chartValues` the docs don't say: each env's row names its value.
export function undocumentedChartValues(values, doc) {
  const rows = doc.replace(/\r/g, '').split('\n').filter((l) => l.startsWith('| `'));
  return values
    .filter(([name, path]) => !rows.some((r) => r.startsWith(`| \`${name}\` |`) && r.includes(`\`${path}\``)))
    .map(([name, path]) => `${name} is set from the chart's ${path}, not in its row`);
}

const tracked = (paths) => execSync(`git ls-files -- ${paths.join(' ')}`, { encoding: 'utf8' }).split('\n').filter(Boolean);

// A module's own tests, after `#[cfg(test)]`, set what they like.
const untested = (text) => text.replace(/\r/g, '').split(/\n#\[cfg\(test\)\]\nmod \w+/)[0];

function undocumentedReads() {
  const pluginPrefixes = readdirSync('plugins').map((d) => `PALANTARR_${d.replace(/^palantarr-/, '').replace(/-/g, '_').toUpperCase()}_`);
  const out = [];
  for (const { code, docs, plugins } of components) {
    const documented = docs.map((d) => readFileSync(d, 'utf8')).join('\n');
    const read = new Set();
    for (const f of tracked(code)) {
      for (const [, name] of untested(readFileSync(f, 'utf8')).matchAll(/["{]((?:PALANTARR|OTEL)_[A-Z0-9_]+)["}:]/g)) {
        if (!(plugins && pluginPrefixes.some((p) => name.startsWith(p)))) read.add(name);
      }
    }
    for (const name of [...read].sort()) {
      if (!new RegExp(`\\b${name}\\b`).test(documented)) out.push(`${name} is read but not in ${docs.join(' or ')}`);
    }
  }
  return out;
}

function unsettable() {
  const server = readFileSync(config, 'utf8').replace(/\r/g, '').split(/^## /m).find((s) => s.startsWith('Server'));
  const settings = [...server.matchAll(/^\| `([A-Z][A-Z0-9_]+)` \|/gm)].map((m) => m[1]);
  const out = [];
  for (const [where, exempt] of Object.entries(otherwise)) {
    const text = tracked([where]).map((f) => readFileSync(f, 'utf8')).join('\n');
    for (const name of settings) {
      if (!exempt[name] && !new RegExp(`\\b${name}\\b`).test(text)) out.push(`${name} is a documented server setting ${where} can't set`);
    }
  }
  return out;
}

// The variables a shell script takes from its caller: those it reads that
// it never sets itself (an assignment starting a statement, or a command's
// prefix), its comments and the shell's own aside.
export function scriptInputs(script) {
  const code = script.replace(/\r/g, '').split('\n').filter((l) => !/^\s*#/.test(l)).join('\n');
  const read = new Set([...code.matchAll(/\$\{?!?([A-Z][A-Z0-9_]+)/g)].map((m) => m[1]));
  const set = new Set([...code.matchAll(/(?<=(?:^|[;)(]|local|-t|-r|for)\s*(?:[A-Z][A-Z0-9_]*=\S*\s+)*)([A-Z][A-Z0-9_]+)(?:\+?=|\s|$)/gm)].map((m) => m[1]));
  return [...read].filter((n) => !set.has(n) && !shellOwn.has(n)).sort();
}

// Where the dev loop's variables table and the script's inputs differ.
export function unmatchedScriptVariables(inputs, doc) {
  const section = doc.replace(/\r/g, '').split(/^#+ /m).find((s) => s.startsWith('Its variables')) ?? '';
  const documented = new Set(section.split('\n').filter((l) => l.startsWith('| `'))
    .flatMap((l) => [...l.split(' | ')[0].matchAll(/`([A-Z][A-Z0-9_]+)`/g)].map((m) => m[1])));
  return [
    ...inputs.filter((n) => !documented.has(n)).map((n) => `${n} is read by palantarr.sh but not in the dev loop's variables table`),
    ...[...documented].filter((n) => !inputs.includes(n)).sort().map((n) => `${n} is in the dev loop's variables table but not read by palantarr.sh`),
  ];
}

// The checks `verify` runs: the assert_ functions its body calls, in order.
export function verifySteps(script) {
  const body = script.replace(/\r/g, '').split(/^verify\(\) \{$/m)[1]?.split(/^\}$/m)[0] ?? '';
  return [...body.matchAll(/\b(assert_[a-z_]+)\b/g)].map((m) => m[1]);
}

function devLoopProblems() {
  const script = readFileSync('palantarr.sh', 'utf8');
  const doc = readFileSync(devLoop, 'utf8');
  return [
    ...unmatchedScriptVariables(scriptInputs(script), doc),
    ...verifySteps(script).filter((f) => !doc.includes(`\`${f}\``)).map((f) => `verify runs ${f}, not named in ${devLoop}`),
  ];
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const problems = [
    ...undocumentedReads(),
    ...unsettable(),
    ...undocumentedChartValues(chartValues(readFileSync(serverTemplate, 'utf8')), readFileSync(config, 'utf8')),
    ...devLoopProblems(),
  ];
  for (const p of problems) console.error(p);
  if (problems.length) process.exit(1);
  console.log("ok   every environment variable read is documented, and every server setting is Compose's and the chart's, by its value; palantarr.sh's variables and verify's checks are the dev loop's");
}
