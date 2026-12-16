import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';
import { createHash } from 'node:crypto';
import { clampPosition, pictureInPicture } from '../assets/web-access/pip.js';

const source = await fs.readFile(new URL('../assets/web-access/app.js', import.meta.url), 'utf8');
const between = (start, end) => source.slice(source.indexOf(start), source.indexOf(end));

test('PiP bounds account for small and zoomed viewports', () => {
  const view = { left: 20, top: 50, width: 390, height: 700 };
  assert.deepEqual(clampPosition(-100, -100, 224, 170, view), { x: 28, y: 58 });
  assert.deepEqual(clampPosition(900, 900, 224, 170, view), { x: 178, y: 572 });
  assert.deepEqual(clampPosition(50, 80, 224, 170, view), { x: 50, y: 80 });
});

test('PiP moves with pointer or keyboard, resizes and closes without invoking TV controls', () => {
  const old = Object.fromEntries(
    ['window', 'innerWidth', 'innerHeight', 'requestAnimationFrame', 'cancelAnimationFrame'].map(
      (key) => [key, globalThis[key]],
    ),
  );
  const node = () => ({
    listeners: {},
    style: { setProperty() {} },
    hidden: false,
    classList: {
      values: new Set(),
      add(key) {
        this.values.add(key);
      },
      remove(key) {
        this.values.delete(key);
      },
      toggle(key) {
        if (this.values.has(key)) {
          this.values.delete(key);
          return false;
        }
        this.values.add(key);
        return true;
      },
    },
    addEventListener(name, fn) {
      this.listeners[name] = fn;
    },
    setAttribute() {},
    setPointerCapture() {},
    hasPointerCapture() {
      return false;
    },
    getBoundingClientRect() {
      return { width: 224, height: 170 };
    },
  });
  try {
    const listeners = {};
    globalThis.window = {
      addEventListener: (key, fn) => {
        listeners[key] = fn;
      },
    };
    globalThis.innerWidth = 390;
    globalThis.innerHeight = 844;
    globalThis.requestAnimationFrame = (fn) => {
      fn();
      return 1;
    };
    globalThis.cancelAnimationFrame = () => {};
    const panel = node(),
      handle = node(),
      size = node(),
      close = node();
    let closed = false;
    const pip = pictureInPicture({
      panel,
      handle,
      size,
      close,
      onClose: () => {
        closed = true;
      },
    });
    pip.sync();
    assert.equal(panel.style.left, '150px');
    let stopped = false;
    handle.listeners.keydown({
      key: 'ArrowLeft',
      preventDefault() {},
      stopPropagation() {
        stopped = true;
      },
    });
    assert.equal(panel.style.left, '140px');
    assert.equal(stopped, true);
    handle.listeners.pointerdown({
      isPrimary: true,
      button: 0,
      pointerId: 1,
      clientX: 100,
      clientY: 100,
    });
    handle.listeners.pointermove({ pointerId: 1, clientX: -1000, clientY: -1000 });
    assert.equal(panel.style.left, '8px');
    assert.equal(panel.style.top, '8px');
    handle.listeners.pointercancel();
    assert.equal(panel.classList.values.has('dragging'), false);
    size.listeners.click();
    assert.equal(panel.classList.values.has('expanded'), true);
    globalThis.innerWidth = 250;
    listeners.resize();
    assert.equal(panel.style.left, '8px');
    close.listeners.click();
    assert.equal(closed, true);
  } finally {
    for (const [key, value] of Object.entries(old)) {
      if (value === undefined) delete globalThis[key];
      else globalThis[key] = value;
    }
  }
});

test('liquidGL is pinned and unmodified and only enhances a non-sensitive decorative surface', async () => {
  const bytes = await fs.readFile(
    new URL('../assets/web-access/vendor/liquidGL.js', import.meta.url),
  );
  assert.equal(
    createHash('sha256').update(bytes).digest('hex'),
    '1025e58436096a8d66ba787fac840ebd2e211c29835cd4c356f4d268f58b8926',
  );
  const license = await fs.readFile(
    new URL('../assets/licenses/liquidGL.txt', import.meta.url),
    'utf8',
  );
  assert.match(license, /MIT License/);
  const code = await fs.readFile(new URL('../assets/web-access/glass.js', import.meta.url), 'utf8');
  const media = new Map(),
    events = {};
  let created = 0,
    destroyed = 0;
  const context = vm.createContext({
    matchMedia: (query) => {
      const item = {
        matches: false,
        addEventListener(_, fn) {
          this.change = fn;
        },
      };
      media.set(query, item);
      return item;
    },
    document: {
      visibilityState: 'visible',
      addEventListener: (key, fn) => {
        events[key] = fn;
      },
      documentElement: { classList: { add() {}, remove() {} } },
    },
    navigator: { connection: { saveData: false } },
    loadVendor: async () => {},
    window: {
      liquidGL: (options) => {
        assert.equal(options.snapshot, '#glass-backdrop');
        assert.equal(options.target, '.header-lens');
        assert.equal(options.content, false);
        assert.equal(options.tilt, false);
        created++;
        return {
          destroy: () => {
            destroyed++;
          },
        };
      },
    },
  });
  vm.runInContext(
    code
      .replace('export function', 'function')
      .replace("import('./vendor/liquidGL.js')", 'loadVendor()'),
    context,
  );
  vm.runInContext('syncGlass(true, true)', context);
  await new Promise(setImmediate);
  assert.equal(created, 0, 'reduced motion uses CSS');
  vm.runInContext('syncGlass(true, false)', context);
  await new Promise(setImmediate);
  assert.equal(created, 1);
  context.document.visibilityState = 'hidden';
  await events.visibilitychange();
  assert.equal(destroyed, 1);
  context.document.visibilityState = 'visible';
  context.navigator.connection.saveData = true;
  await events.visibilitychange();
  assert.equal(created, 1);
  context.navigator.connection.saveData = false;
  vm.runInContext('syncGlass(true, false); syncGlass(false, false)', context);
  await new Promise(setImmediate);
  assert.equal(created, 1, 'a late vendor load cannot start a hidden enhancement');
});

test('companion uses a local ambient glass backdrop, never the configured TV wallpaper', async () => {
  const html = await fs.readFile(
    new URL('../assets/web-access/index.html', import.meta.url),
    'utf8',
  );
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.doesNotMatch(html, /id="backdrop"/);
  assert.doesNotMatch(source, /element\('backdrop'\)/);
  assert.doesNotMatch(between('function render()', 'function show(view)'), /backgroundImage/);
  assert.doesNotMatch(css, /\.backdrop\b/);
  assert.match(css, /--glass:\s*rgba\(/);
  assert.match(html, /id="glass-backdrop"/);
  const glass = await fs.readFile(
    new URL('../assets/web-access/glass.js', import.meta.url),
    'utf8',
  );
  assert.match(glass, /snapshot: '#glass-backdrop'/);
  assert.match(glass, /content: false/);
  // Selecting and previewing wallpapers on the TV remains available.
  assert.match(source, /function wallpapers\(/);
});

test('handset keeps primary controls visible and secondary actions in accessible dialogs', async () => {
  const html = await fs.readFile(
    new URL('../assets/web-access/index.html', import.meta.url),
    'utf8',
  );
  const remote = html.slice(html.indexOf('id="remote"'), html.indexOf('id="settings-panel"'));
  for (const id of [
    'tv-inputs',
    'input-open',
    'input-menu',
    'remote-apps',
    'tv-keys',
    'key-mute',
    'tv-volume',
    'preview-toggle',
  ]) {
    assert.ok(remote.includes(`id="${id}"`), `${id} stays on the handset`);
  }
  for (const name of ['keyboard', 'sleep', 'power']) {
    assert.match(html, new RegExp(`<dialog id="${name}-dialog"`));
    assert.match(remote, new RegExp(`aria-controls="${name}-dialog"`));
  }
  assert.match(html, /id="preview-panel"[^>]*hidden/);
  assert.match(html, /aria-haspopup="menu"/);
  assert.doesNotMatch(html, /id="input-select"|sleep-button-label|keyboard-button-label/);
  for (const id of ['key-back', 'key-home', 'key-menu']) {
    assert.match(remote, new RegExp(`<button\\s+id="${id}"`));
  }
  assert.match(html, /id="category-label" class="sr-only"/);
  assert.match(html, /aria-controls="stage"/);
  assert.match(html, /id="view-toggle"/);
  assert.doesNotMatch(html, /id="keyboard-hint"|id="page-tabs"/);
  assert.doesNotMatch(html, /live-dot|preview-label/);
  assert.match(html, /id="reconnect"[^>]*hidden/);
  assert.match(source, /addEventListener\('keydown'/);
  assert.doesNotMatch(html, /id="remote-options-label"/);
  assert.match(source, /element\('tv-audio'\)\.hidden = !whole/);
});

function harness(confirm = () => true) {
  const elements = new Map();
  const documentListeners = {};
  const node = () => ({
    children: [],
    listeners: {},
    attributes: {},
    dataset: {},
    style: {},
    classList: { toggle() {} },
    append(...children) {
      this.children.push(...children);
    },
    replaceChildren(...children) {
      this.children = children;
    },
    setAttribute(name, value) {
      this.attributes[name] = value;
    },
    querySelector(selector) {
      if (selector === 'button') return this.children.find((child) => child.type === 'button');
      return this.children.find((child) => child.attributes['aria-current'] === 'page');
    },
    querySelectorAll(selector) {
      return this.children.filter((child) => selector === 'button' && child.type === 'button');
    },
    getBoundingClientRect() {
      return { left: 100, right: 340 };
    },
    contains(target) {
      return this === target || this.children.includes(target);
    },
    focus() {
      context.document.activeElement = this;
    },
    addEventListener(name, callback) {
      this.listeners[name] = callback;
    },
  });
  const calls = [];
  const context = vm.createContext({
    document: {
      createElement: node,
      querySelectorAll: () => [],
      body: { classList: { toggle() {} } },
      addEventListener: (name, callback) => {
        documentListeners[name] = callback;
      },
    },
    window: { addEventListener() {} },
    innerWidth: 390,
    confirm,
    element: (id) => {
      if (!elements.has(id)) elements.set(id, node());
      return elements.get(id);
    },
    state: {
      labels: {
        controlCenterPrivate: 'TV-only private settings',
        webAccess: 'Device Pairing',
        webAccessToggle: 'Web access',
        webAccessDisabled: 'Re-enable web access on the TV',
        tvRemote: 'Control the whole TV',
        guestWifi: 'Guest Wi-Fi',
      },
      settings: { web_access: true, tv_remote: false, guest_wifi: false },
      tvRemote: 'ready',
    },
    strings: {},
    queue: Promise.resolve(),
    message() {},
    apply(result) {
      context.state = result;
    },
    render() {},
    schedulePreview() {},
    load() {},
    closeRemoteDialogs() {},
    syncGlass() {},
    pip: { sync() {} },
    closeInputs() {},
    showAppKeys() {},
    startPairing() {
      context.state = undefined;
    },
    call: async (route, settings) => {
      calls.push({ route, settings });
      return { labels: context.state.labels, settings };
    },
  });
  vm.runInContext(
    between('function create(', 'function pickerRow(') +
      between('function controlCenterSection(', 'let tvInputAsked') +
      between('function group(', '// Build only the current tab.') +
      between('function change(key,', '/* ---------- Pairing ---------- */'),
    context,
  );
  return { context, calls, elements, documentListeners };
}

test('configuration choices use native selects and preserve typed values', () => {
  const { context } = harness();
  const selected = [];
  context.selected = (value) => selected.push(value);
  vm.runInContext(between('function choiceControl(', "// The TV's gradient row"), context);
  for (const choices of [
    [
      { value: false, label: '12-hour' },
      { value: true, label: '24-hour' },
    ],
    [
      { value: 'on', label: 'On' },
      { value: 'subtle', label: 'Subtle' },
      { value: 'off', label: 'Off' },
    ],
    [
      { value: 1, label: 'One' },
      { value: 2, label: 'Two' },
      { value: 3, label: 'Three' },
      { value: 4, label: 'Four' },
    ],
  ]) {
    context.choices = choices;
    const row = vm.runInContext(
      "choiceControl('Setting', 'setting', choices, choices[0].value, selected)",
      context,
    );
    const select = row.children[1].children[0];
    assert.equal(select.name, 'setting');
    assert.equal(select.attributes['aria-label'], 'Setting');
    assert.equal(select.children.length, choices.length);
    assert.equal(select.children[0].selected, true);
    select.value = JSON.stringify(choices[1].value);
    select.listeners.change();
    assert.equal(selected.at(-1), choices[1].value);
  }
  assert.doesNotMatch(source, /function segmentRow|choices\.length > 3/);
});

test('select styling reserves horizontal padding and caps desktop choice widths', async () => {
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.match(
    css,
    /@media \(min-width: 900px\)\s*{\s*\.picker\s*{\s*grid-template-columns: minmax\(0, 1fr\) minmax\(0, min\(48%, 220px\)\)/,
  );
  assert.match(css, /padding: 10px 38px 10px 16px/);
  assert.match(css, /\.select-control::after/);
});

test('connection failures show a reconnect prompt and successful responses hide it', async () => {
  const { context, elements } = harness();
  Object.assign(context, {
    TypeError,
    AbortController,
    setTimeout,
    clearTimeout,
    strings: {
      notConnected: 'Not connected',
      reconnect: 'Reconnect',
      offline: 'Offline',
      timeout: 'Timed out',
    },
    fetch: async () => {
      throw new TypeError('Network failure');
    },
  });
  vm.runInContext(between('function connectionStatus(', '// A readable default name'), context);
  await assert.rejects(vm.runInContext("call('api/settings')", context), /Offline/);
  assert.equal(elements.get('reconnect').hidden, false);
  assert.equal(elements.get('reconnect').textContent, 'Not connected · Reconnect');
  context.fetch = async () => ({ ok: true, json: async () => ({}) });
  await vm.runInContext("call('api/settings')", context);
  assert.equal(elements.get('reconnect').hidden, true);
  // A validation error is not a broken connection.
  context.fetch = async () => ({ ok: false, json: async () => ({ error: 'Invalid setting' }) });
  await assert.rejects(vm.runInContext("call('api/settings')", context), /Invalid setting/);
  assert.equal(elements.get('reconnect').hidden, true);
});

test('reconnect action avoids duplicate retries and clears its busy state', async () => {
  const { context, elements } = harness();
  let finish;
  let attempts = 0;
  context.load = () => {
    attempts++;
    return new Promise((resolve) => {
      finish = resolve;
    });
  };
  vm.runInContext(
    between("element('reconnect').addEventListener", "element('pair-form').addEventListener"),
    context,
  );
  const click = elements.get('reconnect').listeners.click;
  const pending = click();
  assert.equal(elements.get('reconnect').disabled, true);
  await click();
  assert.equal(attempts, 1);
  finish();
  await pending;
  assert.equal(elements.get('reconnect').disabled, false);
});

test('Remote navigation works without video and page changes only restart an opted-in preview', () => {
  const { context, elements } = harness();
  Object.assign(context, {
    remoteOpen: true,
    previewOnScreen: false,
    previewEnabled: false,
    previewError: '',
    tvReading: null,
    powerArmed: false,
    screen: { classList: { toggle() {} } },
    showInputs() {},
    showSleep() {},
    watchTv() {},
    localStorage: { setItem() {} },
    refreshPreview() {},
    stopPreview() {},
    closeRemoteDialogs() {},
  });
  const arrow = { disabled: true };
  context.element('remote').querySelectorAll = () => [arrow];
  vm.runInContext(
    between('function showRemote()', "element('view-toggle').addEventListener"),
    context,
  );
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('stage').hidden, false);
  assert.equal(elements.get('settings-panel').hidden, true);
  assert.equal(elements.get('preview-panel').hidden, true);
  assert.equal(arrow.disabled, false, 'navigation remains usable with the preview off');
  context.state.settings.tv_remote = true;
  context.state.tvRemote = 'unavailable';
  context.state.tvRemoteError = 'wss://127.0.0.1:3001: connect/upgrade: refused';
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('tv-remote-error').hidden, false);
  assert.match(elements.get('tv-remote-error').textContent, /connect\/upgrade/);
  context.state.settings.tv_remote = false;
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('tv-remote-error').hidden, true);
  context.previewError = 'Display capture helper failed: permission denied';
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('tv-remote-error').hidden, false);
  assert.match(elements.get('tv-remote-error').textContent, /permission denied/);
  assert.equal(elements.get('view-toggle').attributes['aria-controls'], 'settings-panel');
  vm.runInContext('openPage(false)', context);
  assert.equal(elements.get('stage').hidden, true);
  assert.equal(elements.get('settings-panel').hidden, false);
  assert.equal(elements.get('view-toggle').attributes['aria-controls'], 'stage');
  let previews = 0;
  context.refreshPreview = () => previews++;
  vm.runInContext('openPage(true)', context);
  assert.equal(elements.get('stage').hidden, false);
  assert.equal(elements.get('settings-panel').hidden, true);
  assert.equal(previews, 0);
  context.previewEnabled = true;
  vm.runInContext('openPage(true)', context);
  assert.equal(previews, 1);
  assert.match(
    source,
    /while \(state && remoteOpen && previewEnabled && document\.visibilityState === 'visible'\)/,
  );
});

test('TV display snapshots are live pictures but never enable Luma tap coordinates', async () => {
  const image = {
    classList: { add() {} },
    set src(value) {
      this.url = value;
    },
  };
  const behind = [];
  const context = vm.createContext({
    previewImage: image,
    previewUrl: '',
    previewFrame: '',
    previewOnScreen: false,
    previewError: 'previous error',
    previewGeneration: 0,
    Image: class {
      decode() {
        return Promise.resolve();
      }
    },
    screen: { parentElement: { classList: { toggle: (_, value) => behind.push(value) } } },
    strings: { preview: 'Live on your TV', previewBackground: 'Showing Luma Home' },
    URL: { createObjectURL: () => 'blob:frame', revokeObjectURL() {} },
    showRemote() {},
    element: () => ({}),
  });
  vm.runInContext(between('async function showFrame(', 'async function refreshPreview('), context);
  context.response = {
    headers: new Map([
      ['X-Luma-Frame', '123'],
      ['X-Luma-On-Screen', 'false'],
      ['X-Luma-Display', 'true'],
    ]),
    blob: async () => ({}),
  };
  await vm.runInContext('showFrame(response)', context);
  assert.equal(context.previewOnScreen, false);
  assert.equal(image.alt, 'Live on your TV');
  assert.equal(behind.at(-1), false);
  assert.equal(context.previewError, '');
  context.response.headers.set('X-Luma-Display', 'false');
  await vm.runInContext('showFrame(response)', context);
  assert.equal(image.alt, 'Showing Luma Home');
  assert.equal(behind.at(-1), true);
});

test('capture failures keep a bounded diagnostic for the information dialog', async () => {
  const context = vm.createContext({
    state: {},
    remoteOpen: true,
    previewRunning: false,
    previewFrame: '',
    previewUrl: '',
    previewError: '',
    previewEnabled: true,
    previewGeneration: 0,
    previewController: undefined,
    document: { visibilityState: 'visible' },
    AbortController,
    setTimeout,
    clearTimeout,
    fetch: async () => ({
      status: 503,
      json: async () => ({ error: 'capture denied '.repeat(200) }),
    }),
    clearPreview() {},
    showRemote() {},
    connectionStatus() {},
    startPairing() {},
    screen: { classList: { add() {}, remove() {} } },
    strings: { previewUnavailable: 'Preview unavailable' },
    element: () => ({}),
    sleep: async () => {
      context.remoteOpen = false;
    },
  });
  vm.runInContext(between('async function refreshPreview(', 'function stopPreview('), context);
  await vm.runInContext('refreshPreview()', context);
  assert.match(context.previewError, /^capture denied/);
  assert.equal(context.previewError.length, 1024);
});

test('hiding the preview during image decoding discards the frame and revokes its URL', async () => {
  let finish;
  const revoked = [];
  const context = vm.createContext({
    previewGeneration: 0,
    previewImage: {},
    Image: class {
      decode() {
        return new Promise((resolve) => {
          finish = resolve;
        });
      }
    },
    URL: { createObjectURL: () => 'blob:late', revokeObjectURL: (url) => revoked.push(url) },
    response: { headers: new Map(), blob: async () => ({}) },
  });
  vm.runInContext(between('async function showFrame(', 'async function refreshPreview('), context);
  const pending = vm.runInContext('showFrame(response)', context);
  await new Promise(setImmediate);
  context.previewGeneration++;
  finish();
  await pending;
  assert.deepEqual(revoked, ['blob:late']);
  assert.equal(context.previewImage.src, undefined);
});

test('preview stays idle by default and hiding it aborts and discards an in-flight response', async () => {
  let respond;
  let signal;
  let requests = 0;
  let cleared = 0;
  const context = vm.createContext({
    state: {},
    remoteOpen: true,
    previewRunning: false,
    previewEnabled: false,
    previewGeneration: 0,
    previewController: undefined,
    previewFrame: '',
    document: { visibilityState: 'visible' },
    AbortController,
    setTimeout,
    clearTimeout,
    element: () => ({ addEventListener() {} }),
    pictureInPicture: () => ({ sync() {} }),
    clearPreview() {
      cleared++;
    },
    showRemote() {},
    fetch: (_, options) => {
      requests++;
      signal = options.signal;
      return new Promise((resolve) => {
        respond = resolve;
      });
    },
    showFrame() {
      assert.fail('hidden preview must not display late frames');
    },
  });
  vm.runInContext(between('async function refreshPreview(', '// A change made here'), context);
  await vm.runInContext('refreshPreview()', context);
  assert.equal(requests, 0);
  context.previewEnabled = true;
  const pending = vm.runInContext('refreshPreview()', context);
  assert.equal(requests, 1);
  vm.runInContext('setPreview(false)', context);
  assert.equal(signal.aborted, true);
  assert.equal(cleared, 1);
  respond({ status: 200 });
  await pending;
  assert.equal(context.previewRunning, false);
  assert.equal(requests, 1);
});

test('input button menu supports keyboard navigation, selection and dismissal without rebuilding during polling', () => {
  const { context, elements, calls, documentListeners } = harness();
  context.state.inputs = [
    { id: 'hdmi1', name: 'Console', port: 'HDMI 1' },
    { id: 'hdmi2', name: '', port: 'HDMI 2' },
  ];
  const launches = [];
  context.launch = (id) => launches.push(id);
  context.document.querySelectorAll = () => [];
  context.element('input-menu').hidden = true;
  vm.runInContext(between('function showInputs()', 'function closeRemoteDialogs()'), context);
  vm.runInContext('showInputs()', context);
  const button = elements.get('input-open');
  const menu = elements.get('input-menu');
  const options = menu.children;
  assert.equal(options.length, 2);
  button.listeners.click();
  assert.equal(menu.hidden, false);
  assert.equal(context.document.activeElement, options[0]);
  vm.runInContext('showInputs()', context);
  assert.equal(menu.children, options, 'TV state polling must not disturb the open menu');
  assert.deepEqual(launches, []);
  const event = (key) => ({ key, preventDefault() {}, stopPropagation() {} });
  menu.listeners.keydown(event('ArrowDown'));
  assert.equal(context.document.activeElement, options[1]);
  options[1].listeners.click();
  assert.deepEqual(launches, ['hdmi2']);
  assert.equal(menu.hidden, true);
  assert.equal(context.document.activeElement, button);
  button.listeners.click();
  menu.listeners.keydown(event('Escape'));
  assert.equal(menu.hidden, true);
  assert.equal(button.attributes['aria-expanded'], 'false');
  button.listeners.click();
  documentListeners.pointerdown({ target: {} });
  assert.equal(menu.hidden, true, 'outside clicks dismiss the dropdown');
  assert.deepEqual(launches, ['hdmi2']);
  assert.equal(calls.length, 0);
});

test('app keys only launch resolved IDs, preserve focus across polling and use bundled vector logos', () => {
  const { context, elements } = harness();
  context.state.remoteApps = [
    { key: 'netflix', title: 'Netflix', id: 'netflix', logo: 'netflix' },
    { key: 'alexa', title: 'Alexa', id: null, logo: null },
  ];
  const launches = [];
  context.launch = (id) => launches.push(id);
  vm.runInContext(between('function showAppKeys()', 'function closeRemoteDialogs()'), context);
  vm.runInContext('showAppKeys()', context);
  const holder = elements.get('remote-apps');
  const buttons = holder.children;
  assert.equal(buttons.length, 2);
  assert.equal(buttons[0].attributes['aria-label'], 'Netflix');
  assert.equal(buttons[0].children[0].src, 'remote-logo/netflix.svg');
  assert.equal(buttons[1].disabled, true);
  assert.equal(buttons[1].listeners.click, undefined);
  buttons[0].listeners.click();
  assert.deepEqual(launches, ['netflix']);
  vm.runInContext('showAppKeys()', context);
  assert.equal(holder.children, buttons);
});

test('settings reserve scrollbar space and the category label is not a visible heading', async () => {
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.match(css, /html\s*\{[^}]*scrollbar-gutter:\s*stable/s);
  assert.match(css, /html\s*\{[^}]*overflow-y:\s*scroll/s);
  assert.match(css, /\.panel\s*\{[^}]*width:\s*min\(1100px,\s*100%\)/s);
  assert.match(css, /\.status\s*\{[^}]*position:\s*fixed/s);
});

test('power stays behind its dialog, requires confirmation, and resets when dismissed', () => {
  const { context, elements } = harness();
  const commands = [];
  const open = context.element('power-open');
  const dialog = context.element('power-dialog');
  const done = context.element('power-done');
  open.dataset.dialog = 'power-dialog';
  dialog.id = 'power-dialog';
  dialog.open = false;
  dialog.showModal = () => {
    dialog.open = true;
  };
  dialog.close = () => {
    dialog.open = false;
    dialog.listeners.close();
  };
  done.closest = () => dialog;
  context.document.querySelectorAll = (selector) => {
    if (selector === '[data-dialog]') return [open];
    if (selector === '[data-close-dialog]') return [done];
    if (selector === '.remote-dialog[open]') return dialog.open ? [dialog] : [];
    return [];
  };
  Object.assign(context, {
    press: (key) => commands.push(key),
    setTimeout: () => 1,
    clearTimeout() {},
  });
  context.state.settings.tv_remote = true;
  context.state.labels.powerOff = 'Power off';
  vm.runInContext(
    between('function closeRemoteDialogs()', "// The TV's volume and picture state") +
      between('// Turning the TV off from a phone', "element('tv-text').addEventListener"),
    context,
  );
  open.listeners.click();
  assert.equal(dialog.open, true);
  elements.get('key-power').listeners.click();
  assert.deepEqual(commands, []);
  done.listeners.click();
  assert.equal(dialog.open, false);
  assert.equal(open.attributes['aria-expanded'], 'false');
  open.listeners.click();
  elements.get('key-power').listeners.click();
  assert.deepEqual(commands, [], 'closing the menu must disarm the previous confirmation');
  elements.get('key-power').listeners.click();
  assert.deepEqual(commands, ['power']);
  assert.equal(dialog.open, false);
  context.state.tvRemote = 'unavailable';
  open.listeners.click();
  assert.equal(dialog.open, false);
});

test('desktop sidebar and mobile select share categories, selection and persistence', () => {
  const { context, elements } = harness();
  const saved = [];
  Object.assign(context, {
    tab: 'general',
    sections: () => ({ general: () => [], controlCenter: () => [] }),
    localStorage: { setItem: (key, value) => saved.push([key, value]) },
  });
  Object.assign(context.state.labels, {
    settings: 'Settings',
    general: 'General',
    controlCenter: 'Control Center',
  });
  vm.runInContext(between('// Desktop sidebar and mobile select', 'function render()'), context);
  context.render = () => vm.runInContext('renderCategories(sections())', context);
  context.render();
  const sidebar = elements.get('tabs');
  const select = elements.get('category-select');
  assert.deepEqual(
    sidebar.children.map((item) => item.textContent),
    ['General', 'Control Center'],
  );
  assert.deepEqual(
    select.children.map((item) => item.value),
    ['general', 'controlCenter'],
  );
  select.listeners.change({ target: { value: 'controlCenter' } });
  assert.equal(context.tab, 'controlCenter');
  assert.equal(sidebar.children[1].attributes['aria-current'], 'page');
  assert.equal(select.children[1].selected, true);
  sidebar.children[0].listeners.click();
  assert.equal(context.tab, 'general');
  assert.equal(select.children[0].selected, true);
  assert.deepEqual(saved, [
    ['luma-tab', 'controlCenter'],
    ['luma-tab', 'general'],
  ]);
  vm.runInContext("selectCategory('missing')", context);
  assert.equal(context.tab, 'general');
});

function pairingDialogHarness() {
  const result = harness();
  const { context } = result;
  const dialog = context.element('pairing-info');
  dialog.showModal = () => {
    dialog.open = true;
  };
  dialog.close = () => {
    dialog.open = false;
  };
  vm.runInContext(
    between('function show(view)', 'function apply(result)') +
      between(
        "element('pairing-info-open').addEventListener",
        '// Settings changed with the remote',
      ),
    context,
  );
  context.startPairing = () => {
    context.state = undefined;
    vm.runInContext("show('pair')", context);
  };
  return result;
}

test('remote keyboard shortcuts leave dialog interaction to the browser', () => {
  let handler;
  let dialogOpen = true;
  let menuOpen = false;
  const keys = [];
  const context = vm.createContext({
    state: {},
    remoteOpen: true,
    element: () => ({ hidden: !menuOpen }),
    document: {
      addEventListener: (_name, callback) => {
        handler = callback;
      },
      querySelector: () => dialogOpen,
    },
    press: (key) => keys.push(key),
  });
  vm.runInContext(
    between('// On a computer the keyboard works too', '/* ---------- Controls ---------- */'),
    context,
  );
  let prevented = false;
  const event = {
    key: 'Escape',
    target: {},
    preventDefault: () => {
      prevented = true;
    },
  };
  handler(event);
  assert.deepEqual(keys, []);
  assert.equal(prevented, false);
  dialogOpen = false;
  handler({ ...event, key: 'Enter', target: { closest: (selector) => selector === 'button' } });
  assert.deepEqual(keys, []);
  handler({ ...event, key: 'ArrowUp' });
  assert.deepEqual(keys, ['up']);
  assert.equal(prevented, true);
  menuOpen = true;
  handler({ ...event, key: 'ArrowDown' });
  assert.deepEqual(keys, ['up'], 'menu arrows must not also navigate the TV');
});

test('pairing info opens only for paired devices and closes when access ends', async () => {
  const { context, elements, calls } = pairingDialogHarness();
  vm.runInContext("show('app')", context);
  assert.equal(elements.get('pairing-info-open').hidden, false);
  elements.get('pairing-info-open').listeners.click();
  assert.equal(elements.get('pairing-info').open, true);
  elements.get('pairing-info-close').listeners.click();
  assert.equal(elements.get('pairing-info').open, false);
  elements.get('pairing-info-open').listeners.click();
  await elements.get('forget').listeners.click();
  assert.equal(calls[0].route, 'api/forget');
  assert.equal(elements.get('pairing-info').open, false);
  assert.equal(elements.get('pairing-info-open').hidden, true);
  assert.equal(elements.get('forget').disabled, false);
  elements.get('pairing-info-open').listeners.click();
  assert.equal(elements.get('pairing-info').open, false);
});

test('unpair failures remain visible inside the dialog and allow retry', async () => {
  const { context, elements } = pairingDialogHarness();
  context.call = async () => {
    throw new Error('Try again');
  };
  elements.get('pairing-info-open').listeners.click();
  await elements.get('forget').listeners.click();
  assert.equal(elements.get('pairing-info').open, true);
  assert.equal(elements.get('pairing-info-error').hidden, false);
  assert.equal(elements.get('pairing-info-error').textContent, 'Try again');
  assert.equal(elements.get('forget').disabled, false);
});

test('Control Center groups the three non-secret switches, not credential fields', () => {
  const { context } = harness();
  const groups = vm.runInContext('controlCenterSection()', context);
  const inputs = [];
  const visit = (item) => {
    if (item.type === 'checkbox') inputs.push(item);
    for (const child of item.children ?? []) visit(child);
  };
  groups.forEach(visit);
  assert.equal(groups.length, 3);
  assert.deepEqual(
    inputs.map((input) => input.checked),
    [true, false, false],
  );
  // The actual tab map includes Control Center immediately after General.
  const tabs = source.slice(
    source.indexOf('function sections()'),
    source.indexOf('function selectCategory('),
  );
  assert.match(tabs, /controlCenter: controlCenterSection,\s+apps:/);
  const system = between('function systemSection(', 'function controlCenterSection(');
  assert.doesNotMatch(system, /toggleRow\('tv_remote'/);
});

test('cancelling web access shutdown restores the switch without a request', async () => {
  const { context, calls } = harness(() => false);
  const row = vm.runInContext("toggleRow('web_access', 'Web access')", context);
  const input = row.children[1].children[0];
  input.checked = false;
  input.listeners.change();
  await context.queue;
  assert.equal(input.checked, true);
  assert.equal(calls.length, 0);
});

test('each Control Center switch uses an explicit settings route', async () => {
  for (const key of ['web_access', 'tv_remote', 'guest_wifi']) {
    const { context, calls } = harness();
    vm.runInContext(`change('${key}', true)`, context);
    await context.queue;
    assert.equal(calls[0].route, `api/settings?change=${key}`);
    assert.equal(calls[0].settings[key], true);
  }
});

test('confirmed shutdown hides the pairing form and skips queued changes', async () => {
  const { context, calls, elements } = harness();
  const row = vm.runInContext("toggleRow('web_access', 'Web access')", context);
  const input = row.children[1].children[0];
  input.checked = false;
  input.listeners.change();
  vm.runInContext("change('guest_wifi', true)", context);
  await context.queue;
  assert.equal(context.state, undefined);
  assert.equal(elements.get('pair-form').hidden, true);
  assert.equal(elements.get('pair-intro').textContent, 'Re-enable web access on the TV');
  assert.equal(calls.length, 1);
});

test('ordinary settings retain their existing route', async () => {
  const { context, calls } = harness();
  vm.runInContext("change('hour_24', true)", context);
  await context.queue;
  assert.equal(calls[0].route, 'api/settings');
});
