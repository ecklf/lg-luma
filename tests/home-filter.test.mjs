import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

const script = await fs.readFile(new URL('../tv/home-filter.js', import.meta.url), 'utf8');

// LG's compositor filter context: luna calls, a timer, and subscriptions the test drives.
function compositor({ window = false, inputOverride = true, source = script } = {}) {
  const calls = [];
  const splashes = [];
  const subscriptions = {};
  const prepares = [];
  const timers = [];
  const context = vm.createContext({
    JSON,
    console: { warn() {} },
    KeyPolicy: { NextPolicy: 0, Accepted: 1 },
    Qt: {
      createQmlObject(qml, parent) {
        const splash = { qml, parent, opacity: 1, destroyed: false };
        splash.destroy = () => (splash.destroyed = true);
        splashes.push(splash);
        return splash;
      },
    },
    ...(window ? { compositorWindow: { contentItem: 'compositor root' } } : {}),
    genericTimer: { set: (ms, fn) => timers.push([ms, fn]) },
    lunaCall: {
      send(service, method, payload, callback) {
        if (method === '/prepare') prepares.push(callback);
        else if (method === '/setSystemSettings')
          calls.push(`lastInputApp ${JSON.parse(payload).settings.lastInputApp}`);
        else calls.push(`${method} ${JSON.parse(payload).id}`);
      },
      subscribe(service, method, payload, callback) {
        subscriptions[method] = callback;
      },
    },
  });
  vm.runInContext(source, context);
  context.lumaHomeInputOverride = inputOverride;
  context.init();
  const emit = (method, value) => subscriptions[method](JSON.stringify(value));
  return {
    context,
    calls,
    prepares,
    timers,
    splashes,
    shown: () => splashes.filter((splash) => splash.opacity === 1 && !splash.destroyed).length,
    boot: (done) => emit('/getBootStatus', { returnValue: true, signals: { 'boot-done': done } }),
    front: (appId) => emit('/getForegroundAppInfo', { returnValue: true, appId }),
    lastInput: (id) =>
      emit('/getSystemSettings', { returnValue: true, settings: { lastInputApp: id } }),
    early: (ok) => prepares.at(-1)(JSON.stringify({ returnValue: ok, exitCode: ok ? 0 : 1 })),
  };
}

test('a cold boot asks luma-early to mount Luma and then opens Home', () => {
  const tv = compositor();
  tv.boot(false);
  tv.front('');
  assert.equal(tv.prepares.length, 1);
  assert.deepEqual(tv.calls, []);
  tv.early(true);
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
});

test('a running TV never takes the screen when the filter is reloaded', () => {
  const tv = compositor({ window: true });
  tv.boot(true);
  tv.front('youtube.leanback.v4');
  assert.equal(tv.prepares.length, 0);
  assert.deepEqual(tv.calls, []);
  assert.equal(tv.shown(), 0);
  assert.ok(!tv.timers.some(([ms]) => ms === 10000));
});

test('luma-early is asked again on a timer until it answers', () => {
  const tv = compositor();
  tv.boot(false);
  tv.timers[0][1]();
  assert.equal(tv.prepares.length, 2);
  tv.early(true);
  tv.timers.find(([ms]) => ms === 1500)[1]();
  assert.equal(tv.prepares.length, 2);
});

test('a failed mount leaves the boot to the Homebrew hook', () => {
  const tv = compositor();
  tv.boot(false);
  tv.early(false);
  assert.deepEqual(tv.calls, []);
});

test('Home opens over Live TV, not over an app the owner opened, and at most twice', () => {
  const tv = compositor();
  tv.boot(false);
  tv.front('com.webos.app.livetv');
  tv.early(true);
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
  tv.timers.find(([ms]) => ms === 8000)[1]();
  assert.equal(tv.calls.length, 2);
  tv.timers
    .filter(([ms]) => ms === 8000)
    .at(-1)[1]();
  assert.equal(tv.calls.length, 2);

  const owner = compositor();
  owner.boot(false);
  owner.front('netflix');
  owner.early(true);
  assert.deepEqual(owner.calls, []);
});

test('Home opens when Live TV replaces the snapshot Home after the mount is ready', () => {
  const tv = compositor();
  tv.boot(false);
  tv.front('com.webos.app.home');
  tv.early(true);
  assert.deepEqual(tv.calls, []);
  tv.front('com.webos.app.livetv');
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
});

test('once Home was shown, later inputs and retries leave the owner alone', () => {
  const tv = compositor();
  tv.boot(false);
  tv.front('');
  tv.early(true);
  tv.front('com.webos.app.home');
  tv.front('com.webos.app.hdmi1');
  tv.timers.find(([ms]) => ms === 8000)[1]();
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
});

test('keys pass through unchanged', () => {
  const tv = compositor();
  assert.equal(tv.context.lumaHomeKey(1, true, false), 0);
});

test('an app in front points Back/Exit at Home, once', () => {
  const tv = compositor();
  tv.boot(true);
  tv.lastInput('com.webos.app.livetv');
  tv.front('youtube.leanback.v4');
  tv.front('netflix');
  assert.deepEqual(tv.calls, ['lastInputApp com.webos.app.home']);
});

test('an input in front keeps its own lastInputApp', () => {
  const tv = compositor();
  tv.boot(true);
  tv.front('com.webos.app.hdmi1');
  tv.lastInput('com.webos.app.hdmi1');
  assert.deepEqual(tv.calls, []);
});

test('lastInputApp is only written once the settings service has answered', () => {
  const tv = compositor();
  tv.boot(true);
  tv.front('youtube.leanback.v4');
  assert.deepEqual(tv.calls, []);
  tv.lastInput('com.webos.app.livetv');
  assert.deepEqual(tv.calls, ['lastInputApp com.webos.app.home']);
});

test('a cold boot shows the loading screen on the compositor window until Luma is in front', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  tv.front('');
  assert.equal(tv.shown(), 1);
  assert.equal(tv.splashes[0].parent, 'compositor root');
  assert.match(tv.splashes[0].qml, /file:\/\/\/var\/lib\/luma-home\/boot-logo\.png/);
  tv.front('');
  assert.equal(tv.splashes.length, 1);
  tv.early(true);
  assert.equal(tv.shown(), 1);
  tv.front('com.webos.app.home');
  assert.equal(tv.shown(), 0);
  tv.timers.find(([ms]) => ms === 500)[1]();
  assert.equal(tv.splashes[0].destroyed, true);
});

// #419: the snapshot's LG Home and Live TV came to the front before Luma, each ending the loading
// screen early, so LG's screen flashed between Luma's mark and Luma.
test('the loading screen stays over the snapshot Home and Live TV until Luma is in front', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  tv.front('');
  tv.front('com.webos.app.home');
  assert.equal(tv.shown(), 1);
  tv.early(true);
  assert.equal(tv.shown(), 1);
  tv.front('com.webos.app.livetv');
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
  assert.equal(tv.shown(), 1);
  tv.front('com.webos.app.home');
  assert.equal(tv.shown(), 0);
});

test('Luma in front without a launch from the filter ends the loading screen', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  tv.front('');
  tv.early(true);
  tv.front('com.webos.app.livetv');
  tv.front('com.webos.app.home');
  assert.equal(tv.shown(), 0);
});

test('an app the owner chose or a failed mount ends the loading screen', () => {
  const owner = compositor({ window: true });
  owner.boot(false);
  owner.front('');
  owner.front('netflix');
  assert.equal(owner.shown(), 0);

  const failed = compositor({ window: true });
  failed.boot(false);
  failed.front('');
  failed.front('com.webos.app.livetv');
  assert.equal(failed.shown(), 1);
  failed.early(false);
  assert.equal(failed.shown(), 0);
});

test('the loading screen ends 10 s after luma-early settled, even if Luma never appears', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  tv.front('');
  tv.front('com.webos.app.home');
  tv.early(true);
  assert.equal(tv.shown(), 1);
  tv.timers.find(([ms]) => ms === 10000)[1]();
  assert.equal(tv.shown(), 0);

  // luma-early never answers: the Homebrew hook takes over at ~50 s.
  const silent = compositor({ window: true });
  silent.boot(false);
  silent.front('');
  silent.front('com.webos.app.livetv');
  for (let i = 0; i < 30; i++)
    silent.timers
      .filter(([ms]) => ms === 1500)
      .at(-1)[1]();
  assert.equal(silent.prepares.length, 30);
  assert.equal(silent.shown(), 1);
  silent.timers.find(([ms]) => ms === 10000)[1]();
  assert.equal(silent.shown(), 0);
});

test('boot-done bounds the loading screen when luma-early never answers', () => {
  for (const appId of ['com.webos.app.livetv', 'com.webos.app.home']) {
    const tv = compositor({ window: true });
    tv.boot(false);
    tv.front(appId);
    assert.equal(tv.shown(), 1);
    assert.equal(tv.prepares.length, 1);

    // Boot completes before the retry limit. A fallback Home can still arrive without an
    // early-ready reply, so its app id alone cannot distinguish it from the snapshot's Home.
    tv.boot(true);
    tv.front('com.webos.app.home');
    tv.timers.find(([ms]) => ms === 1500)[1]();
    tv.boot(true);
    assert.equal(tv.prepares.length, 1);
    assert.deepEqual(tv.calls, []);
    const settled = tv.timers.filter(([ms]) => ms === 10000);
    assert.equal(settled.length, 1, 'Stopped preparation must arm exactly one settle timer');
    assert.equal(tv.shown(), 1);
    settled[0][1]();
    assert.equal(tv.shown(), 0, 'Fallback Home must not stay covered until the 90 s limit');
    tv.front('');
    assert.equal(tv.splashes.length, 1, 'A dismissed loading screen must not be recreated');
  }
});

test('Live TV ends the loading screen once Home was launched twice without appearing', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  tv.front('com.webos.app.livetv');
  tv.early(true);
  tv.timers.find(([ms]) => ms === 8000)[1]();
  assert.equal(tv.calls.length, 2);
  tv.front('');
  tv.front('com.webos.app.livetv');
  assert.equal(tv.shown(), 0);
});

test('the loading screen can be turned off', () => {
  const line = 'var lumaHomeLoadingScreen = true;';
  assert.ok(script.includes(line));
  const tv = compositor({
    window: true,
    source: script.replace(line, 'var lumaHomeLoadingScreen = false;'),
  });
  tv.boot(false);
  tv.front('');
  assert.equal(tv.splashes.length, 0);
  assert.equal(tv.prepares.length, 1);
  tv.early(true);
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
});

test('any key ends the loading screen and passes through', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  assert.equal(tv.context.lumaHomeKey(1, true, false), 0);
  assert.equal(tv.shown(), 0);
  tv.front('');
  assert.equal(tv.splashes.length, 1);
});

test('no loading screen on a running TV or without the compositor window', () => {
  const running = compositor({ window: true });
  running.boot(true);
  running.front('');
  const plain = compositor();
  plain.boot(false);
  plain.front('');
  assert.equal(running.splashes.length + plain.splashes.length, 0);
  assert.equal(plain.prepares.length, 1);
});

test('the loading screen ends after 90 s at the latest', () => {
  const tv = compositor({ window: true });
  tv.boot(false);
  tv.timers.find(([ms]) => ms === 90000)[1]();
  assert.equal(tv.shown(), 0);
});

test('a QML creation failure does not interrupt early Home launch or key delivery', () => {
  const tv = compositor({ window: true });
  tv.context.Qt.createQmlObject = () => {
    throw new Error('QML context unavailable');
  };
  tv.boot(false);
  tv.front('');
  assert.equal(tv.prepares.length, 1);
  tv.early(true);
  assert.deepEqual(tv.calls, ['/launch com.webos.app.home']);
  assert.equal(tv.context.lumaHomeKey(1, true, false), 0);
  assert.equal(tv.shown(), 0);
});

test('ordinary Home takeover never overrides Back/Exit', () => {
  const tv = compositor({ inputOverride: false });
  tv.boot(true);
  tv.lastInput('com.webos.app.hdmi2');
  tv.front('netflix');
  assert.deepEqual(tv.calls, []);
});

test('with fullhome selected, the filter launches and recognizes fullhome', () => {
  const line = "var lumaHomeTarget = 'com.webos.app.home';";
  assert.ok(script.includes(line));
  const tv = compositor({
    source: script.replace(line, "var lumaHomeTarget = 'com.webos.app.fullhome';"),
  });
  tv.boot(false);
  tv.front('com.webos.app.livetv');
  tv.early(true);
  assert.deepEqual(tv.calls, ['/launch com.webos.app.fullhome']);
  tv.front('com.webos.app.fullhome');
  tv.front('com.webos.app.hdmi1');
  tv.timers.find(([ms]) => ms === 8000)[1]();
  assert.deepEqual(tv.calls, ['/launch com.webos.app.fullhome']);
});
