// The contract only gains things (docs/developing/plugins/contract.md): its
// schema has everything the last release's has, and everything the last
// one merged has. A field, type or value gone, a type changed, or a field
// newly required fails.
//
//   node .github/scripts/check-contract-additive.mjs
//
// The last one merged is CONTRACT_BASE's (CI: the commit before the push,
// or the pull request's base), else origin/main's. A deliberate change to
// it is written, with why, in .github/contract-breaks.json, by the line
// this prints. What a release (a v* tag) has isn't changed so: from the
// first one on, that takes a new contract version. Run from the repository
// root (CI does).
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { isDeepStrictEqual } from "node:util";
import { pathToFileURL } from "node:url";

const SCHEMA = "docs/developing/plugins/contract.schema.json";
const ACCEPTED = ".github/contract-breaks.json";
const DEFS = "#/$defs/";

const nameOf = (ref) => ref.slice(DEFS.length);

/** One alternative of a type: what tells it from the others, and its schema. */
function alternative(schema) {
  if ("const" in schema) return [{ key: `value ${JSON.stringify(schema.const)}`, named: true, schema }];
  if (schema.enum) return schema.enum.map((v) => ({ key: `value ${JSON.stringify(v)}`, named: true, schema: {} }));
  if (Array.isArray(schema.type)) return schema.type.flatMap((type) => alternative({ ...schema, type }));
  if (schema.type !== "object" && !schema.properties) {
    const kind = [schema.type ?? "any", schema.format].filter(Boolean).join(" ");
    return [{ key: kind, named: false, schema }];
  }
  const properties = Object.entries(schema.properties ?? {});
  const tag = properties.find(([, p]) => p && typeof p === "object" && "const" in p);
  if (tag) return [{ key: `${tag[0]} ${JSON.stringify(tag[1].const)}`, named: true, schema }];
  return [{ key: "object", named: false, schema }];
}

/** An object's schema with a variant's fields added (a flattened enum's). */
function joined({ oneOf, anyOf, ...base }, variant) {
  if (!base.properties) return variant;
  return {
    ...base,
    ...variant,
    type: "object",
    properties: { ...base.properties, ...variant.properties },
    required: [...(base.required ?? []), ...(variant.required ?? [])],
  };
}

/** Every alternative of a type, its refs read, whatever order they're in. */
function alternatives(schema, defs, reading = []) {
  if (schema === true || schema === undefined) return [{ key: "any", named: false, schema: {} }];
  if (schema.$ref) {
    const name = nameOf(schema.$ref);
    if (reading.includes(name) || !defs[name]) return [];
    return alternatives(defs[name], defs, [...reading, name]);
  }
  const variants = schema.oneOf ?? schema.anyOf;
  if (!variants) return alternative(schema);
  return variants.flatMap((v) => {
    // An externally tagged variant is an object of one required field.
    const only = v.properties && v.required?.length === 1 && Object.keys(v.properties).length === 1;
    if (only && !("const" in v.properties[v.required[0]])) {
      return [{ key: `variant ${JSON.stringify(v.required[0])}`, named: true, schema: joined(schema, v) }];
    }
    return alternatives(schema.properties && !v.$ref ? joined(schema, v) : v, defs, reading);
  });
}

/** What the last contract has that this one hasn't, a line each. */
export function breaks(last, now) {
  const [lastDefs, nowDefs] = [last.$defs, now.$defs];

  function compared(a, b, at, seen) {
    if (a?.$ref && a.$ref === b?.$ref) return [];
    if (isDeepStrictEqual(a, b) && !JSON.stringify(a ?? null).includes('"$ref"')) return [];
    const pair = `${a?.$ref ?? at} ${b?.$ref ?? at}`;
    if ((a?.$ref || b?.$ref) && seen.includes(pair)) return [];
    const path = [...seen, pair];
    const had = alternatives(a, lastDefs);
    const has = alternatives(b, nowDefs);
    const found = [];
    const missing = new Set();
    for (const old of had) {
      const same = has.filter((n) => n.key === old.key);
      if (!same.length) {
        missing.add(old);
        continue;
      }
      const where = old.named ? `${at} (${old.key})` : at;
      const each = same.map((n) => inside(old.schema, n.schema, where, path));
      found.push(...each.reduce((least, one) => (one.length < least.length ? one : least)));
    }
    const kinds = (list) => [...new Set(list.map((o) => (o.named ? "named values" : o.key)))].sort().join(" or ");
    // Named ones may be added beside others; a kind of value may not.
    if (kinds(had) !== kinds(has)) return [...found, `${at}: was ${kinds(had)}, is ${kinds(has)}`];
    return [...found, ...[...missing].map((o) => `${at}: ${o.key} is gone`)];
  }

  function inside(a, b, at, seen) {
    const found = [];
    for (const [field, schema] of Object.entries(a.properties ?? {})) {
      const to = b.properties?.[field];
      if (to === undefined) found.push(`${at}.${field}: gone`);
      else found.push(...compared(schema, to, `${at}.${field}`, seen));
    }
    for (const field of new Set(b.required ?? [])) {
      if (!a.required?.includes(field)) found.push(`${at}.${field}: now required`);
    }
    if (a.items) found.push(...compared(a.items, b.items, `${at}[]`, seen));
    if (a.additionalProperties && typeof a.additionalProperties === "object") {
      found.push(...compared(a.additionalProperties, b.additionalProperties || undefined, `${at}{}`, seen));
    }
    return found;
  }

  const added = Object.keys(nowDefs).filter((name) => !lastDefs[name]);
  const found = Object.entries(lastDefs).flatMap(([name, a]) => {
    if (nowDefs[name]) return compared(a, nowDefs[name], name, []);
    // Another name for the same shape is the same JSON.
    const renamed = added.some((other) => !compared(a, nowDefs[other], name, []).length);
    return renamed ? [] : [`${name}: gone`];
  });
  return [...new Set(found)];
}

/** Those no one accepted, of the release's and of what was merged since. */
export function refused({ released, merged, now, accepted }) {
  const fromRelease = released ? breaks(released, now) : [];
  const fromMerged = breaks(merged, now).filter((b) => !fromRelease.includes(b));
  return { released: fromRelease, merged: fromMerged.filter((b) => !accepted[b]?.trim()) };
}

const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 1 << 28, stdio: ["ignore", "pipe", "ignore"] }).trim();

function commit(ref) {
  try {
    return git("rev-parse", "--verify", "--quiet", `${ref}^{commit}`);
  } catch {
    return null;
  }
}

const schemaAt = (ref) => JSON.parse(git("show", `${ref}:${SCHEMA}`));

/** The commit the last contract was merged as. */
function base() {
  const asked = process.env.CONTRACT_BASE;
  // A new branch's or a tag's push has no commit before it.
  if (asked && !/^0+$/.test(asked)) {
    const found = commit(asked);
    // Rewritten history: what main has is still what was merged.
    if (found) return git("merge-base", found, "HEAD");
  }
  return commit("origin/main") && git("merge-base", "origin/main", "HEAD");
}

function main() {
  const at = base();
  if (!at) throw new Error("no origin/main, nor a CONTRACT_BASE, to compare the contract with");
  // The release before this commit: a release's own is held to the last.
  const release = git("tag", "--list", "v[0-9]*", "--sort=-v:refname", "--merged", "HEAD", "--no-contains", "HEAD").split(/\s+/)[0];
  const found = refused({
    released: release ? schemaAt(release) : null,
    merged: schemaAt(at),
    now: JSON.parse(readFileSync(SCHEMA, "utf8")),
    accepted: JSON.parse(readFileSync(ACCEPTED, "utf8")),
  });
  const list = (lines) => lines.map((b) => `  ${b}`).join("\n");
  if (found.released.length) {
    console.error(`FAIL plugins built on ${release} have what the contract no longer has: keep it, or make a new version (/v2)\n${list(found.released)}`);
  }
  if (found.merged.length) {
    console.error(`FAIL the contract only gains things. Since ${at.slice(0, 8)}, one built on it lost:\n${list(found.merged)}\n  Meant, and in no release: add the line to ${ACCEPTED}, with why.`);
  }
  if (found.released.length || found.merged.length) process.exit(1);
  console.log(`ok   the contract has all it had at ${at.slice(0, 8)}${release ? ` and in ${release}` : ", but for what's accepted (nothing is released)"}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
