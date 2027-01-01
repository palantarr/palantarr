// Every fenced example in the documentation holds to the code, a page read
// from its top as a reader follows it:
//   sh, bash     `docker compose` takes its files with only what the page has
//                set by then; `helm install|upgrade` and an Argo CD
//                Application render with the repository's charts, naming only
//                values they have; palantarr.sh, the binaries and cargo's
//                packages have the commands and flags given, and what a binary
//                won't start without is set
//   dotenv       the variables are read somewhere, the plugins named exist
//   yaml         chart values the chart has, or a Compose override it takes
//   json         a type of the contract
// and whatever names a plugin, an image or a file of the repository names one
// it has. An outside program's own arguments aren't read: how many is said.
// A block that can't be checked says why on its fence, and is listed:
//   ```sh unchecked: run in the lifted repository
//
//   node .github/scripts/check-doc-examples.mjs [page.md..]   (default: all)
//
// Run from the repository root (CI does); needs helm and docker compose, and
// starts nothing.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, posix } from 'node:path';
import { pathToFileURL } from 'node:url';
import { FILLED, blocks, dotenv, fits, shell } from './lib/examples.mjs';
import { readYaml } from './lib/yaml.mjs';

const COMPOSE_PAGE = 'docs/administering/docker.md';
const SCHEMA = 'docs/developing/plugins/contract.schema.json';
const CHARTS = 'deploy/helm';
const OCI = /^oci:\/\/ghcr\.io\/palantarr\/charts\/([a-z-]+)$/;
const RAW = 'https://raw.githubusercontent.com/palantarr/palantarr/main/';
const OUTSIDE = new Set(['[', 'base64', 'cd', 'curl', 'echo', 'ffmpeg', 'git', 'htpasswd', 'id', 'kubectl', 'mkdir', 'openssl', 'rustup', 'stat', 'tar', 'tr']);

// What each won't run without, by what it's given: one of `oneOf`.
const SERVER_KEYS = [['PALANTARR_SECRET_KEY', 'PALANTARR_SECRET_KEY_FILE'], ['PALANTARR_PLUGIN_TOKEN_KEY', 'PALANTARR_PLUGIN_TOKEN_KEY_FILE']];
const PLUGIN_TOKEN = ['PALANTARR_PLUGIN_TOKEN', 'PALANTARR_PLUGIN_TOKEN_FILE'];
const CHART_TOKEN = ['pluginToken.existingSecret', 'pluginToken.value'];

const read = (f) => readFileSync(f, 'utf8').replace(/\r/g, '');
const kebab = (s) => s.replace(/_/g, '-').replace(/(?<=[a-z0-9])(?=[A-Z])/g, '-').toLowerCase();
const at = (o, path) => path.reduce((v, k) => (v === null || typeof v !== 'object' ? undefined : v[k]), o);

// --- What the repository has ---

/** palantarr.sh's commands: what each one's usage says, and those it runs. */
export function devCommands(script) {
  const usage = {};
  let name = null;
  for (const line of script.replace(/\r/g, '').split('\n').slice(1)) {
    if (!line.startsWith('#')) break;
    const m = /^# {3}\.\/palantarr\.sh ([a-z0-9-]+)/.exec(line);
    if (m) name = m[1];
    else if (!/^# {20,}/.test(line)) name = null;
    if (name) usage[name] = `${usage[name] ?? ''}${line}\n`;
  }
  const arms = script.replace(/\r/g, '').split('case "${1:-}" in').pop();
  const run = new Set([...arms.matchAll(/^ {2}([a-z0-9|-]+)\)/gm)].flatMap((m) => m[1].split('|')));
  return { usage, run };
}

/** The CLI's flags: every command's, and each command's own, from its clap
 *  declarations. */
export function cliCommands(source) {
  const flags = (text) =>
    [...text.matchAll(/#\[arg\(([^\n]*)\)\]\s*(?:pub )?(\w+):/g)]
      .filter((m) => /\blong\b/.test(m[1]))
      .map((m) => `--${/\blong = "([^"]+)"/.exec(m[1])?.[1] ?? kebab(m[2])}`);
  const body = (start) => source.replace(/\r/g, '').split(start)[1]?.split(/^\}/m)[0] ?? '';
  const commands = {};
  for (const [, name, own] of body('pub enum Command {').matchAll(/^ {4}([A-Z]\w*)(?: \{([\s\S]*?)^ {4}\})?,/gm)) commands[kebab(name)] = flags(own ?? '');
  return { global: flags(body('pub struct Cli {')), commands };
}

function repository() {
  const files = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard'], { encoding: 'utf8', maxBuffer: 1 << 26 }).split('\n').filter(Boolean);
  const tracked = new Set(files);
  const packages = {};
  for (const f of files.filter((f) => /(^|\/)Cargo\.toml$/.test(f) && existsSync(f))) {
    const toml = read(f);
    const name = /^\[package\][^[]*?^name = "([^"]+)"/m.exec(toml)?.[1];
    if (name) packages[name] = { dir: posix.dirname(f), toml };
  }
  const settings = new Set();
  const code = /\.(rs|sh|yaml|yml|hcl|template|tpl|toml|py|mjs)$|(^|\/)(\.env\.example|Dockerfile)$/;
  for (const f of files) {
    if (!code.test(f) || f.startsWith('web/assets/') || /check-doc-examples|lib\/examples/.test(f) || !existsSync(f)) continue;
    for (const [name] of read(f).matchAll(/\b(?:PALANTARR|OTEL|COMPOSE|ANDROID)_[A-Z0-9_]+/g)) settings.add(name);
  }
  const bake = read('docker-bake.hcl');
  return {
    tracked,
    packages,
    settings,
    plugins: new Set(readdirSync('plugins')),
    has: (p) => tracked.has(p) || files.some((f) => f.startsWith(`${p.replace(/\/$/, '')}/`)),
    targets: new Set([...bake.matchAll(/^(?:target|group) "([^"]+)"/gm)].map((m) => m[1])),
    dev: devCommands(read('palantarr.sh')),
    jobs: new Set([...read('.github/scripts/ci.sh').matchAll(/^ {4}([a-z-]+)\) /gm)].map((m) => m[1])),
    cli: cliCommands(read('crates/cli/src/lib.rs')),
    server: new Set(execFileSync('git', ['grep', '-hoaE', 'usage: palantarr-server .*"', '--', 'crates/server/src'], { encoding: 'utf8' })
      .replace(/usage: palantarr-server /g, '').split(/[\n,|]/).map((s) => /^\s*([a-z][a-z-]+)/.exec(s)?.[1]).filter(Boolean)),
    schema: JSON.parse(read(SCHEMA)).$defs,
  };
}

// --- The tools that do the reading ---

// This machine's own settings are no page's.
const machine = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(PALANTARR|COMPOSE|OTEL)_/.test(k)));
const saying = (r) => {
  if (r.error) return r.error.message;
  const lines = r.stderr.split('\n').map((l) => l.trim()).filter((l) => l && !/level=warning/.test(l));
  return lines.find((l) => /^error/i.test(l)) ?? lines.join(' ');
};

function tools(scratch) {
  let n = 0;
  const file = (name, text) => {
    const to = join(scratch, `${n++}-${name}`);
    writeFileSync(to, text);
    return to;
  };
  return {
    file,
    /** `docker compose <args>` with the page's `.env` and shell: its output, or why not. */
    compose(args, env, exported) {
      const r = spawnSync('docker', ['compose', '--project-directory', '.', '--env-file', file('env', Object.entries(env).map(([k, v]) => `${k}=${v}\n`).join('')), ...args], { encoding: 'utf8', env: { ...machine, ...exported }, maxBuffer: 1 << 26 });
      return r.status === 0 ? { out: r.stdout } : { failed: saying(r) };
    },
    helm(args) {
      const r = spawnSync('helm', ['template', ...args], { encoding: 'utf8', maxBuffer: 1 << 26 });
      return r.status === 0 ? {} : { failed: saying(r) };
    },
    yaml: (texts) => readYaml(texts, scratch),
  };
}

// --- A page ---

/** What's wrong in a page's examples: `[{ line, said }]`. `repo` is what the
 *  repository has, `run` the tools, `docs` its YAML blocks as read. */
export function examine(page, markdown, { repo, run, docs, defaults, templates }) {
  const problems = [];
  const outside = {};
  let line = 0;
  const wrong = (said) => problems.some((p) => p.line === line && p.said === said) || problems.push({ line, said });
  // Where the page says the setup is the Compose page's, its .env is too.
  const elsewhere = page !== COMPOSE_PAGE && /\]\([^)]*docker\.md[)#]/.test(markdown);
  const example = () => dotenv(read('.env.example')).set;
  const state = { vars: {}, exported: {}, env: elsewhere ? example() : {}, installed: {}, values: [], overrides: [] };

  const plugin = (id) => id.includes(FILLED) || repo.plugins.has(id) || wrong(`no plugin ${id}`);
  const settings = (names) => names.forEach((n) => /^(PALANTARR|OTEL|COMPOSE)_/.test(n) && !repo.settings.has(n) && wrong(`${n}: nothing reads it`));
  const pluginLists = (env) => {
    for (const name of ['PALANTARR_DEFAULT_PLUGINS', 'PALANTARR_PLUGINS']) (env[name] ?? '').split(',').filter(Boolean).forEach((id) => plugin(id.trim().split(/[@=]/)[0]));
  };
  const needs = (what, env, sets) => sets.filter((names) => !names.some((n) => env[n])).forEach((names) => wrong(`${what} won't start: nothing sets ${names.join(' or ')}`));
  const flagsKnown = (what, args, known) => args.filter((a) => /^--?[a-zA-Z]/.test(a)).forEach((a) => known(a.split('=')[0]) || wrong(`${what} has no ${a.split('=')[0]}`));

  function server(args, env) {
    const [command, ...rest] = args;
    if (!command) {
      if (env?.PALANTARR_DATA_DIR) needs('palantarr-server, with a data directory,', env, SERVER_KEYS);
      return;
    }
    if (command === '--healthcheck') return;
    if (!repo.server.has(command)) wrong(`palantarr-server has no ${command}`);
    if (command === 'plugin-token') {
      rest.filter((a) => a !== '--write').forEach(plugin);
      if (env) needs('plugin-token', env, [SERVER_KEYS[1]]);
    }
  }

  function cli(args) {
    const { global, commands } = repo.cli;
    let name = null;
    const own = [];
    for (let i = 0; i < args.length; i++) {
      if (args[i].startsWith('-')) {
        own.push(args[i]);
        // A flag before the command takes the next word; `--json` alone doesn't.
        if (!name && args[i] !== '--json') i++;
      } else name ??= args[i];
    }
    if (!(name in commands)) wrong(`palantarr has no ${name}`);
    else flagsKnown(`palantarr ${name}`, own, (f) => global.includes(f) || commands[name].includes(f));
    if (name === 'app') plugin(args[args.indexOf('app') + 1] ?? '');
  }

  function dev([command, ...args]) {
    const usage = repo.dev.usage[command];
    if (!usage || !repo.dev.run.has(command)) return void wrong(`palantarr.sh has no ${command}`);
    const what = `palantarr.sh ${command}`;
    // `[args..]` go on to another program.
    if (!usage.includes('[args..]')) flagsKnown(what, args, (f) => new RegExp(`${f}(?![\\w-])`).test(usage));
    const names = args.filter((a) => !a.startsWith('-') && !a.includes(FILLED));
    const component = (n) => repo.plugins.has(n.replace(/^plugin-/, '')) || ['server', 'web', 'server-wasm'].includes(n);
    if (command === 'build') names.forEach((n) => (n.startsWith('plugin-') ? component(n) : repo.targets.has(n)) || wrong(`${what}: no target ${n}`));
    if (command === 'reload') names.forEach((n) => component(n) || wrong(`${what}: no image ${n}`));
    if (command === 'check') names.forEach((n) => repo.jobs.has(n) || wrong(`${what}: no job ${n}`));
  }

  function cargo([sub, ...rest], env) {
    if (sub === 'tauri') return void (outside['cargo tauri'] = (outside['cargo tauri'] ?? 0) + 1);
    const split = rest.indexOf('--');
    const args = split < 0 ? rest : rest.slice(0, split);
    const after = split < 0 ? [] : rest.slice(split + 1);
    const given = (...flags) => args.flatMap((a, i) => (flags.includes(a) ? [args[i + 1]] : []));
    given('--path').forEach((p) => repo.has(p) || wrong(`no ${p}`));
    if (sub === 'install') return;
    for (const name of given('-p', '--package')) {
      const pkg = repo.packages[name];
      if (!pkg) {
        wrong(`no package ${name}`);
        continue;
      }
      const features = /^\[features\]\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m.exec(pkg.toml)?.[1] ?? '';
      given('--features').flatMap((f) => f.split(',')).forEach((f) => new RegExp(`^${f} *=`, 'm').test(features) || wrong(`${name} has no feature ${f}`));
      for (const t of given('--test')) {
        const source = [`${pkg.dir}/tests/${t}.rs`, `${pkg.dir}/tests/${t}/main.rs`].some((f) => repo.tracked.has(f)) || new RegExp(`^name = "${t}"`, 'm').test(pkg.toml);
        if (!source && !t.includes(FILLED)) wrong(`${name} has no test ${t}`);
      }
      if (sub !== 'run') continue;
      if (name === 'palantarr-server') server(after, env);
      else if (name === 'palantarr-cli') cli(after);
      else if (name.startsWith('palantarr-plugin-') && !after.length) needs(name, env, [PLUGIN_TOKEN]);
      else {
        const source = [...repo.tracked].filter((f) => f.startsWith(`${pkg.dir}/src/`)).map(read).join('\n');
        flagsKnown(name, after, (f) => source.includes(`"${f}"`) || (/clap/.test(pkg.toml) && source.includes(kebab(f.slice(2)).replace(/-/g, '_'))));
      }
    }
  }

  function compose(args, env, more = []) {
    const files = [];
    let i = 0;
    for (; args[i]?.startsWith('-'); i += 2) if (args[i] === '-f') files.push(args[i + 1]);
    const [sub, ...rest] = args.slice(i);
    if (!files.length) files.push('compose.yaml');
    const missing = files.filter((f) => !repo.tracked.has(f));
    if (missing.length) return void wrong(`no ${missing.join(', ')}`);
    const f = [...files, ...more].flatMap((name) => ['-f', name]);
    const config = run.compose([...f, 'config', '--services'], state.env, env);
    if (config.failed) return void wrong(`docker compose ${sub}: ${config.failed}`);
    const profiles = run.compose([...f, 'config', '--profiles'], state.env, env).out.split('\n').filter(Boolean);
    ({ ...state.env, ...env }.COMPOSE_PROFILES ?? '').split(',').filter(Boolean).forEach((p) => profiles.includes(p) || wrong(`no profile ${p} in ${files.join(', ')}`));
    const services = config.out.split('\n').filter(Boolean);
    rest.forEach((a, k) => a === '--scale' && !services.includes(rest[k + 1].split('=')[0]) && wrong(`no service ${rest[k + 1]} to scale`));
    if (sub === 'exec') {
      const [service, program, ...on] = rest.filter((a) => !/^-/.test(a));
      if (!services.includes(service)) wrong(`no service ${service}`);
      if (program === 'palantarr-server') server(on);
    }
  }

  const chartOf = (ref) => {
    const name = OCI.exec(ref)?.[1] ?? (ref.startsWith(`${CHARTS}/`) ? ref.slice(CHARTS.length + 1) : null);
    if (name in defaults) return name;
    wrong(`no chart ${ref}`);
    return null;
  };
  // Whether a chart has the value at `path`: its values.yaml does, or an
  // empty one there takes any, or its templates read it.
  const has = (chart, path) => {
    let v = defaults[chart];
    for (let i = 0; i < path.length; i++) {
      if (v === null || typeof v !== 'object' || Array.isArray(v) || !Object.keys(v).length) return i > 0;
      if (!(path[i] in v)) return new RegExp(`\\.Values\\.${path.slice(0, i + 1).join('\\.')}\\b`).test(templates[chart]);
      v = v[path[i]];
    }
    return true;
  };
  const paths = (v, path = []) => (v && typeof v === 'object' && !Array.isArray(v) && Object.keys(v).length ? Object.entries(v).flatMap(([k, x]) => paths(x, [...path, k])) : [path]);
  const unknown = (chart, values) => paths(values).filter((p) => p.length && !has(chart, p)).map((p) => p.join('.'));

  function rendered(chart, args, given) {
    const { failed } = run.helm(args);
    if (failed) wrong(`${chart} doesn't render: ${failed}`);
    if (chart === 'palantarr-plugin' && !CHART_TOKEN.some(given)) wrong(`${chart} gives the plugin no token, so the server refuses it: ${CHART_TOKEN.join(' or ')}`);
  }

  function helm([sub, ...words]) {
    if (!['install', 'upgrade', 'template'].includes(sub)) return void wrong(`helm ${sub}: only an install is checked`);
    const TAKES = new Set(['--set', '--set-string', '--set-file', '-f', '--values', '-n', '--namespace', '--version']);
    const names = [];
    const args = [];
    let namespace = null;
    for (let i = 0; i < words.length; i++) {
      const w = words[i];
      if (['--reuse-values', '--install', '--create-namespace'].includes(w)) continue;
      if (!w.startsWith('-')) names.push(w);
      else if (!TAKES.has(w)) args.push([w]);
      else if (['-n', '--namespace'].includes(w)) namespace = words[++i];
      else args.push([w, words[++i]]);
    }
    const [release, ref] = names;
    const chart = chartOf(ref ?? '');
    if (!chart) return;
    if (!namespace) wrong(`helm ${sub} ${release} names no namespace (-n)`);
    const all = [...(words.includes('--reuse-values') ? (state.installed[release] ?? []) : []), ...args];
    state.installed[release] = all;
    const set = all.filter(([f]) => f.startsWith('--set')).map(([, v]) => v.slice(0, v.indexOf('=')).split(/(?<!\\)\./).map((k) => k.replace(/\[\d+\]$/, '')));
    set.filter((p) => !has(chart, p)).forEach((p) => wrong(`the ${chart} chart has no ${p.join('.')}`));
    const flags = [];
    for (const [flag, value] of all) {
      if (flag !== '-f' && flag !== '--values') flags.push(flag, ...(value === undefined ? [] : [value]));
      else if (value === 'values.yaml') {
        if (!state.values.length) wrong('values.yaml: the page shows none before it');
        // The reader's own: what the page has said to put in it.
        for (const v of state.values.filter((v) => !unknown(chart, v).length)) flags.push('-f', run.file('values.yaml', JSON.stringify(v)));
      } else {
        const own = value.startsWith(RAW) ? value.slice(RAW.length) : value;
        if (!repo.tracked.has(own)) return void wrong(`no ${own}`);
        flags.push('-f', own);
      }
    }
    rendered(chart, [release, `${CHARTS}/${chart}`, '-n', namespace ?? 'default', ...flags], (p) => set.some((s) => s.join('.') === p));
  }

  function command({ env: prefix, words }) {
    const [name, ...args] = words;
    if (!name) return void Object.assign(state.vars, prefix, settings(Object.keys(prefix)));
    settings(Object.keys(prefix));
    pluginLists(prefix);
    const env = { ...state.exported, ...prefix };
    const script = name.replace(/^\.\//, '');
    if (name === 'export') {
      for (const a of args) {
        const [, key, value] = /^(\w+)=?([\s\S]*)$/.exec(a);
        settings([key]);
        state.vars[key] = state.exported[key] = a.includes('=') ? value : (state.vars[key] ?? '');
      }
    } else if (name === 'cp') {
      if (!repo.has(args[0])) wrong(`no ${args[0]} to copy`);
      else if (args[1] === '.env') state.env = dotenv(read(args[0])).set;
    } else if (name === 'docker' && args[0] === 'compose') compose(args.slice(1), env);
    else if (name === 'docker' && args[0] === 'run') {
      const image = args.findIndex((a) => /^ghcr\.io\/palantarr\/palantarr-server(-wasm)?(:|$)/.test(a));
      if (image > 0) server(args.slice(image + 1));
    } else if (name === 'docker' && args[0] === 'buildx') args.slice(2).forEach((a, i, all) => a.startsWith('-') || all[i - 1]?.startsWith('-') || repo.targets.has(a) || wrong(`no target ${a}`));
    else if (name === 'helm') helm(args);
    else if (name === 'cargo') cargo(args, env);
    else if (name === 'palantarr') cli(args);
    else if (name === 'palantarr-server') server(args);
    else if (script === 'palantarr.sh') dev(args);
    else if (['node', 'bash', 'python3'].includes(name)) repo.tracked.has(args[0]) || wrong(`no ${args[0]}`);
    else if (repo.tracked.has(script)) return;
    else if (!OUTSIDE.has(name)) wrong(`${name}: not palantarr's nor an outside program this check knows: mark the block unchecked, or add it`);
    else {
      outside[name] = (outside[name] ?? 0) + 1;
      // What it runs in a pod is palantarr's again.
      const inner = name === 'kubectl' ? args.indexOf('--') : -1;
      if (inner > 0 && args[inner + 1] === 'palantarr-server') server(args.slice(inner + 2));
    }
  }

  function yaml(texts, text) {
    for (const doc of texts) {
      if (doc.Error) wrong(`not YAML: ${doc.Error}`);
      else if (doc.kind === 'Application') {
        const { source, destination } = doc.spec;
        const chart = chartOf(`oci://${source.repoURL}/${source.chart}`);
        if (!chart) continue;
        const values = source.helm?.valuesObject ?? {};
        unknown(chart, values).forEach((p) => wrong(`the ${chart} chart has no ${p}`));
        rendered(chart, [source.helm?.releaseName ?? doc.metadata.name, `${CHARTS}/${chart}`, '-n', destination.namespace, '-f', run.file('values.yaml', JSON.stringify(values))], (p) => at(values, p.split('.')));
      } else if (doc.services) {
        compose(['--profile', '*', 'config'], {}, [run.file('compose.yaml', text)]);
      } else if (doc.kind) wrong(`a ${doc.kind}: nothing here checks one, mark the block unchecked`);
      else {
        const lacks = Object.keys(defaults).map((c) => [c, unknown(c, doc)]).sort((a, b) => a[1].length - b[1].length)[0];
        lacks[1].forEach((p) => wrong(`the ${lacks[0]} chart has no ${p}`));
        state.values.push(doc);
      }
    }
  }

  function json(text) {
    let value;
    let partial = false;
    try {
      value = JSON.parse(text);
    } catch {
      try {
        value = JSON.parse(`{${text}}`);
        partial = true;
      } catch (e) {
        return void wrong(`not JSON: ${e.message}`);
      }
    }
    const typed = Object.entries(repo.schema).filter(([, s]) => s.properties || s.anyOf || s.oneOf);
    if (typed.some(([, s]) => fits(value, s, repo.schema, partial))) return;
    const keys = Object.keys(value);
    const known = (s) => keys.filter((k) => k in (s.properties ?? {})).length;
    const [near, s] = typed.sort((a, b) => known(b[1]) - known(a[1]))[0];
    const not = keys.filter((k) => !(k in (s.properties ?? {})));
    wrong(`no type of the contract: nearest ${near}${not.length ? `, which has no ${not.join(', ')}` : ''}`);
  }

  // What any block may name.
  function names(text) {
    for (const [, name] of text.matchAll(/ghcr\.io\/palantarr\/palantarr-([a-z0-9-]+)/g)) {
      if (!repo.targets.has(name) && !repo.plugins.has(name.replace(/^plugin-/, ''))) wrong(`no image palantarr-${name}`);
    }
  }

  let next = 0;
  for (const block of blocks(markdown)) {
    ({ line } = block);
    const texts = block.lang === 'yaml' ? docs[next++] : null;
    if (block.unchecked) continue;
    names(block.text);
    if (['sh', 'bash'].includes(block.lang)) shell(block.text, state.vars, command);
    else if (block.lang === 'dotenv') {
      const { set, off } = dotenv(block.text);
      settings([...Object.keys(set), ...Object.keys(off)]);
      [set, off].forEach(pluginLists);
      Object.assign(state.env, set);
    } else if (block.lang === 'yaml') yaml(texts, block.text);
    else if (block.lang === 'json') json(block.text);
    // A drawing or an output, not an example to follow.
    else if (block.lang !== 'text') wrong(block.lang ? `nothing here checks ${block.lang}: mark the block unchecked` : 'a block with no language');
  }
  return { problems, outside };
}

// Vendored files, copied demo fixtures, and what's planned or past, aside.
const aside = (f) => f.includes('/vendor/') || f.startsWith('web/assets/demo/') || ['CHANGELOG.md', 'docs/BACKLOG.md'].includes(f);

/** Every page's problems, with the repository's own tools. `pages` is
 *  `[path, markdown]` pairs. */
export function examineAll(pages) {
  const scratch = mkdtempSync(join(tmpdir(), 'doc-examples-'));
  try {
    const repo = repository();
    const run = tools(scratch);
    const charts = readdirSync(CHARTS).filter((c) => existsSync(`${CHARTS}/${c}/Chart.yaml`));
    const yamls = pages.map(([, text]) => blocks(text).filter((b) => b.lang === 'yaml').map((b) => (b.unchecked ? '{}' : b.text)));
    const docs = run.yaml([...charts.map((c) => read(`${CHARTS}/${c}/values.yaml`)), ...yamls.flat()]);
    const defaults = Object.fromEntries(charts.map((c) => [c, docs.shift()[0]]));
    const templates = Object.fromEntries(charts.map((c) => [c, [...repo.tracked].filter((f) => f.startsWith(`${CHARTS}/${c}/templates/`)).map(read).join('\n')]));
    return pages.map(([page, text], i) => ({ page, ...examine(page, text, { repo, run, docs: docs.splice(0, yamls[i].length), defaults, templates }) }));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const named = process.argv.slice(2);
  const files = named.length ? named : [...new Set(execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '*.md'], { encoding: 'utf8' }).split('\n'))].filter((f) => f && existsSync(f) && !aside(f));
  const pages = files.map((f) => [f, read(f)]);
  const results = examineAll(pages);
  const outside = {};
  let wrong = 0;
  for (const r of results) {
    for (const p of r.problems) console.error(`FAIL ${r.page}:${p.line}: ${p.said}`);
    wrong += r.problems.length;
    for (const [k, n] of Object.entries(r.outside)) outside[k] = (outside[k] ?? 0) + n;
  }
  const all = pages.flatMap(([page, text]) => blocks(text).map((b) => ({ page, ...b })));
  const skipped = all.filter((b) => b.unchecked);
  for (const b of skipped) console.log(`skip ${b.page}:${b.line}: ${b.unchecked}`);
  if (wrong) process.exit(1);
  const count = Object.entries(outside).map(([k, n]) => `${n} ${k}`).join(', ');
  console.log(`ok   ${all.length - skipped.length} documentation examples hold to the code, ${skipped.length} marked unchecked; outside programs' own arguments not read: ${count || 'none'}`);
}
