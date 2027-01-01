// A game's start, from EmulatorJS made to its first frame. EmulatorJS says
// each step in its text alone, waits for a request for as long as it takes,
// and gives a failure no reason: followed here, so each is said and logged.

const seconds = (ms) => `${Math.round(ms / 1000)} s`;
/** What it says in its text alone, in no error's look (its PSP's own files). */
const NETWORK_ERROR = 'Network Error';
// Not the timers themselves: they refuse to be called on another object.
const CLOCK = { now: () => Date.now(), every: (fn, ms) => setInterval(fn, ms), cancel: (timer) => clearInterval(timer) };
/** Its steps still to come, each a function of its own. */
const STEPS = ['initGameCore', 'initModule', 'downloadFiles', 'startGame'];

/** RetroArch's line for a game its core refused, whatever the core: it goes
 *  on to its own menu, which EmulatorJS takes for a game started. */
const REFUSED = /\[Content\]: Failed to load content/;
/** A core's line for a disc its drive can't read: by the console's own
 *  firmware it goes on to that's own menu, and says nothing of a refusal. */
const NO_DISC = /\[libretro ERROR\].*Cannot initialize .*Drive/;
const isRefusal = (line) => REFUSED.test(line) || NO_DISC.test(line);
const NO_REASON = 'it gave no reason: the file may be incomplete, damaged, or not one it plays';
/** How many of its last lines are kept while a game starts. */
const HEARD = 200;

/** Why a core didn't take its game, by the lines of its `log`; null where it
 *  did, or hasn't said yet: its errors, what it has for the player, and the
 *  files it didn't find; with none of those, its warnings. */
export function refusal(log) {
  if (!log.some(isRefusal)) return null;
  const told = (pattern) => log.map((line) => pattern.exec(line)).filter(Boolean)
    .map(([, said]) => said.split(/\[(?:INFO|WARN|ERROR)\]/)[0].trim().replace(/(^|[\s'"])\/+(?=[^\s/])/g, '$1'));
  const reasons = told(/(?:\[libretro ERROR\]|\[libretro WARN\](?=.*not found)|SET_MESSAGE(?:_EXT)?:) (.+)/i);
  const all = reasons.length ? reasons : told(/\[libretro WARN\] (.+)/);
  return [...new Set(all)].join('; ') || NO_REASON;
}

/** Follows `ejs`, in `mount`, till it starts: `show(line)` says what a step
 *  that has moved nowhere for long is and for how long ('' once it moves),
 *  `fail(what, why)` that it failed. `because(error)`: what went wrong
 *  under it, should it fail next. `leave()`: it goes no further, and
 *  starts nothing behind what took its place. `running(is)`: whether its
 *  core has taken `game`, which its picture alone doesn't say. */
export function watchStart(ejs, mount, { watcher, show, fail, running, game, clock = CLOCK }) {
  const steps = watcher({ waiting: 'no progress', done: 'over' });
  let at = null;
  let moved = () => {};
  let tick = null;
  let why = null;

  steps.onChange(([slow]) => {
    clock.cancel(tick);
    if (!slow) { show(''); return; }
    const draw = () => show(`${at}: no progress for ${seconds(clock.now() - slow.since)}. Still waiting…`);
    draw();
    tick = clock.every(draw, 1000);
  });

  const to = (step) => {
    if (step === at) return;
    moved();
    at = step;
    if (step) steps.watch(`[emulatorjs-integration] Starting the game, "${step}"`, new Promise((resolve) => { moved = resolve; }));
  };
  let ended = false;
  const observer = new MutationObserver(() => look());
  // What it catches it gives to the console alone.
  const { warn } = console;
  console.warn = (...args) => {
    why = args.find((arg) => arg instanceof Error) || why;
    warn.apply(console, args);
  };
  const end = () => {
    if (!ended) console.warn = warn;
    ended = true;
    observer.disconnect();
    to(null);
  };
  const log = [];
  let left = false;
  let refused = false;
  let going = false;
  const failed = (said) => {
    if (ended) return;
    end();
    const reason = refusal(log);
    refused = reason !== null;
    if (refused) refuse(reason); else fail(said, why || 'EmulatorJS gave no reason; the console may have more');
  };
  const refuse = (reason) => {
    console.error(`[emulatorjs-integration] The core didn't take ${game}. Its log:\n${log.join('\n')}`);
    running(false);
    fail(`its core didn't take ${game}`, reason);
  };
  // One with threads may say so once EmulatorJS holds the game started.
  const hear = (line) => {
    if (left || refused) return;
    log.push(String(line));
    if (log.length > HEARD) log.shift();
    if (!going) return;
    refused = isRefusal(line);
    if (refused) refuse(refusal(log)); else running(true);
  };
  const started = () => {
    end();
    going = true;
    if (log.length) running(true);
  };
  const look = () => {
    const text = ejs.textElem;
    if (!text) return;
    const said = text.textContent.trim();
    if (text.classList.contains('ejs_error_text') || said === NETWORK_ERROR) failed(said); else to(said);
  };
  // In place of its own, which goes on to ask a core with no game for its
  // settings: that ends the whole frame, and what was said with it.
  ejs.startGameError = (said) => {
    ejs.failedToStart = true;
    failed(String(said));
  };

  const { initModule, startGame } = ejs;
  ejs.initModule = (...args) => {
    // EmulatorJS drops all its core says, and waits for ever for one that
    // throws, where it hears of a promise's end: an async function's is one.
    const runtime = window.EJS_Runtime;
    if (typeof runtime === 'function') window.EJS_Runtime = async (options) => runtime({ ...options, print: hear, printErr: hear });
    return initModule.apply(ejs, args);
  };
  ejs.startGame = (...args) => {
    const core = ejs.Module;
    if (core) {
      const main = core.callMain.bind(core);
      core.callMain = (args) => {
        // Asked for its log, or it says nothing of why.
        const ran = main(['-v', ...args]);
        if (refusal(log)) throw new Error(refusal(log));
        return ran;
      };
    }
    // Its list of discs, made first, writes to what its settings make later.
    ejs.allSettings ||= {};
    return startGame.apply(ejs, args);
  };
  ejs.on('start', started);
  observer.observe(mount, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['class'] });
  look();

  return {
    because(error) { why = error; },
    leave() {
      left = true;
      end();
      for (const step of STEPS) ejs[step] = () => {};
    },
  };
}
