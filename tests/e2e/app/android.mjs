// The app installed on the emulator, driven by its WebView. A failure keeps
// the screen and the device's log beside each start's trace.
import { _android, expect } from '@playwright/test';

import { Adb } from './adb.mjs';
import { Installed, START_MS, step } from './installed.mjs';

const PACKAGE = 'io.github.palantarr.desktop';

/** The one emulator: a journey clears the app's data, so never a phone. */
async function emulator(port) {
  const devices = await _android.devices({ port, omitDriverInstall: true });
  const emulators = devices.filter((d) => d.serial().startsWith('emulator-'));
  if (emulators.length !== 1) throw new Error(`one emulator is needed, adb has ${emulators.length}`);
  return emulators[0];
}

export class App extends Installed {
  constructor(device, testInfo) {
    super(testInfo);
    this.device = device;
  }

  /** What `command` says. */
  async shell(command) {
    return (await this.within(`"${command}"`, this.device.shell(command))).toString().trim();
  }

  /** As just installed: no data, and nothing waiting on a prompt. */
  async reset() {
    await this.night(false);
    await this.shell(`pm clear ${PACKAGE}`);
    await this.shell(`pm grant ${PACKAGE} android.permission.POST_NOTIFICATIONS`);
    await this.shell('logcat -c');
  }

  /** Starts the app: its WebView's page. */
  async attach() {
    const pid = await step('the app starts', async () => {
      await this.shell(`am force-stop ${PACKAGE}`);
      await this.shell(`am start -W -n ${PACKAGE}/.MainActivity`);
      return Number(await this.shell(`pidof ${PACKAGE}`));
    });
    let view;
    // By its process: the last one's may still be listed.
    await expect.poll(() => { view = this.device.webViews().find((w) => w.pid() === pid); return !!view; }, {
      message: 'the app\'s WebView', timeout: START_MS,
    }).toBe(true);
    // Listed as soon as its process has a WebView: attached to before that
    // has opened a page, Playwright can wait for good.
    await expect.poll(() => this.pages(pid), { message: 'the app\'s page, in its WebView', timeout: START_MS }).toContainEqual(expect.stringMatching(/./));
    return step('Playwright attaches to its page', () => this.within('its page', view.page()));
  }

  /** The address of each page in the WebView of `pid`: empty until it opens. */
  async pages(pid) {
    const socket = await this.within('its WebView', this.device.open(`localabstract:webview_devtools_remote_${pid}`));
    let said = '';
    const whole = new Promise((resolve) => {
      socket.on('data', (part) => {
        said += part;
        // In parts, and the connection may stay open: over once it's JSON.
        try { resolve(JSON.parse(said.slice(said.indexOf('\r\n\r\n')))); } catch { /* the rest is to come */ }
      });
    });
    await socket.write(Buffer.from('GET /json/list HTTP/1.1\r\nHost: localhost\r\n\r\n'));
    const listed = await this.within('its WebView\'s pages', whole);
    await socket.close();
    return listed.filter((target) => target.type === 'page').map((page) => page.url);
  }

  /** Left for the home screen, then closed as Android closes an app there:
   *  no warning. */
  async close() {
    await this.shell('input keyevent KEYCODE_HOME');
    // Android ends none before it's stopped. Its sign-in is saved as it's
    // paused, which takes the WebView a moment more.
    const activity = `dumpsys activity activities | grep -A60 'Hist .*${PACKAGE}' | grep -m1 -o 'state=[A-Z]*'`;
    await expect.poll(() => this.shell(activity), { message: 'the app, out of sight' }).toBe('state=STOPPED');
    await this.shell(`am force-stop ${PACKAGE}`);
  }

  /** Left for the home screen and the phone locked, still running. */
  async lock() {
    await this.shell('input keyevent KEYCODE_HOME');
    await this.shell('input keyevent KEYCODE_SLEEP');
  }

  /** The phone woken, on the app again. */
  async unlock() {
    await this.shell('input keyevent KEYCODE_WAKEUP');
    await this.shell('wm dismiss-keyguard');
    await this.shell(`am start -W -n ${PACKAGE}/.MainActivity`);
  }

  /** Whether Android has the app's foreground service up: it keeps the app
   *  running out of sight. */
  async keptRunning() {
    return (await this.shell(`dumpsys activity services ${PACKAGE}`)).includes('isForeground=true');
  }

  /** What the lock screen has of the app's: `state=PLAYING(3)`, its title. */
  async lockScreen() {
    const said = await this.shell('dumpsys media_session');
    const [, own = ''] = said.split(`package=${PACKAGE}`);
    return own.split('package=')[0];
  }

  /** Whether its window is popped out over the others. */
  async poppedOut() {
    return /mWindowingMode=pinned|windowingMode=pinned|mode=pinned/.test(await this.shell(`dumpsys activity activities | grep -A12 '${PACKAGE}'`));
  }

  /** The phone's night mode, on or off. */
  async night(on) {
    await this.shell(`cmd uimode night ${on ? 'yes' : 'no'}`);
  }

  async evidence() {
    return [
      ['screen.png', 'image/png', await this.within('the screen', this.device.screenshot())],
      ['logcat.txt', 'text/plain', await this.shell('logcat -d')],
    ];
  }
}

/** The emulator, for every test of a worker. */
export async function device(use) {
  const [host, port] = (process.env.E2E_ADB || '127.0.0.1:5037').split(':');
  const adb = new Adb(host, Number(port));
  const found = await emulator(await adb.open());
  await use(found);
  await found.close();
  await adb.close();
}
