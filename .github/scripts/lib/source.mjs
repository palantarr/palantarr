// Source text read enough to find a construct and what's in it, for the
// checks that need more than a line at a time and less than a parser.

const REGEX_AFTER = /(?:^|[=([,{;:!&|?+\-*%~^<>]|\b(?:return|typeof|case|of|in|await|yield|throw|else|do|delete|void))\s*$/;

/** `text` with its comments and its strings' insides blanked, each place the
 *  same as before (`raw` as it was); and its comments, by line. A template's `${...}` stays
 *  code. `lang` is `js` or `rs`. */
export function code(text, lang) {
  const out = [...text];
  const comments = {};
  const blank = (from, to) => {
    for (let k = from; k < Math.min(to, text.length); k++) if (text[k] !== '\n') out[k] = ' ';
  };
  const line = (at) => text.slice(0, at).split('\n').length;
  let i = 0;
  const comment = (to) => {
    text.slice(i, to).split('\n').forEach((said, n) => {
      const at = line(i) + n;
      comments[at] = `${comments[at] ?? ''} ${said}`;
    });
    blank(i, to);
    i = to;
  };
  const string = (quote) => {
    const from = i + 1;
    for (i = from; i < text.length && text[i] !== quote; i++) if (text[i] === '\\') i++;
    blank(from, i);
    i++;
  };
  const template = () => {
    i++;
    while (i < text.length && text[i] !== '`') {
      if (text[i] === '\\') {
        blank(i, i + 2);
        i += 2;
      } else if (text.startsWith('${', i)) {
        i += 2;
        run('}');
      } else {
        blank(i, i + 1);
        i++;
      }
    }
    i++;
  };
  const regex = () => {
    const from = i + 1;
    let set = false;
    for (i = from; i < text.length && (set || text[i] !== '/') && text[i] !== '\n'; i++) {
      if (text[i] === '\\') i++;
      else if (text[i] === '[') set = true;
      else if (text[i] === ']') set = false;
    }
    blank(from, i);
    i++;
  };
  // Code, to the bracket that closes it (or the end).
  function run(until) {
    let depth = 0;
    while (i < text.length) {
      const c = text[i];
      if (until && c === until && depth === 0) {
        i++;
        return;
      }
      if (c === '{') depth++;
      if (c === '}') depth--;
      if (text.startsWith('//', i)) comment(text.indexOf('\n', i) < 0 ? text.length : text.indexOf('\n', i));
      else if (text.startsWith('/*', i)) comment(text.indexOf('*/', i) < 0 ? text.length : text.indexOf('*/', i) + 2);
      else if (lang === 'rs') {
        const raw = /^r(#*)"/.exec(text.slice(i, i + 12));
        if (raw && !/\w/.test(text[i - 1] ?? '')) {
          const end = text.indexOf(`"${raw[1]}`, i + raw[0].length);
          blank(i + raw[0].length, end);
          i = end + 1 + raw[1].length;
        } else if (c === '"') string('"');
        else if (c === "'") {
          const char = /^'(?:\\(?:u\{[^}]*\}|x..|.)|[^\\'])'/u.exec(text.slice(i, i + 14));
          if (char) {
            blank(i + 1, i + char[0].length - 1);
            i += char[0].length;
          } else i++;
        } else i++;
      } else if (c === '"' || c === "'") string(c);
      else if (c === '`') template();
      else if (c === '/' && REGEX_AFTER.test(out.slice(Math.max(0, i - 60), i).join(''))) regex();
      else i++;
    }
  }
  run(null);
  return { raw: text, text: out.join(''), comments, line };
}

const CLOSE = { '(': ')', '[': ']', '{': '}' };
const OPEN = { ')': '(', ']': '[', '}': '{' };

/** Just past the bracket closing the one at `at`, in blanked code. */
export function closes(text, at) {
  let depth = 0;
  for (let i = at; i < text.length; i++) {
    if (text[i] in CLOSE) depth++;
    else if (text[i] in OPEN && --depth === 0) return i + 1;
  }
  return text.length;
}

/** Where the bracket closed at `at` opens. */
export function opens(text, at) {
  let depth = 0;
  for (let i = at; i >= 0; i--) {
    if (text[i] in OPEN) depth++;
    else if (text[i] in CLOSE && --depth === 0) return i;
  }
  return 0;
}

/** The bracket around `at`: where the nearest of `kind` not closed before it
 *  opens, or -1. */
export function around(text, at, kind = '{') {
  for (let i = at - 1; i >= 0; i--) {
    if (text[i] in OPEN) i = opens(text, i);
    else if (text[i] === kind) return i;
  }
  return -1;
}

/** `text` cut at its commas outside any bracket, as `[from, to]` places. */
export function pieces(text) {
  const out = [];
  let from = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] in CLOSE) i = closes(text, i) - 1;
    else if (text[i] === ',') {
      out.push([from, i]);
      from = i + 1;
    }
  }
  if (text.slice(from).trim()) out.push([from, text.length]);
  return out;
}
