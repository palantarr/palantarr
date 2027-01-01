// What the documentation's examples are held to. The pages are ones palantarr
// had, each with an example nobody could follow; helm and docker compose are
// stood in for (the charts job runs the check with the real ones).
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { cliCommands, devCommands, examine } from '../check-doc-examples.mjs';
import { blocks, fits, shell } from '../lib/examples.mjs';

const block = (lang, ...lines) => ['```' + lang, ...lines, '```', ''].join('\n');
const COMPOSE_PAGE = 'docs/administering/docker.md';

const repo = {
  tracked: new Set(['compose.yaml', '.env.example', 'plugins/reports/values.yaml']),
  packages: {
    'palantarr-server': { dir: 'crates/server', toml: '[features]\nplugin-host = []\n' },
    'palantarr-plugin-reports': { dir: 'plugins/reports', toml: '' },
  },
  settings: new Set(['PALANTARR_TAG', 'PALANTARR_DEFAULT_PLUGINS', 'COMPOSE_PROFILES', 'PALANTARR_DATA_DIR', 'PALANTARR_SECRET_KEY_FILE',
    'PALANTARR_PLUGIN_TOKEN', 'PALANTARR_PLUGIN_TOKEN_KEY_FILE', 'PALANTARR_SERVER_URL']),
  plugins: new Set(['reports']),
  has: (p) => p === '.env.example',
  targets: new Set(['server', 'web']),
  dev: devCommands('#!/bin/sh\n#   ./palantarr.sh build [target..] images\n#   ./palantarr.sh verify [--media]\n#                                   (--media starts from none)\n#   ./palantarr.sh gone  removed\n\ncase "${1:-}" in\n  build) ;;\n  verify) ;;\nesac\n'),
  jobs: new Set(['web']),
  cli: { global: ['--server', '--json'], commands: { library: ['--wanted'], app: ['--data'] } },
  server: new Set(['backup', 'plugin-token']),
  schema: { Download: { type: 'object', required: ['id'], properties: { id: { type: 'string' }, status: { type: 'string' } } } },
};
const defaults = {
  palantarr: { server: { admins: [], env: {} }, auth: { enabled: false } },
  'palantarr-plugin': { serverUrl: '', pluginToken: { existingSecret: '', key: 'plugin-token', value: '' } },
};
// Compose wants its tag; the chart, behind a login, an admin.
const run = {
  file: (name, text) => text,
  compose: (args, env) => (env.PALANTARR_TAG ? { out: args.at(-1) === '--profiles' ? 'defaults\n' : 'server\nweb\n' } : { failed: 'set PALANTARR_TAG in .env' }),
  helm: (args) => (args.some((a) => /"enabled":true|auth.enabled=true/.test(a)) && !args.some((a) => /admins/.test(a)) ? { failed: "server.admins: name at least one admin's email" } : {}),
};
const said = (markdown, { page = 'docs/page.md', docs = [] } = {}) =>
  examine(page, markdown, { repo, run, docs, defaults, templates: { palantarr: '', 'palantarr-plugin': '' } }).problems.map((p) => p.said);

test('a Compose command has only what the page set before it', () => {
  const up = block('sh', './palantarr.sh build server web', 'docker compose up -d');
  const env = block('sh', 'cp .env.example .env');
  const early = block('dotenv', 'PALANTARR_DEFAULT_PLUGINS=', 'COMPOSE_PROFILES=defaults') + up + env;
  assert.deepEqual(said(early, { page: COMPOSE_PAGE }), ['docker compose up: set PALANTARR_TAG in .env']);
  assert.deepEqual(said(env + up, { page: COMPOSE_PAGE }), []);
  // Another page starts from the Compose page's setup when it says so.
  assert.deepEqual(said(up), ['docker compose up: set PALANTARR_TAG in .env']);
  assert.deepEqual(said(`Add to [Compose](docker.md):\n\n${up}`), []);
  assert.deepEqual(said(`[Compose](docker.md)\n${block('sh', 'COMPOSE_PROFILES=gone docker compose up')}`), ['no profile gone in compose.yaml']);
});

test('an Argo CD Application renders, with values the chart has', () => {
  const app = (valuesObject, chart = 'palantarr') => [[{
    kind: 'Application', metadata: { name: chart },
    spec: { source: { repoURL: 'ghcr.io/palantarr/charts', chart, helm: { valuesObject } }, destination: { namespace: 'palantarr' } },
  }]];
  const page = block('yaml', 'kind: Application');
  assert.deepEqual(said(page, { docs: app({ auth: { enabled: true } }) }), ["palantarr doesn't render: server.admins: name at least one admin's email"]);
  assert.deepEqual(said(page, { docs: app({ auth: { enabled: true }, server: { admins: ['you@example.com'] } }) }), []);
  assert.deepEqual(said(page, { docs: app({ auth: { enable: true } }) }), ['the palantarr chart has no auth.enable']);
});

test('a plugin is installed with its token, in a namespace, from files there are', () => {
  const install = (...more) => block('sh', 'helm install x oci://ghcr.io/palantarr/charts/palantarr-plugin \\', `  --set serverUrl=http://palantarr-server:8081 ${more.join(' ')}`);
  assert.deepEqual(said(install('-f plugins/reports/values.yaml')), [
    'helm install x names no namespace (-n)',
    'palantarr-plugin gives the plugin no token, so the server refuses it: pluginToken.existingSecret or pluginToken.value',
  ]);
  const token = '-n palantarr --set pluginToken.existingSecret=tokens --set pluginToken.key=reports';
  assert.deepEqual(said(install(token)), []);
  assert.deepEqual(said(install(token, '-f plugins/gone/values.yaml')), ['no plugins/gone/values.yaml']);
  assert.deepEqual(said(install(token, '--set pluginTokens.key=x')), ['the palantarr-plugin chart has no pluginTokens.key']);
});

test('what runs without a container has what it needs to start', () => {
  assert.deepEqual(said(block('sh', 'PALANTARR_DATA_DIR=./data cargo run -p palantarr-server --features plugin-host')), [
    "palantarr-server, with a data directory, won't start: nothing sets PALANTARR_SECRET_KEY or PALANTARR_SECRET_KEY_FILE",
    "palantarr-server, with a data directory, won't start: nothing sets PALANTARR_PLUGIN_TOKEN_KEY or PALANTARR_PLUGIN_TOKEN_KEY_FILE",
  ]);
  const plugin = 'PALANTARR_SERVER_URL=http://localhost:8081 cargo run -p palantarr-plugin-reports';
  assert.deepEqual(said(block('sh', plugin)), ["palantarr-plugin-reports won't start: nothing sets PALANTARR_PLUGIN_TOKEN or PALANTARR_PLUGIN_TOKEN_FILE"]);
  assert.deepEqual(said(block('sh', 'export PALANTARR_PLUGIN_TOKEN_KEY_FILE=k',
    'export PALANTARR_PLUGIN_TOKEN="$(cargo run -p palantarr-server -- plugin-token reports)"', plugin)), []);
});

test('commands, flags, settings and names are ones there are', () => {
  const sh = (line) => said(block('sh', line));
  assert.deepEqual(sh('./palantarr.sh gone'), ['palantarr.sh has no gone']);
  assert.deepEqual(sh('./palantarr.sh verify --fast'), ['palantarr.sh verify has no --fast']);
  assert.deepEqual(sh('./palantarr.sh verify [--media]   # a usage'), []);
  assert.deepEqual(sh('./palantarr.sh build plugin-gone'), ['palantarr.sh build: no target plugin-gone']);
  assert.deepEqual(sh('palantarr --server https://x library --want'), ['palantarr library has no --want']);
  assert.deepEqual(sh('kubectl -n p exec deploy/x -- palantarr-server dump -'), ['palantarr-server has no dump']);
  assert.deepEqual(sh('cargo run -p palantarr-server --features gone'), ['palantarr-server has no feature gone']);
  assert.deepEqual(sh('PALANTARR_TAGS=x ./palantarr.sh build'), ['PALANTARR_TAGS: nothing reads it']);
  assert.deepEqual(said(block('dotenv', '# PALANTARR_DEFAULT_PLUGINS=reports,gone')), ['no plugin gone']);
  assert.deepEqual(said(block('json', '{ "id": "1", "raw_state": "x" }')), ['no type of the contract: nearest Download, which has no raw_state']);
});

test("what can't be checked says so, and nothing is passed over in silence", () => {
  assert.deepEqual(said(block('xml', '<a/>')), ['nothing here checks xml: mark the block unchecked']);
  assert.deepEqual(said(block('', 'x')), ['a block with no language']);
  assert.match(said(block('sh', 'sometool --now'))[0], /^sometool: not palantarr's/);
  assert.deepEqual(said(block('sh unchecked: its own', 'sometool --now')), []);
  assert.equal(blocks(block('sh unchecked: its own', 'x'))[0].unchecked, 'its own');
  // A marker with no reason isn't one.
  assert.equal(blocks(block('sh unchecked:', 'x'))[0].unchecked, null);
});

test('a shell example is read as a shell reads it', () => {
  const ran = [];
  const vars = { ns: 'media' };
  shell(`A=1 one -n "$ns" 'b c' \\\n  d # said\n[ -f x ] || two "$(three | four)" > out <new version>`, vars, (c) => ran.push(c));
  assert.deepEqual(ran, [
    { env: { A: '1' }, words: ['one', '-n', 'media', 'b c', 'd'] },
    { env: {}, words: ['[', '-f', 'x', ']'] },
    { env: {}, words: ['three'] },
    { env: {}, words: ['four'] },
    { env: {}, words: ['two', '…', '…'] },
  ]);
  assert.equal(blocks('1. Do:\n   ```sh\n   a\n     b\n   ```\n')[0].text, 'a\n  b');
});

test("a payload fits a type by its keys, their kinds and what's required", () => {
  const defs = { A: { type: 'object', required: ['id'], properties: { id: { type: 'string' }, of: { anyOf: [{ $ref: '#/$defs/B' }, { type: 'null' }] } } }, B: { type: 'object', properties: { n: { type: 'number' } } } };
  const is = (v, partial) => fits(v, { $ref: '#/$defs/A' }, defs, partial);
  assert.ok(is({ id: 'x', of: { n: 1 } }) && is({ id: 'x', of: null }) && is({ of: null }, true));
  assert.ok(!is({ of: null }) && !is({ id: 1 }) && !is({ id: 'x', of: { m: 1 } }));
});

test("the CLI's commands and palantarr.sh's are read from their code", () => {
  const { global, commands } = cliCommands(readFileSync('crates/cli/src/lib.rs', 'utf8'));
  assert.ok(global.includes('--server'));
  assert.ok(commands.library.includes('--type') && commands.login.includes('--client-id') && 'health' in commands);
  const { usage, run: arms } = devCommands(readFileSync('palantarr.sh', 'utf8'));
  // Every command it says it has, it runs, and its own help says them all.
  assert.deepEqual(Object.keys(usage).filter((c) => !arms.has(c)), []);
  assert.deepEqual([...arms].filter((c) => !(c in usage)), []);
  const help = spawnSync('bash', ['./palantarr.sh', 'no-such'], { encoding: 'utf8' }).stdout;
  assert.deepEqual(Object.keys(usage).filter((c) => !help.includes(`./palantarr.sh ${c}`)), []);
});
