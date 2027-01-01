// A page's fenced examples, and a shell example read as the commands a
// reader would run: what check-doc-examples.mjs holds to the code.

/** The fenced blocks of a markdown text: `{ line, lang, unchecked, text }`,
 *  `unchecked` being why a block marked so (```` ```lang unchecked: why ````)
 *  isn't checked. An indented fence (a list's) loses its indent. */
export function blocks(markdown) {
  const out = [];
  let open = null;
  markdown.replace(/\r/g, '').split('\n').forEach((text, i) => {
    const fence = /^([ \t]*)```(.*)$/.exec(text);
    if (open) {
      if (fence && !fence[2].trim()) {
        out.push({ line: open.line, lang: open.lang, unchecked: open.unchecked, text: open.lines.join('\n') });
        open = null;
      } else open.lines.push(text.startsWith(open.indent) ? text.slice(open.indent.length) : text.trimStart());
    } else if (fence) {
      const [, lang, why] = /^\s*(\S*)\s*(?:unchecked:\s*(.*))?/.exec(fence[2]);
      open = { line: i + 1, lang, unchecked: why?.trim() || null, indent: fence[1], lines: [] };
    }
  });
  return out;
}

/** `NAME=value` lines, as an env file's; a commented one is `off`. */
export function dotenv(text) {
  const set = {};
  const off = {};
  for (const line of text.replace(/\r/g, '').split('\n')) {
    const m = /^(# ?)?([A-Z][A-Z0-9_]*)=(.*)$/.exec(line.trim());
    if (m) (m[1] ? off : set)[m[2]] = m[3];
  }
  return { set, off };
}

/** What stands for something the reader fills in, or a command's output. */
export const FILLED = '…';

/** Reads `text` as a shell would, calling `run({ env, words })` for each
 *  command in turn (one within `$(...)` before the command it's in), so a
 *  variable is what the commands before set it to: `vars` is `run`'s to
 *  change. `<name>` and a command's output are `FILLED`; a usage's
 *  `[--flag]` is read as given. */
export function shell(text, vars, run) {
  text = text
    .replace(/\\\r?\n/g, ' ')
    .replace(/<[^\s<>()][^<>\n]*>/g, FILLED)
    .replace(/\[(-[^\]\n]*|[\w.]+\.\.)\]/g, (_, inner) => inner.replace(/\|/g, ' '));
  let i = 0;
  const NAME = /^[A-Za-z_]\w*/;
  // At a `$`: its value, past it.
  function dollar() {
    i++;
    if (text[i] === '(') {
      i++;
      commands(')');
      return FILLED;
    }
    const braced = text[i] === '{';
    const name = NAME.exec(text.slice(braced ? i + 1 : i))?.[0];
    if (braced) {
      const end = text.indexOf('}', i);
      const plain = name && text.slice(i + 1, end) === name;
      i = end + 1;
      return plain ? (vars[name] ?? '') : FILLED;
    }
    if (!name) return '$';
    i += name.length;
    return vars[name] ?? '';
  }
  // One word, its quotes gone.
  function word() {
    let out = '';
    while (i < text.length && !/[\s;&|()<>]/.test(text[i])) {
      const c = text[i];
      if (c === "'") {
        const end = text.indexOf("'", i + 1);
        out += text.slice(i + 1, end);
        i = end + 1;
      } else if (c === '"') {
        i++;
        while (i < text.length && text[i] !== '"') {
          if (text[i] === '$') out += dollar();
          else {
            if (text[i] === '\\') i++;
            out += text[i++];
          }
        }
        i++;
      } else if (c === '$') out += dollar();
      else {
        if (c === '\\') i++;
        out += text[i++] ?? '';
      }
    }
    return out;
  }
  function commands(until) {
    let env = {};
    let words = [];
    const done = () => {
      if (words.length || Object.keys(env).length) run({ env, words });
      env = {};
      words = [];
    };
    while (i < text.length) {
      const c = text[i];
      if (c === until) {
        i++;
        break;
      }
      if (c === '#') while (i < text.length && text[i] !== '\n') i++;
      else if (/[\n;&|()]/.test(c)) {
        done();
        i++;
      } else if (/[<>]/.test(c)) {
        // A redirection, and the file it names.
        while (/[<>&]/.test(text[i])) i++;
        while (text[i] === ' ') i++;
        word();
      } else if (/\s/.test(c)) i++;
      else {
        const assigned = !words.length && /^([A-Za-z_]\w*)=/.exec(text.slice(i));
        if (assigned) {
          i += assigned[0].length;
          env[assigned[1]] = word();
        } else words.push(word());
      }
    }
    done();
  }
  commands(null);
}

/** Whether `value` is one `schema` takes: every key known, every required
 *  one there. `partial` forgives the required ones at the top (a fragment). */
export function fits(value, schema, defs, partial = false) {
  if (schema === true || schema === undefined) return true;
  if (schema === false) return false;
  if (schema.$ref) return fits(value, defs[schema.$ref.split('/').pop()], defs, partial);
  const any = schema.anyOf ?? schema.oneOf;
  if (any && !any.some((s) => fits(value, s, defs, partial))) return false;
  if (schema.allOf && !schema.allOf.every((s) => fits(value, s, defs, partial))) return false;
  if ('const' in schema && schema.const !== value) return false;
  if (schema.enum && !schema.enum.includes(value)) return false;
  if (schema.type) {
    const is = value === null ? 'null' : Array.isArray(value) ? 'array' : Number.isInteger(value) ? 'integer' : typeof value;
    const types = [schema.type].flat();
    if (!types.includes(is) && !(is === 'integer' && types.includes('number'))) return false;
  }
  if (Array.isArray(value)) return value.every((v) => fits(v, schema.items, defs));
  if (value === null || typeof value !== 'object') return true;
  if (!partial && (schema.required ?? []).some((k) => !(k in value))) return false;
  const known = schema.properties ?? {};
  // One that also is one of several shapes says its keys there.
  const open = !schema.properties || any || schema.allOf;
  return Object.entries(value).every(([k, v]) =>
    k in known ? fits(v, known[k], defs) : schema.additionalProperties !== undefined ? fits(v, schema.additionalProperties, defs) : !!open);
}
