import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';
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
    pip.sync(true);
    assert.equal(panel.classList.values.has('dragging'), false);
    handle.listeners.pointerdown({ isPrimary: true, button: 0, pointerId: 2 });
    assert.equal(panel.classList.values.has('dragging'), false);
    handle.listeners.keydown({ key: 'ArrowRight' });
    assert.equal(panel.style.left, '8px');
    pip.sync(false);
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

test('companion keeps plain dark styling without liquidGL or a wallpaper backdrop', async () => {
  const html = await fs.readFile(
    new URL('../assets/web-access/index.html', import.meta.url),
    'utf8',
  );
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.doesNotMatch(html, /id="backdrop"/);
  assert.doesNotMatch(source, /element\('backdrop'\)/);
  assert.doesNotMatch(between('function render()', 'function show(view)'), /backgroundImage/);
  assert.doesNotMatch(css, /\.backdrop\b/);
  assert.match(css, /--glass:\s*#191c20/);
  assert.doesNotMatch(html, /glass-backdrop|glass-lens/);
  assert.doesNotMatch(source, /syncGlass|liquidGL|glass\.js/);
  assert.doesNotMatch(css, /\.ambient/);
  assert.match(css, /\.pip\s*\{[^}]*background:\s*var\(--glass\)/s);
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
  const top = remote.slice(
    remote.indexOf('class="remote-top"'),
    remote.indexOf('class="remote-actions"'),
  );
  const navigation = remote.match(/<div class="remote-side">(.*?)<\/div>/s)[1];
  const keys = (row) => Array.from(row.matchAll(/data-key="([^"]+)"/g), ([, key]) => key);
  assert.deepEqual(keys(top), ['quick', 'advanced']);
  assert.deepEqual(keys(navigation), ['menu', 'switcher', 'back', 'home']);
  for (const key of [...keys(top), ...keys(navigation)]) {
    assert.match(
      remote,
      new RegExp(
        `<button\\s+id="key-${key}"[^>]*data-key="${key}"[^>]*>\\s*<svg[^>]*aria-hidden="true"`,
      ),
    );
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

function harness(confirm = () => true, respond = null) {
  const elements = new Map();
  const documentListeners = {};
  const node = () => ({
    children: [],
    listeners: {},
    className: '',
    textContent: '',
    attributes: {},
    dataset: {},
    style: {
      setProperty(name, value) {
        this[name] = value;
      },
    },
    classList: { toggle() {} },
    append(...children) {
      this.children.push(...children);
    },
    prepend(...children) {
      this.children.unshift(...children);
    },
    replaceChildren(...children) {
      this.children = children;
    },
    setAttribute(name, value) {
      this[name] = value;
      this.attributes[name] = value;
    },
    getAttribute(name) {
      return this.attributes[name] ?? null;
    },
    querySelector(selector) {
      if (selector === 'button') return this.children.find((child) => child.type === 'button');
      if (selector === 'select' || selector === 'input') return this.children[1].children[0];
      return this.children.find((child) => child.attributes['aria-current'] === 'page');
    },
    querySelectorAll(selector) {
      return this.children.filter((child) => selector === 'button' && child.type === 'button');
    },
    getBoundingClientRect() {
      return { left: 100, right: 340, top: 100, bottom: 144, height: 44 };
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
  const messages = [];
  const context = vm.createContext({
    document: {
      createElementNS(namespace, tag) {
        assert.equal(namespace, 'http://www.w3.org/2000/svg');
        return { ...node(), tagName: tag };
      },
      createElement(tag) {
        const control = node();
        control.tagName = tag.toUpperCase();
        if (tag === 'dialog') {
          control.showModal = () => {
            elements.set(control.id, control);
            control.open = true;
          };
          control.close = () => {
            control.open = false;
            control.listeners.close?.();
          };
        }
        return control;
      },
      querySelectorAll: () => [],
      body: { classList: { toggle() {} } },
      addEventListener: (name, callback) => {
        documentListeners[name] = callback;
      },
    },
    window: { addEventListener() {} },
    innerWidth: 390,
    innerHeight: 844,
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
        content: 'Content',
        contentDirectPlay: 'Direct play',
        contentAppOnly: 'App only',
        jellyfin: 'Jellyfin',
        connected: 'Connected',
        jellyfinNotConnected: 'Not connected',
        jellyfinSessionExpired: 'Session expired',
        jellyfinPlaybackApp: 'Playback app',
        jellyfinHomeRows: 'Home rows',
        jellyfinContinueWatching: 'Continue Watching',
        jellyfinNextUp: 'Next Up',
        jellyfinRecentlyAdded: 'Recently Added',
        jellyfinSignOut: 'Sign out',
        jellyfinNotInstalled: 'Not installed',
        jellyfinChooseAnother: 'Not installed — choose another compatible app',
        jellyfinChooseApp: 'Choose an app',
        jellyfinNoCompatibleApp: 'No compatible app installed',
        jellyfinConnectHint: 'Connect Jellyfin on the TV.',
        jellyfinServerLine: 'Server: {server}',
        jellyfinAccountLine: 'Account: {account}',
        connectOnTv: 'Connect on TV',
        signInOnTv: 'Sign in on TV',
        jellyfinTvOnly: 'Sign in and server changes stay on the TV.',
        jellyfinSignOutConfirm: 'Sign out of Jellyfin on the TV?',
        jellyfinStale: 'Jellyfin settings changed on the TV. Refreshed.',
        jellyfinSignedOut: 'Signed out of Jellyfin on the TV',
      },
      settings: { web_access: true, tv_remote: false, guest_wifi: false },
      content: {
        epoch: 'boot-1',
        revision: 4,
        status: 'connected',
        serverName: 'Media',
        accountName: 'Alex',
        playbackApp: 'org.litefin.app',
        playbackMissing: false,
        playbackApps: [
          {
            id: 'org.litefin.app',
            name: 'Litefin',
            handoff: 'item',
            handoffLabel: 'Opens selected item',
            capability: 'direct_play',
            capabilityLabel: 'Direct play',
            label: 'Litefin — Opens selected item',
          },
          {
            id: 'org.jellyfin.webos',
            name: 'Jellyfin for webOS',
            handoff: 'app_only',
            handoffLabel: 'Opens app only (no item handoff)',
            capability: 'app_only',
            capabilityLabel: 'App only',
            label: 'Jellyfin for webOS — Opens app only (no item handoff)',
          },
        ],
        homeRows: { continueWatching: true, nextUp: true, recentlyAdded: true },
      },
      tvRemote: 'ready',
    },
    strings: { saved: 'Saved on your TV', saving: 'Saving…' },
    queue: Promise.resolve(),
    message(text, error = false) {
      messages.push({ text, error });
    },
    apply(result) {
      context.state = result;
    },
    render() {},
    schedulePreview() {},
    load() {},
    closeRemoteDialogs() {},
    wideRemote: { matches: false },
    pip: { sync() {} },
    nativePip: undefined,
    closeInputs() {},
    startPairing() {
      context.state = undefined;
    },
    call: async (route, body) => {
      calls.push({ route, body, settings: body });
      if (respond) return respond(route, body, context);
      const result = {
        labels: context.state.labels,
        strings: context.strings,
        settings: route.startsWith('api/settings') ? body : context.state.settings,
        content: context.state.content,
        device: 'Phone',
      };
      return result;
    },
  });
  vm.runInContext('globalThis.PairingNeeded = class PairingNeeded extends Error {};', context);
  vm.runInContext(
    between('function create(', 'function pickerRow(') +
      between('function switchControl(', 'function gradientRow(') +
      between('function controlCenterSection(', 'let tvInputAsked') +
      between('/* ---------- Content ---------- */', 'function group(') +
      between('function group(', '// Build only the current tab.') +
      between('function change(key,', '/* ---------- Pairing ---------- */'),
    context,
  );
  return { context, calls, elements, messages, documentListeners };
}

function texts(node, out = []) {
  if (node?.textContent) out.push(node.textContent);
  for (const child of node?.children ?? []) texts(child, out);
  return out;
}

function find(node, predicate, out = []) {
  if (!node) return out;
  if (predicate(node)) out.push(node);
  for (const child of node?.children ?? []) find(child, predicate, out);
  return out;
}

test('General offers only the App Switcher animation and clock and saves them independently', async () => {
  const { context, calls } = harness();
  Object.assign(context, { appsSection() {}, systemSection() {} });
  context.state.inputs = [];
  context.state.settings.switcher_style = 'wings';
  context.state.settings.switcher_clock = false;
  context.state.choices = {
    hour_24: [],
    show_seconds: [],
    language: [],
    app_drawer_style: [],
    app_sorting: [],
    switcher_style: [
      { value: 'tvos', label: 'tvOS' },
      { value: 'wings', label: 'Wings' },
      { value: 'cover_flow', label: 'Cover Flow' },
    ],
  };
  Object.assign(context.state.labels, {
    appDrawer: 'App Drawer',
    appSwitcher: 'App Switcher',
    reducedMotion: 'Reduced motion',
    switcherAnimation: 'Animation',
    switcherClock: 'Show time and date',
  });
  vm.runInContext(
    between('function pickerRow(', 'function wallpapers()') +
      between('function sections()', '// Desktop sidebar'),
    context,
  );
  const general = context.sections().general();
  assert.equal(general.at(-3).children[0].textContent, 'App Drawer');
  assert.equal(
    general.at(-1).children[0].children[0].querySelector('input').attributes['aria-label'],
    'Reduced motion',
  );
  const [heading, list] = general.at(-2).children;
  assert.equal(heading.textContent, 'App Switcher');
  assert.equal(list.children.length, 2);
  const [animation, clock] = list.children;
  const select = animation.querySelector('select');
  assert.equal(select.attributes['aria-label'], 'Animation');
  assert.equal(select.children[1].selected, true);
  select.value = select.children[2].value;
  select.listeners.change();
  await context.queue;
  assert.equal(calls[0].route, 'api/settings?change=switcher_style');
  assert.equal(calls[0].settings.switcher_style, 'cover_flow');
  assert.equal(calls[0].settings.switcher_clock, false);

  const input = clock.querySelector('input');
  assert.equal(input.attributes['aria-label'], 'Show time and date');
  assert.equal(input.role, 'switch');
  assert.equal(input.checked, false);
  input.checked = true;
  input.listeners.change();
  await context.queue;
  assert.equal(calls[1].route, 'api/settings?change=switcher_clock');
  assert.equal(calls[1].settings.switcher_clock, true);
  assert.equal(calls[1].settings.switcher_style, 'cover_flow');
});

test('configuration choices use native selects and preserve typed values', () => {
  const { context } = harness();
  const selected = [];
  context.selected = (value) => selected.push(value);
  vm.runInContext(between('function choiceControl(', "// The TV's gradient row"), context);
  for (const choices of [
    [
      { value: null, label: 'Auto' },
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

test('wallpaper selection reserves the whole thumbnail before lazy loading', async () => {
  const { context } = harness();
  context.pendingRemoval = new Set();
  context.state.backgrounds = [{ id: 'midnight', name: 'Midnight' }];
  context.state.settings.background = 'midnight';
  vm.runInContext(between('function wallpapers()', '/* ---------- System ---------- */'), context);
  const [cell] = vm.runInContext('wallpapers()', context).children;
  const [button] = cell.children;
  const [image] = button.children;
  assert.equal(button.attributes['aria-pressed'], 'true');
  assert.equal(image.width / image.height, 16 / 9);
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.match(css, /\.wallpaper\s*\{[^}]*width:\s*100%/);
  assert.match(css, /\.wallpaper img\s*\{[^}]*aspect-ratio:\s*16 \/ 9/);
});

function widgetHarness() {
  const { context, calls } = harness();
  Object.assign(context.state.labels, {
    add: 'Add',
    addWidget: 'Add widget',
    stocks: 'Stocks',
    weather: 'Weather',
    apps: 'Apps',
    inputs: 'Inputs',
    luaMirrorHint: 'Use a public HTTPS URL without a query.',
    luaSample: 'Sample JSON for preview',
    delete: 'Delete',
    save: 'Save',
    reset: 'Reset',
    resetWidgets: 'Reset to defaults',
    resetWidgetsHint: 'Keep widget settings.',
    cancel: 'Cancel',
  });
  context.state.grid = { columns: 2, rows: 1 };
  context.state.widgets = [
    { widget: 'weather', number: 1, present: true, column: 0, row: 0, width: 1, height: 1 },
    { widget: { extra_weather: 0 }, number: 2, present: false, width: 1, height: 1 },
    { widget: 'stocks', number: 1, present: false, width: 1, height: 1 },
  ];
  context.selectedWidget = null;
  vm.runInContext(
    between('function selectControl(', "// The TV's gradient row") +
      between('function widgetKey(', '// A further weather widget:') +
      between('function changeWidgets(', '/* ---------- Inputs ---------- */'),
    context,
  );
  return { context, calls, grid: () => vm.runInContext('widgetGrid()', context).children };
}

function luaHarness() {
  const { context } = widgetHarness();
  context.PairingNeeded = class extends Error {};
  vm.runInContext(between('let luaDraft;', '// Below the grid:'), context);
  return { context, editor: () => vm.runInContext('luaEditor()', context).children };
}

function luaField(fields, label, value) {
  const input = fields.find((row) => row.textContent === label).children[0];
  if (value !== undefined) {
    input.value = value;
    input.listeners.input();
  }
  return input;
}

const luaOption = (fields, key) => fields.find((row) => row.children[0]?.name === key);

test('Widgets are named by what they show, as on the TV, and never numbered', () => {
  const { context, grid } = widgetHarness();
  Object.assign(context.state.labels, { weather: 'Weather', crypto: 'Crypto', stocks: 'Stocks' });
  const spot = { present: true, row: 0, width: 1, height: 1 };
  const prague = { location: { name: 'Prague' } };
  context.state.grid = { columns: 4, rows: 1 };
  context.state.widgets = [
    { ...spot, widget: 'weather', number: 1, column: 0, weather: prague },
    { ...spot, widget: 'crypto', number: 1, column: 1, market: { symbol: 'BTC' } },
    { ...spot, widget: { extra_crypto: 0 }, number: 2, column: 2, market: { symbol: '' } },
    // Taken off Home, and the next one that could be added.
    { widget: { extra_weather: 0 }, number: 2, present: false, weather: prague },
    { widget: { extra_crypto: 1 }, number: 3, present: false },
  ];
  const [board, , actions] = grid();
  const blocks = board.children.filter((node) => node.className === 'grid-widget');
  assert.deepEqual(
    blocks.map((node) => node.textContent),
    ['Prague', 'BTC', 'Crypto'],
  );
  const [picker] = actions.children[0].children;
  assert.deepEqual(
    picker.children.slice(1, 3).map((node) => node.textContent),
    ['Weather · Prague', 'Crypto'],
  );
  assert.deepEqual(vm.runInContext('state.widgets.map(widgetTitle)', context).slice(0, 3), [
    'Weather · Prague',
    'Crypto · BTC',
    'Crypto',
  ]);
});

test('Weather Forecast is available in the widget grid and has its own size control', async () => {
  const { context, calls, grid } = widgetHarness();
  vm.runInContext(
    between('function choiceControl(', 'function selectControl(') +
      between('function forecastSize()', 'function widgetCards()'),
    context,
  );
  context.state.grid = { columns: 6, rows: 4 };
  context.state.widgets.push({
    widget: 'weather_forecast',
    number: 1,
    present: false,
    width: 4,
    height: 2,
  });
  context.state.choices = {
    weather_forecast_small: [
      { value: false, label: '4 × 2' },
      { value: true, label: '2 × 2' },
    ],
  };
  Object.assign(context.state.labels, { weatherForecast: 'Weather Forecast', widgetSize: 'Size' });
  const [picker] = grid()[2].children[0].children;
  const option = picker.children.find((item) => item.textContent === 'Weather Forecast');
  picker.value = option.value;
  picker.listeners.change();
  const [board] = grid();
  assert.equal(board.children[2].disabled, false);
  assert.equal(board.children[3].disabled, true);
  const [row] = context.forecastSize();
  const select = row.querySelector('select');
  assert.equal(select.attributes['aria-label'], 'Weather Forecast · Size');
  assert.equal(select.children[0].selected, true);
  select.value = select.children[1].value;
  select.listeners.change();
  await context.queue;
  assert.deepEqual(structuredClone(calls), [
    {
      route: 'api/widgets',
      body: { action: 'weather_forecast', small: true },
      settings: { action: 'weather_forecast', small: true },
    },
  ]);
});

test('Customize a copy of Weather Forecast previews aligned bands with no live feed', async () => {
  const { context, editor } = luaHarness();
  context.state.labels.weatherForecast = 'Weather Forecast';
  context.state.widgets.push({ widget: 'weather_forecast', number: 1, present: false });
  const timeline = await fs.readFile(
    new URL('../skills/luma-widget/examples/weather-timeline.lua', import.meta.url),
    'utf8',
  );
  const timelineSample = JSON.parse(
    await fs.readFile(
      new URL('../skills/luma-widget/examples/weather-timeline.json', import.meta.url),
      'utf8',
    ),
  );
  context.call = async (_, body) => {
    if (body.action === 'export') {
      assert.equal(body.widget, 'weather_forecast');
      return { code: timeline };
    }
    if (body.action === 'examples') return { timelineSample };
    if (body.action === 'inspect') return { provider: 'weather' };
    assert.equal(body.action, 'preview');
    assert.equal(body.source.code, timeline);
    assert.equal(body.source.url, '');
    assert.deepEqual(JSON.parse(body.sample), timelineSample);
    return {
      manifest: { name: 'Weather Forecast', width: 4, height: 2 },
      rows: [
        {
          row: {
            equal: true,
            items: [
              { band: { upper: 0.5, lower: 0, point: 0, highlight: true }, color: 'white' },
              { band: { upper: 0, lower: 0.25, point: null }, color: 'white' },
            ],
            gap: 6,
          },
        },
        {
          layout: {
            kind: 'grid',
            columns: 1,
            gap: 6,
            items: [
              {
                row: {
                  equal: true,
                  left: 16,
                  right: 16,
                  gap: 0,
                  items: [{ kind: 'text', value: 'Thu', size: 20 }],
                },
              },
            ],
          },
        },
      ],
    };
  };
  const [customize] = editor()[2].children;
  customize.selectedIndex = customize.children.findIndex(
    (node) => node.textContent === 'Weather Forecast',
  );
  await customize.listeners.change();
  const fields = editor();
  await fields.at(-1).children[0].listeners.click();
  const [, strip, daily] = fields.at(-2).children[0].children;
  assert.equal(strip.className, 'lua-columns');
  assert.equal(strip.style.gap, '6px');
  assert.equal(daily.style.gap, strip.style.gap);
  const [day] = daily.children;
  assert.equal(day.style.paddingInlineStart, '16px');
  assert.equal(day.style.paddingInlineEnd, '16px');
  assert.equal(day.style.gap, '0px');
  const [sun, rain] = strip.children;
  assert.ok(sun.className.includes('lua-highlight'));
  assert.equal(sun.children[0].style.height, '50%');
  assert.equal(sun.children[2].style.bottom, '0%');
  assert.equal(rain.children[1].style.height, '25%');
  assert.equal(rain.children.length, 2);
});

test('Sign-in guidance and TV-only connection labels cover all TV languages', async () => {
  const catalog = JSON.parse(
    await fs.readFile(new URL('../assets/messages.json', import.meta.url), 'utf8'),
  );
  for (const language of Object.keys(catalog.settings)) {
    for (const key of [
      'connectionEmail',
      'connectionSignIn',
      'connectionChecking',
      'connectionAccount',
      'connectionNoAccounts',
      'connectionRejected',
      'connectionUnavailable',
      'connectionStorage',
      'connectionExpired',
      'connectionLoginInfo',
      'connectionUsername',
      'connectionMqttInfo',
      'connectionLoginChanged',
      'connectionWebInfo',
      'luaEditScript',
      'luaCopyPrompt',
      'jsonInvalid',
    ]) {
      assert.ok(catalog[key][language]?.trim(), `${key} / ${language}`);
    }
    // What not to do stands on its own line, and the TV fills in its own path.
    assert.match(catalog.luaConnectionHint[language], /^[^\n]+\n[^\n]+$/);
    assert.match(catalog.connectionWebChanged[language], /\{path\}/);
  }
});

test('Lua solar history template previews only the latest month, without feeds or actions', async () => {
  const { context, editor } = luaHarness();
  vm.runInContext(between('function choiceControl(', 'function selectControl('), context);
  const catalog = JSON.parse(
    await fs.readFile(new URL('../assets/messages.json', import.meta.url), 'utf8'),
  );
  for (const key of ['settings', 'widgets', 'configure', 'luaConnectionHint', 'historyNow']) {
    context.state.labels[key] = catalog[key].en;
  }
  context.state.labels.luaConnection = catalog.advConnection.en;
  const manifest = {
    name: 'Solar',
    connection: { server: { fixed: 'https://api.example.org' }, login: {} },
    width: 3,
    height: 2,
    sizes: [
      [3, 2],
      [2, 2],
    ],
    settings: [
      {
        type: 'number',
        key: 'pricePerKwh',
        label: 'Price per kWh (0 = off)',
        default: 0.28,
        min: 0,
        max: 1e6,
      },
      {
        type: 'select',
        key: 'currency',
        label: 'Currency',
        default: 'EUR',
        options: ['EUR', 'USD'],
      },
      { type: 'color', key: 'barColor', label: 'Chart color', default: '#FFFFFF' },
      {
        type: 'select',
        key: 'chartStyle',
        label: 'Chart style',
        default: 'Bars',
        options: ['Bars', 'Curve'],
      },
    ],
  };
  const code = await fs.readFile(
    new URL('../skills/luma-widget/examples/solarman.lua', import.meta.url),
    'utf8',
  );
  const requests = [];
  context.call = async (route, body) => {
    assert.equal(route, 'api/lua');
    requests.push(structuredClone(body));
    if (body.action === 'examples') return { clock: 'return {}', solarman: code };
    if (body.action === 'inspect') return manifest;
    if (body.action === 'save') return { widgets: [] };
    const { pricePerKwh, currency, barColor, chartStyle } = JSON.parse(body.source.settings);
    return {
      manifest,
      rows: [
        {
          history: {
            price: { rate: pricePerKwh, currency },
            title: 'Solar',
            current: '482 W',
            unit: 'kWh',
            color: barColor,
            style: chartStyle === 'Curve' ? 'curve' : 'bars',
            months: [
              { year: 2026, month: 10, days: Array(31).fill(100) },
              { year: 2026, month: 11, days: [1.25, null, 0, 2.5] },
            ],
          },
        },
      ],
    };
  };
  await editor()[0].children[0].listeners.click();
  const draft = editor();
  luaField(draft, 'Sample JSON for preview', '{"old":1}');
  luaField(draft, 'JSON · GET', 'https://example.org/feed');
  luaField(draft, 'ctx.feeds · JSON · GET', '{"old":{"url":"https://example.org/old"}}');
  luaField(draft, 'ui.image · JSON · GET', '{invalid');
  const lan = luaOption(draft, 'lan').children[0];
  lan.checked = true;
  lan.listeners.change();
  const template = draft[1].children.find((node) => node.textContent === 'solarman.lua');
  await template.listeners.click();
  const fields = editor();
  assert.equal(luaField(fields, 'Lua 5.4').value, code);
  // The sample is in plain sight, and its dates are the ones the card can show.
  const sample = luaField(fields, 'Sample JSON for preview').value;
  const { power, days } = JSON.parse(sample).feeds;
  const today = new Date();
  assert.equal(power.generationPower, 482);
  assert.equal(days.stationDataItems.length, today.getDate());
  assert.equal(days.stationDataItems[0].month, today.getMonth() + 1);
  await new Promise(setImmediate); // Wait for the manifest before editing its controls.
  assert.equal(fields[0].textContent, catalog.luaConnectionHint.en);
  for (const label of ['JSON · GET', 'ctx.feeds · JSON · GET', 'ui.image · JSON · GET']) {
    assert.equal(fields.find((row) => row.textContent === label).hidden, true);
  }
  for (const key of ['lan', 'mirror', 'inventory'])
    assert.equal(luaOption(fields, key).hidden, true);
  const controls = fields.find((node) => node.className === 'lua-settings');
  const [sizeField, rateField, currencyField, colorField, styleField] = controls.children;
  const style = styleField.querySelector('select');
  assert.deepEqual(
    style.children.map((option) => option.textContent),
    ['Bars', 'Curve'],
  );
  assert.equal(style.children[0].selected, true);
  // Every setting is a card with its name on the left.
  for (const [row, label] of [
    [rateField, 'Price'],
    [colorField, 'Chart color'],
  ]) {
    assert.match(row.className, /^row (picker|inline)$/);
    assert.match(row.children[0].textContent, new RegExp(label));
  }
  // The script declares everything, so its JSON would only repeat the fields.
  assert.equal(fields.find((row) => row.textContent === 'Settings · JSON').hidden, true);
  const size = sizeField.querySelector('select');
  size.value = '1';
  size.listeners.change();
  const rate = rateField.children[1];
  assert.equal(rate.step, 'any');
  rate.valueAsNumber = 0.32;
  rate.listeners.input();
  const currency = currencyField.querySelector('select');
  currency.value = '"USD"';
  currency.listeners.change();
  const [hex, color] = colorField.children.at(-1).children;
  assert.equal(color.type, 'color');
  assert.equal(color.value, '#FFFFFF');
  color.value = '#60a5fa';
  color.listeners.input();
  assert.equal(hex.textContent, '#60A5FA');
  await fields.at(-1).children[0].listeners.click();
  assert.deepEqual(requests, [
    { action: 'examples' },
    { action: 'inspect', code },
    {
      action: 'preview',
      source: {
        code,
        settings: '{"pricePerKwh":0.32,"currency":"USD","barColor":"#60a5fa"}',
        size: [2, 2],
        lan: false,
        url: '',
      },
      // Laid out on the page, but sent compactly.
      sample: JSON.stringify(JSON.parse(sample)),
    },
  ]);
  const [, history] = fields.at(-2).children[0].children;
  const [header, plot, footer] = history.children;
  const [chart, scale, dates] = plot.children;
  const [current, month] = footer.children;
  assert.equal(header.children[0].textContent, 'Solar');
  assert.deepEqual(
    header.children[1].children.map((node) => node.textContent),
    ['≥ 3.75 kWh', '≥ $1.20'],
  );
  assert.equal(current.textContent, '482 W');
  assert.equal(current.children[0].textContent, 'Now');
  assert.equal(chart.style.color, '#60a5fa');
  assert.equal(chart.children.length, 30);
  assert.deepEqual(
    scale.children.map((node) => node.textContent),
    ['3', '1.5', '0'],
  );
  assert.deepEqual(
    dates.children.map((node) => node.textContent),
    ['1', '5', '10', '15', '20', '25', '30'],
  );
  const [half, missing, zero, peak, ...future] = chart.children;
  assert.equal(half.style.height, `${(1.25 / 3) * 100}%`);
  assert.equal(peak.style.height, `${(2.5 / 3) * 100}%`);
  assert.equal(missing.className, 'lua-history-missing');
  assert.equal(zero.className, 'lua-history-zero');
  assert.ok(future.every((bar) => !bar.className && !bar.style.height));
  assert.deepEqual(
    month.children.map((node) => node.textContent),
    ['‹', 'November 2026', '›'],
  );
  for (const node of [...month.children, ...chart.children]) {
    assert.equal(node.tagName, 'SPAN');
    assert.equal(node.listeners.click, undefined);
  }
  // Preview rebuilds the settings controls from the manifest. Switch style without losing them.
  const chartStyle = controls.children[4].querySelector('select');
  chartStyle.value = '"Curve"';
  chartStyle.listeners.change();
  await fields.at(-1).children[0].listeners.click();
  const curveSource = {
    ...requests[2].source,
    settings: '{"pricePerKwh":0.32,"currency":"USD","barColor":"#60a5fa","chartStyle":"Curve"}',
  };
  assert.deepEqual(requests.at(-1), { ...requests[2], source: curveSource });
  assert.equal(controls.children[4].querySelector('select').children[1].selected, true);
  assert.equal(luaOption(fields, 'lan').hidden, true);
  const curveHistory = fields.at(-2).children[0].children[1];
  const [curve] = curveHistory.children[1].children;
  assert.equal(curve.className, 'lua-curve');
  assert.equal(curve.style.color, chart.style.color);
  assert.deepEqual(
    curveHistory.children[0].children[1].children.map((node) => node.textContent),
    ['≥ 3.75 kWh', '≥ $1.20'],
  );
  await fields.at(-1).children.at(-1).listeners.click();
  assert.deepEqual(requests.at(-1), { action: 'save', source: curveSource, previous: null });
});

test('Pasting a connected script cannot submit stale preview data while inspection is pending', async () => {
  const { context, editor } = luaHarness();
  const solar = 'return {connection={login={}}}';
  const manifest = { name: 'Solar', connection: { login: {} } };
  context.state.labels.luaHint = 'Use trusted URLs';
  context.state.labels.luaConnectionHint = 'Simulated data. Connect it under Configure.';
  const requests = [];
  let finish;
  context.call = async (_, body) => {
    if (body.action === 'examples') return { clock: 'return {}' };
    if (body.action === 'inspect') {
      if (body.code !== solar) return {};
      return new Promise((resolve) => {
        finish = resolve;
      });
    }
    requests.push(structuredClone(body));
    return { manifest, rows: [] };
  };
  await editor()[0].children[0].listeners.click();
  const fields = editor();
  luaField(fields, 'JSON · GET', 'https://example.org/old');
  luaField(fields, 'ctx.feeds · JSON · GET', '{"old":{"url":"https://example.org/old"}}');
  const inspection = luaField(fields, 'Lua 5.4', solar).listeners.change();
  const preview = fields.at(-1).children[0].listeners.click();
  await new Promise(setImmediate);
  assert.deepEqual(requests, []);
  finish(manifest);
  await Promise.all([inspection, preview]);
  assert.deepEqual(requests, [
    { action: 'preview', source: { code: solar, settings: '{}', url: '', lan: false }, sample: '' },
  ]);
  assert.match(fields[0].textContent, /Simulated data/);
  await luaField(fields, 'Lua 5.4', 'return {}').listeners.change();
  assert.equal(fields[0].textContent, 'Use trusted URLs');
  assert.equal(luaOption(fields, 'lan').hidden, false);
  assert.equal(fields.find((row) => row.textContent === 'actions · JSON').hidden, false);
});

test('A widget connection keeps its server and token on the TV and drops other bindings', async () => {
  const { context, editor } = luaHarness();
  const catalog = JSON.parse(
    await fs.readFile(new URL('../assets/messages.json', import.meta.url), 'utf8'),
  );
  for (const key of ['settings', 'widgets', 'configure', 'luaConnectionHint'])
    context.state.labels[key] = catalog[key].en;
  context.state.labels.luaConnection = catalog.advConnection.en;
  const code = 'return {connection={server="lan", token="bearer"}}';
  const manifest = { name: 'Sonarr', connection: { server: 'lan' } };
  const requests = [];
  context.call = async (_, body) => {
    if (body.action === 'examples') return { clock: 'return {}' };
    if (body.action === 'inspect') return body.code === code ? manifest : {};
    requests.push(structuredClone(body));
    return body.action === 'save' ? { widgets: [] } : { manifest, rows: [] };
  };
  await editor()[0].children[0].listeners.click();
  const fields = editor();
  const hidden = (label) => fields.find((row) => row.textContent === label).hidden;
  luaField(fields, 'JSON · GET', 'https://example.org/data');
  luaField(fields, 'ctx.feeds · JSON · GET', '{"old":{"url":"https://example.org/old"}}');
  luaField(fields, 'actions · JSON', '{"open":{"app":"com.example.app"}}');
  luaField(fields, 'Sample JSON for preview', '{"feeds":{"queue":{}}}');
  await luaField(fields, 'Lua 5.4', code).listeners.change();
  assert.equal(fields[0].textContent, catalog.luaConnectionHint.en);
  for (const label of ['JSON · GET', 'ctx.feeds · JSON · GET', 'ui.image · JSON · GET'])
    assert.equal(hidden(label), true, label);
  assert.equal(luaOption(fields, 'lan').hidden, true);
  for (const label of ['actions · JSON', 'Sample JSON for preview'])
    assert.equal(hidden(label), false, label);
  await fields.at(-1).children[0].listeners.click();
  const source = {
    code,
    settings: '{}',
    url: '',
    lan: false,
    actions: { open: { app: 'com.example.app' } },
  };
  assert.deepEqual(requests, [{ action: 'preview', source, sample: '{"feeds":{"queue":{}}}' }]);
  await fields.at(-1).children.at(-1).listeners.click();
  assert.deepEqual(requests.at(-1), { action: 'save', source, previous: null });
});

test('Lua history totals distinguish no readings from zero and respect calendar bounds', () => {
  const { context } = luaHarness();
  const preview = (year, month, days, price) => {
    const history = { title: 'Energy', unit: 'kWh', months: [{ year, month, days }], price };
    const [header, plot] = context.luaPreview({ manifest: {}, rows: [{ history }] }).children[1]
      .children;
    return [header.children[1].children.map((node) => node.textContent), ...plot.children];
  };
  const [zero, leap, scale] = preview(2024, 2, [0]);
  assert.deepEqual(zero, ['0.00 kWh']);
  assert.equal(leap.children.length, 29);
  assert.deepEqual(
    scale.children.map((node) => node.textContent),
    ['1', '0.5', '0'],
  );
  const [missing, february] = preview(2026, 2, [null, null]);
  assert.deepEqual(missing, ['— kWh']);
  assert.equal(february.children.length, 28);
  const [full, december] = preview(2026, 12, Array(32).fill(1));
  assert.deepEqual(full, ['31.00 kWh']);
  assert.equal(december.children.length, 31);
  const price = { rate: 0.28, currency: 'EUR' };
  assert.deepEqual(preview(2026, 8, [25.2, 25.2], price)[0], ['50.40 kWh', '€14.11']);
  assert.deepEqual(preview(2026, 8, [0], price)[0], ['0.00 kWh', '€0.00']);
  assert.deepEqual(preview(2026, 8, [null], price)[0], ['— kWh']);
  assert.deepEqual(preview(2026, 8, [null, 2.83], price)[0], ['≥ 2.83 kWh', '≥ €0.79']);
  assert.deepEqual(preview(2026, 8, [10], { rate: 0.35, currency: 'GBP' })[0], [
    '10.00 kWh',
    '£3.50',
  ]);
});

test('Lua history uses a valid latest month total instead of adding or inventing daily readings', () => {
  const { context } = luaHarness();
  const preview = (total, days) => {
    const history = {
      unit: 'kWh',
      price: { rate: 0.25, currency: 'EUR' },
      months: [
        { year: 2026, month: 11, days: Array(30).fill(1), total: 30 },
        { year: 2026, month: 12, days, total },
      ],
    };
    const [header, plot] = context.luaPreview({ manifest: {}, rows: [{ history }] }).children[1]
      .children;
    return [header.children[1].children.map((node) => node.textContent), plot.children[0].children];
  };
  const [zero, empty] = preview(0, []);
  assert.deepEqual(zero, ['0.00 kWh', '€0.00']);
  assert.ok(empty.every((bar) => !bar.className && !bar.style.height));
  assert.deepEqual(preview(0, [2, null])[0], zero);
  assert.deepEqual(preview(8, [null])[0], ['8.00 kWh', '€2.00']);
  const [partial, bars] = preview(12, [2, null, 1]);
  assert.deepEqual(partial, ['12.00 kWh', '€3.00']);
  assert.equal(bars[0].style.height, '100%');
  assert.equal(bars[1].className, 'lua-history-missing');
  assert.equal(bars[2].style.height, '50%');
  assert.deepEqual(preview(4, [2, 2])[0], ['4.00 kWh', '€1.00']);
  for (const invalid of [null, false, '8', -1, 1e9 + 1, NaN, Infinity]) {
    assert.deepEqual(preview(invalid, [2, null])[0], ['≥ 2.00 kWh', '≥ €0.50']);
  }
});

test('History curves center dates, split at gaps, and leave future days blank', () => {
  const { context } = luaHarness();
  const preview = (days) => {
    const history = { style: 'curve', unit: 'kWh', months: [{ year: 2024, month: 2, days }] };
    const plot = context.luaPreview({ manifest: {}, rows: [{ history }] }).children[1].children[1];
    return plot.children[0].children[0].children;
  };
  const [lines, gap1, gap2, zero, ...future] = preview([0.001, 0.002, null, 0, 0.004, null, 0]);
  assert.equal(lines.attributes.viewBox, '0 0 29 100');
  const [, fill1, line1, fill2, line2] = lines.children;
  // Peak is below 0.02. Both runs use the same ceiling and stop at the last real day.
  assert.match(line1.attributes.d, /^M 0\.5 95 C .* 1\.5 90$/);
  assert.match(line2.attributes.d, /^M 3\.5 100 C .* 4\.5 80$/);
  assert.equal(fill1.attributes.d, `${line1.attributes.d} V 100 H 0.5 Z`);
  assert.equal(fill2.attributes.d, `${line2.attributes.d} V 100 H 3.5 Z`);
  assert.equal(lines.children.length, 5);
  for (const dot of [gap1, gap2]) {
    assert.equal(dot.attributes.class, 'lua-history-missing');
    assert.equal(dot.attributes.cy, '100%');
  }
  assert.equal(zero.attributes.class, 'lua-curve-end');
  assert.equal(zero.attributes.cx, `${(6.5 / 29) * 100}%`);
  assert.equal(zero.attributes.cy, '100%');
  assert.equal(future.length, 0);
  const [isolated, point, missing, marker] = preview([0.5, null, 1]);
  assert.equal(isolated.children.length, 1); // Gradient only; no connecting path.
  assert.equal(point.attributes.class, 'lua-curve-point');
  assert.equal(point.attributes.cy, '50%');
  assert.equal(missing.attributes.class, 'lua-history-missing');
  assert.equal(marker.attributes.cy, '0%');
  assert.equal(preview([null])[1].attributes.class, 'lua-history-missing');
});

test('Lua curve charts use independent tinted gradients and smooth monotone tangents', () => {
  const { context } = luaHarness();
  const [, first, second, singleton] = context.luaPreview({
    manifest: {},
    rows: [
      { curve: [0, 0.18, 0.54, 0.3], color: 'success' },
      { curve: [0.5, 0.5, 0], color: '#FFBD49' },
      { curve: [0], color: 'white' },
    ],
  }).children;
  assert.equal(first.className, 'lua-curve lua-success');
  assert.equal(first.attributes.role, 'img');
  assert.equal(second.style.color, '#FFBD49');
  const [plot, end] = first.children[0].children;
  const [gradient, area, line] = plot.children;
  assert.equal(gradient.tagName, 'linearGradient');
  assert.equal(gradient.children[0].attributes['stop-color'], 'currentColor');
  assert.equal(area.attributes.fill, `url(#${gradient.attributes.id})`);
  assert.equal(line.attributes.stroke, 'currentColor');
  assert.equal(end.attributes.cx, '100%');
  assert.equal(end.attributes.cy, '70%');
  const [other, , flat] = second.children[0].children[0].children;
  assert.notEqual(other.attributes.id, gradient.attributes.id);
  // The first two secants (-18, -36) have harmonic mean -24. The peak has tangent 0.
  const ordinates = (path) =>
    path.attributes.d
      .split(' ')
      .filter((n) => n !== 'M' && n !== 'C')
      .map(Number)
      .filter((_, i) => i % 2);
  assert.deepEqual(ordinates(line), [100, 94, 90, 82, 74, 46, 46, 46, 62, 70]);
  assert.deepEqual(ordinates(flat).slice(0, 5), [50, 50, 50, 50, 50]);
  const [, dot] = singleton.children[0].children;
  assert.equal(dot.attributes.cx, '50%');
  assert.equal(dot.attributes.cy, '100%');
});

test('Lua preview arranges a picture and buttons in the widths the script chose', () => {
  const { context } = luaHarness();
  Object.assign(context.state.labels, { stateOff: 'Off', stateUnknown: 'Unavailable' });
  const button = (label, state, more) => ({ button: { id: label, label, state, ...more } });
  const buttons = [
    button('Living', 'on', { icon: 'lightbulb', value: '80%', action: ':1f', color: 'success' }),
    button('Kitchen', 'off', { action: 'kitchen_on' }),
    button('Hall', 'unknown'),
  ];
  const column = { layout: { kind: 'column', columns: 1, gap: 10, items: buttons } };
  const items = [{ image: 'plan' }, column];
  const rows = [{ layout: { kind: 'grid', columns: 2, widths: [3, 1], gap: 10, items } }];
  const manifest = { name: 'House', width: 2, height: 2 };
  const [, grid] = context.luaPreview({ manifest, rows }).children;
  assert.equal(grid.style.gridTemplateColumns, 'minmax(0,3fr) minmax(0,1fr)');
  const [picture, stack] = grid.children;
  assert.equal(picture.className, 'lua-item-image');
  assert.equal(stack.style.gridTemplateColumns, 'minmax(0,1fr)');
  const [on, off, unknown] = stack.children;
  assert.equal(on.className, 'lua-button lua-button-on');
  assert.equal(on.children[0].attributes['aria-label'], 'lightbulb');
  assert.equal(on.style['--on'], '#32d583');
  const words = (node) => node.children.map((child) => child.textContent).filter(Boolean);
  // What the script itself sends has no name to show.
  assert.deepEqual(words(on), ['Living', '80%', 'OK']);
  assert.deepEqual(words(off), ['Kitchen', 'Off', 'kitchen_on']);
  assert.deepEqual(words(unknown), ['Hall', 'Unavailable']);
  assert.equal(on.listeners?.click, undefined);
});

test('Lua preview shows inert button text and action names without saving the sample', async () => {
  const { context, editor } = luaHarness();
  const requests = [];
  context.call = async (route, body) => {
    assert.equal(route, 'api/lua');
    requests.push(structuredClone(body));
    if (body.action === 'examples') return { clock: 'return {}' };
    if (body.action === 'preview') {
      return {
        manifest: { name: 'Test', width: 1, height: 1 },
        rows: [
          { text: '<img>' },
          { button: { id: '1', label: '<button>', detail: '<img>', action: 'turnOn' } },
          { button: { id: '2', label: 'Hall' } },
        ],
      };
    }
    return { widgets: [{ lua: { name: 'Test', revision: 'abcdefgh' } }] };
  };
  await editor()[0].children[0].listeners.click();
  const fields = editor();
  const sample = luaField(fields, 'Sample JSON for preview', '{"lights":3}');
  const actions = {
    turnOn: { url: 'http://192.168.1.10/on', lan: true, method: 'POST' },
    open: { app: 'com.example.app' },
  };
  luaField(fields, 'actions · JSON', JSON.stringify(actions));
  const [preview, , save] = fields.at(-1).children;
  await preview.listeners.click();
  const [, text, item, simple] = fields.at(-2).children[0].children;
  assert.equal(text.textContent, '<img>');
  assert.deepEqual(
    item.children.map((node) => node.textContent),
    ['<button>', '<img>', 'turnOn'],
  );
  assert.deepEqual(
    simple.children.map((node) => node.textContent),
    ['Hall'],
  );
  for (const node of [item, ...item.children]) {
    assert.equal(node.listeners.click, undefined);
    assert.equal(node.href, undefined);
  }
  assert.equal(requests[1].sample, sample.value);
  await save.listeners.click();
  assert.deepEqual(
    requests.map((request) => request.action),
    ['examples', 'preview', 'save'],
  );
  assert.equal(requests[2].source.code, 'return {}');
  assert.equal(requests[2].source.settings, '{}');
  assert.deepEqual(requests[2].source.actions, actions);
  assert.equal(requests[2].sample, undefined);
  assert.equal(editor()[0].children[0].textContent, 'Test');
});

test('Lua export downloads source and import opens a clean draft with four widgets installed', async () => {
  const { context } = widgetHarness();
  vm.runInContext(between('let luaDraft;', '// Below the grid:'), context);
  context.state.widgets[1].present = true;
  context.state.widgets.push({
    widget: { lua: 0 },
    lua: { name: 'My Clock', revision: 'abcdefgh' },
  });
  const requests = [];
  let download;
  let blob;
  context.Blob = Blob;
  context.URL = {
    createObjectURL(value) {
      blob = value;
      return 'blob:widget';
    },
    revokeObjectURL() {},
  };
  context.setTimeout = () => {};
  context.document.body.append = (link) => {
    link.click = () => {
      download = link.download;
    };
    link.remove = () => {};
  };
  context.call = async (_, body) => {
    requests.push(structuredClone(body));
    if (body.action === 'export') return { code: 'return {}' };
    if (body.action === 'save') return { widgets: [] };
    return {};
  };
  const editor = () => vm.runInContext('luaEditor()', context).children;
  const [picker] = editor()[1].children;
  picker.selectedIndex = 2;
  await picker.listeners.change();
  assert.deepEqual(requests[0], { action: 'export', widget: { extra_weather: 0 } });
  picker.selectedIndex = 3;
  await picker.listeners.change();
  assert.deepEqual(requests[1], { action: 'export', revision: 'abcdefgh' });
  assert.equal(download, 'My-Clock.lua');
  assert.equal(await blob.text(), 'return {}');
  for (let i = 1; i < 4; i++) {
    context.state.widgets.push({
      widget: { lua: i },
      lua: { name: `Clock ${i}`, revision: `abcdefg${i}` },
    });
  }
  const file = editor()[0].children.find((node) => node.type === 'file');
  file.isConnected = true;
  file.files = [blob];
  await file.listeners.change();
  assert.equal(requests.at(-1).action, 'examples');
  await editor().at(-1).children.at(-1).listeners.click();
  assert.equal(requests.at(-1).previous, null);
  assert.deepEqual(requests.at(-1).source, {
    code: 'return {}',
    url: '',
    settings: '{}',
    lan: false,
  });
});

test('Lua settings edit the selected footprint and typed values without dropping other settings', () => {
  const { context } = widgetHarness();
  vm.runInContext(
    between('function switchControl(', 'function selectControl(') +
      between('let luaDraft;', '// Below the grid:'),
    context,
  );
  context.draft = {
    source: { settings: '{"other":42}' },
    manifest: {
      sizes: [
        [1, 1],
        [2, 1],
      ],
      settings: [
        { type: 'boolean', label: 'Rain', key: 'rain', default: true },
        { type: 'number', label: 'Days', key: 'days', default: 3, min: 1, max: 4 },
        { type: 'select', label: 'Mode', key: 'mode', default: 'A', options: ['A', 'B'] },
      ],
    },
  };
  const controls = vm.runInContext(
    "const holder=create('div'); luaSettings(draft,holder,create('textarea')); holder.children",
    context,
  );
  const [size, rain, days, mode] = controls;
  const select = size.children[1].children[0];
  select.value = '1';
  select.listeners.change();
  assert.deepEqual(context.draft.source.size, [2, 1]);
  const toggle = rain.children[1].children[0];
  toggle.checked = false;
  toggle.listeners.change();
  days.children[1].valueAsNumber = 2;
  days.children[1].listeners.input();
  const choice = mode.children[1].children[0];
  choice.value = '"B"';
  choice.listeners.change();
  assert.deepEqual(JSON.parse(context.draft.source.settings), {
    rain: false,
    days: 2,
    mode: 'B',
    other: 42,
  });
});

test('JSON is laid out when its field is left, saved compactly, and explained when it is wrong', async () => {
  const { context, editor } = luaHarness();
  Object.assign(context.state.labels, { settings: 'Settings', jsonInvalid: 'No JSON' });
  const requests = [];
  context.call = async (_, body) => {
    requests.push(structuredClone(body));
    if (body.action === 'examples') return { clock: 'return {}' };
    return { manifest: { name: 'Test' }, rows: [] };
  };
  await editor()[0].children[0].listeners.click();
  const fields = editor();
  const settings = luaField(fields, 'Settings · JSON', '{"title":"Hi","list":[1,2]}');
  const [, error] = fields.find((row) => row.textContent === 'Settings · JSON').children;
  settings.listeners.change();
  assert.equal(settings.value, '{\n  "title": "Hi",\n  "list": [\n    1,\n    2\n  ]\n}');
  assert.equal(settings.rows, 7);
  assert.equal(error.hidden, true);
  await fields.at(-1).children[0].listeners.click();
  assert.equal(requests.at(-1).source.settings, '{"title":"Hi","list":[1,2]}');
  // Unfinished JSON is always wrong, so nothing complains before the field is left.
  luaField(fields, 'Settings · JSON', '{"title":');
  assert.equal(error.hidden, true);
  settings.listeners.change();
  assert.equal(error.hidden, false);
  assert.equal(settings.attributes['aria-invalid'], 'true');
  assert.equal(settings.value, '{"title":');
  luaField(fields, 'Settings · JSON', '{}');
  assert.equal(error.hidden, true);
});

/** The page after choosing Configure on an installed widget, with the TV's replies. */
async function configured(manifest, answer) {
  const { context, grid } = widgetHarness();
  context.PairingNeeded = class extends Error {};
  vm.runInContext(
    between('function switchControl(', "// The TV's gradient row") +
      between('let luaDraft;', '// Below the grid: the forecast') +
      between('function group(', '// Build only the current tab.'),
    context,
  );
  Object.assign(context.state.labels, {
    configure: 'Configure',
    connected: 'Connected',
    disconnect: 'Disconnect',
    done: 'Done',
    luaConnection: 'Connection',
    luaEditScript: 'Edit script',
  });
  const requests = [];
  const timers = [];
  context.setTimeout = (run) => timers.push(run);
  context.element = () => null;
  const entry = { present: true, column: 0, row: 0, width: 1, height: 1, widget: { lua: 0 } };
  context.state.widgets = [{ ...entry, lua: { name: 'Plant', revision: 'first' } }];
  context.call = async (route, body) => {
    requests.push([route, structuredClone(body)]);
    if (route === 'api/connection') return answer(body);
    if (body.action === 'save')
      return { widgets: [{ ...entry, lua: { name: 'Plant', revision: 'second' } }] };
    return { source: { code: 'return {}', settings: '{}', url: '', lan: false }, manifest };
  };
  context.selectedWidget = { lua: 0 };
  const actions = grid().at(2);
  await actions.children.find((node) => node.textContent === 'Configure').listeners.click();
  await new Promise(setImmediate);
  const groups = () => vm.runInContext('widgetSettings()', context);
  return { context, requests, timers, groups };
}

const walk = (node, found = []) => {
  found.push(node);
  for (const child of node.children ?? []) if (child?.children) walk(child, found);
  return found;
};

test('Configure shows a widget by its settings and connection, without its script', async () => {
  const missing = {
    status: 'missing',
    server: 'https://api.example.org',
    busy: false,
    choices: [],
    submit: 'Sign in',
    note: 'Not encrypted',
    error: null,
    fields: [
      { key: '0', label: 'Email', type: 'email' },
      { key: '1', label: 'Password', type: 'password' },
    ],
  };
  const replies = [
    missing,
    { ...missing, busy: true, note: 'Connecting…' },
    { ...missing, choices: ['Roof', 'Garage'], note: 'Choose an account' },
    { ...missing, status: 'ready', note: '' },
  ];
  const manifest = {
    name: 'Plant',
    connection: { login: {} },
    settings: [{ type: 'boolean', label: 'Rain', key: 'rain', default: true }],
  };
  const { requests, timers, groups } = await configured(manifest, () => replies.shift());
  const [connection, settings] = groups();
  assert.equal(connection.id, 'widget-settings');
  assert.ok(!walk(settings).some((node) => node.textContent?.includes('return {}')));
  const inputs = () => walk(groups()[0]).filter((node) => node.name);
  assert.deepEqual(
    inputs().map(({ type, autocomplete }) => [type, autocomplete]),
    [
      ['email', 'off'],
      ['password', 'off'],
    ],
  );
  const words = () => walk(groups()[0]).map((node) => node.textContent);
  assert.ok(words().includes('Not encrypted'));
  const [email, password] = inputs();
  email.value = 'me@example.org';
  email.listeners.input();
  password.value = 'secret';
  password.listeners.input();
  const form = walk(groups()[0]).find((node) => node.listeners?.submit);
  await form.listeners.submit({ preventDefault() {} });
  assert.deepEqual(requests.at(-1), [
    'api/connection',
    { action: 'connect', revision: 'first', fields: { 0: 'me@example.org', 1: 'secret' } },
  ]);
  // The TV signs in on its own, so the page keeps asking.
  assert.ok(words().includes('Connecting…'));
  await timers.shift()();
  assert.deepEqual(requests.at(-1)[1], { action: 'read', revision: 'first' });
  const garage = walk(groups()[0]).find((node) => node.textContent === 'Garage');
  await garage.listeners.click();
  assert.deepEqual(requests.at(-1)[1], { action: 'choose', index: 1, revision: 'first' });
  assert.ok(words().includes('https://api.example.org') && words().includes('Disconnect'));
  // Nothing typed is left once it is connected.
  assert.equal(inputs().length, 0);
  assert.equal(connection.children[0].textContent, 'Plant · Connection');
  const save = walk(groups()[1]).find((node) => node.textContent === 'Save');
  await save.listeners.click();
  const disconnect = walk(groups()[0]).find((node) => node.textContent === 'Disconnect');
  replies.push(missing);
  await disconnect.listeners.click();
  assert.deepEqual(requests.at(-1)[1], { action: 'disconnect', revision: 'second' });
});

test('Only widgets on Home, or used by a script, show their own settings', () => {
  const { context } = widgetHarness();
  vm.runInContext(
    between('function settingsGroup(', '/** Every request names') +
      between('function widgetCards()', 'function changeWidgets('),
    context,
  );
  context.group = (heading) => ({ heading });
  context.weatherRows = () => [];
  context.marketRows = () => [];
  const weather = { location: null };
  context.state.widgets = [
    { widget: 'weather', number: 1, present: true, weather },
    { widget: { extra_weather: 0 }, number: 2, present: false, weather },
    { widget: { extra_weather: 1 }, number: 3, present: true, weather },
    { widget: { extra_weather: 2 }, number: 4, present: false, used: true, weather },
    { widget: 'crypto', number: 1, present: false, market: { symbol: 'BTC' } },
  ];
  const cards = vm.runInContext('widgetCards()', context);
  assert.deepEqual(
    cards.map((card) => card.id),
    ['settings-{"extra_weather":1}', 'settings-{"extra_weather":2}'],
  );
});

test('Customize saves a separate Weather copy with optional mirror and feed intervals', async () => {
  const { context, editor } = luaHarness();
  const requests = [];
  context.call = async (_, body) => {
    requests.push(structuredClone(body));
    if (body.action === 'export') return { code: 'return {provider="weather"}' };
    if (body.action === 'inspect') return { provider: 'weather' };
    if (body.action === 'save') return { widgets: [] };
    return {};
  };
  const [picker] = editor()[2].children;
  picker.selectedIndex = 1;
  await picker.listeners.change();
  assert.deepEqual(requests, [{ action: 'export', widget: 'weather' }, { action: 'examples' }]);
  const fields = editor();
  await new Promise(setImmediate); // Inspect the copied provider before offering the mirror.
  const option = luaOption(fields, 'mirror');
  const [mirror] = option.children;
  assert.equal(option.hidden, false);
  assert.equal(mirror.checked, false);
  assert.equal(mirror.disabled, true);
  const feeds = {
    rain: { url: 'https://example.org/rain', refresh: 60, auth: 'Weather_1' },
    plex: { url: 'http://192.168.1.10:32400/hubs/continueWatching', lan: true, auth: 'Plex' },
  };
  const images = { poster: { url: 'https://example.org/poster', refresh: 86400 } };
  const save = fields.at(-1).children.at(-1);
  const endpoint = 'https://example.org/forecast';
  luaField(fields, 'JSON · GET', `${endpoint}?latitude=1`);
  mirror.checked = true;
  mirror.listeners.change();
  assert.equal(luaOption(fields, 'lan').children[0].disabled, true);
  await save.listeners.click();
  assert.equal(requests.at(-1).action, 'inspect');
  luaField(fields, 'JSON · GET', endpoint);
  for (const auth of ['1key', 'bad alias', 'a'.repeat(33), 42]) {
    luaField(fields, 'ctx.feeds · JSON · GET', JSON.stringify({ rain: { ...feeds.rain, auth } }));
    await save.listeners.click();
    assert.equal(requests.at(-1).action, 'inspect');
  }
  luaField(fields, 'ctx.feeds · JSON · GET', JSON.stringify(feeds));
  for (const refresh of [59, 60.5, 86401]) {
    luaField(
      fields,
      'ui.image · JSON · GET',
      JSON.stringify({ poster: { ...images.poster, refresh } }),
    );
    await save.listeners.click();
    assert.equal(requests.at(-1).action, 'inspect');
  }
  luaField(fields, 'ui.image · JSON · GET', JSON.stringify(images));
  await save.listeners.click();
  assert.ok(!('replace' in requests.at(-1)));
  assert.equal(requests.at(-1).previous, null);
  assert.deepEqual(requests.at(-1).source, {
    code: 'return {provider="weather"}',
    settings: '{}',
    url: endpoint,
    lan: false,
    mirror: true,
    feeds,
    images,
  });
});

test('Lua templates use offline sample objects and never inherit action or inventory grants', async () => {
  const { context, editor } = luaHarness();
  const example = (file) =>
    fs.readFile(new URL(`../skills/luma-widget/examples/${file}`, import.meta.url), 'utf8');
  const examples = { clock: 'return {}' };
  const templates = ['lights', 'media', 'visitors'];
  for (const key of templates) {
    examples[key] = await example(`${key}.lua`);
    examples[`${key}Sample`] = JSON.parse(await example(`${key}.json`));
  }
  const requests = [];
  context.call = async (_, body) => {
    requests.push(structuredClone(body));
    if (body.action === 'examples') return examples;
    if (body.action === 'inspect')
      return body.code.includes('provider="apps"') ? { provider: 'apps' } : {};
    if (body.action === 'preview')
      return { manifest: { name: 'Test', width: 1, height: 1 }, rows: [] };
    return { widgets: [] };
  };
  await editor()[0].children[0].listeners.click();
  const initial = editor();
  await luaField(initial, 'Lua 5.4', 'return {provider="apps"}').listeners.change();
  const inventory = luaOption(initial, 'inventory');
  assert.equal(inventory.hidden, false);
  assert.equal(inventory.children[1].textContent, 'Apps · inventory');
  const [grant] = inventory.children;
  assert.equal(grant.checked, false);
  grant.checked = true;
  grant.listeners.change();
  assert.equal(luaField(initial, 'JSON · GET').disabled, true);
  luaField(initial, 'actions · JSON', '{"open":{"app":"com.example.app"}}');
  luaField(initial, 'ctx.feeds · JSON · GET', '{invalid');
  for (const key of templates) {
    const template = editor()[1].children.find((node) => node.textContent === `${key}.lua`);
    await template.listeners.click();
    const fields = editor();
    assert.equal(luaOption(fields, 'inventory').hidden, true);
    assert.equal(luaField(fields, 'actions · JSON').value, '');
    await fields.at(-1).children[0].listeners.click();
    assert.deepEqual(requests.at(-1), {
      action: 'preview',
      source: { code: examples[key], settings: '{}', lan: false, url: '' },
      sample: JSON.stringify(examples[`${key}Sample`]),
    });
  }
  await editor().at(-1).children.at(-1).listeners.click();
  assert.deepEqual(requests.at(-1).source, requests.at(-2).source);
  assert.equal(requests.at(-1).sample, undefined);
});

test('Lua inventory requires opt-in and importing into an existing widget removes its grants', async () => {
  const { context, editor } = luaHarness();
  const revision = 'abcdefgh';
  context.state.widgets.push({ widget: { lua: 0 }, lua: { name: 'TV', revision } });
  const calendar = { url: 'https://example.org/calendar', refresh: 3600 };
  const installed = {
    feeds: { calendar: { ...calendar, auth: 'Calendar_2' } },
    code: 'return {provider="inputs"}',
    settings: '{}',
    lan: false,
    url: '',
    inventory: true,
    actions: { open: { app: 'com.example.app' } },
  };
  const requests = [];
  context.call = async (_, body) => {
    requests.push(structuredClone(body));
    if (body.action === 'read')
      return { source: structuredClone(installed), manifest: { provider: 'inputs' } };
    if (body.action === 'inspect') return { provider: 'inputs' };
    return { widgets: [] };
  };
  await editor()[0].children[0].listeners.click();
  const fields = editor();
  const [grant, label] = luaOption(fields, 'inventory').children;
  assert.equal(label.textContent, 'Inputs · inventory');
  assert.equal(grant.checked, true);
  assert.deepEqual(JSON.parse(luaField(fields, 'actions · JSON').value), installed.actions);
  const file = fields[1].children.find((node) => node.type === 'file');
  file.isConnected = true;
  file.files = [new Blob([installed.code])];
  await file.listeners.change();
  const edited = editor();
  await new Promise(setImmediate);
  assert.equal(luaOption(edited, 'inventory').hidden, false);
  const [consent] = luaOption(edited, 'inventory').children;
  assert.equal(consent.checked, false);
  assert.equal(luaField(edited, 'actions · JSON').value, '');
  assert.deepEqual(JSON.parse(luaField(edited, 'ctx.feeds · JSON · GET').value), { calendar });
  luaField(edited, 'JSON · GET', 'https://example.org/inputs');
  assert.equal(consent.disabled, true);
  luaField(edited, 'JSON · GET', '');
  assert.equal(consent.disabled, false);
  consent.checked = true;
  consent.listeners.change();
  await edited.at(-1).children.at(-1).listeners.click();
  assert.deepEqual(requests.at(-1), {
    action: 'save',
    previous: revision,
    source: {
      code: installed.code,
      settings: '{}',
      lan: false,
      url: '',
      inventory: true,
      feeds: { calendar },
    },
  });
});

test('Lua clearing the primary URL returns to native weather; reset targets only the installed revision', async () => {
  const { context, editor } = luaHarness();
  const revision = 'abcdefgh';
  const widgets = [{ widget: { lua: 0 }, lua: { name: 'Sky', revision } }];
  context.state.widgets = widgets;
  const requests = [];
  context.call = async (_, body) => {
    requests.push(structuredClone(body));
    if (body.action === 'read')
      return {
        source: {
          code: 'return {}',
          settings: '{}',
          url: 'https://example.org/weather',
          lan: false,
          mirror: true,
        },
        manifest: { provider: 'weather' },
      };
    return { widgets };
  };
  await editor()[0].children[0].listeners.click();
  const fields = editor();
  const [mirror] = luaOption(fields, 'mirror').children;
  assert.equal(mirror.checked, true);
  luaField(fields, 'JSON · GET', '');
  assert.equal(mirror.checked, false);
  await fields.at(-1).children.at(-1).listeners.click();
  assert.deepEqual(requests.at(-1).source, {
    code: 'return {}',
    settings: '{}',
    url: '',
    lan: false,
  });
  await editor()[0].children[0].listeners.click();
  const file = editor()[1].children.find((node) => node.type === 'file');
  file.isConnected = true;
  file.files = [new Blob(['return {}'])];
  await file.listeners.change();
  const installed = editor();
  assert.equal(luaOption(installed, 'mirror').children[0].checked, false);
  assert.equal(luaField(installed, 'JSON · GET').value, 'https://example.org/weather');
  luaField(installed, 'actions · JSON', '{invalid');
  const reset = installed.at(-1).children.find((node) => node.textContent === 'Reset · ctx.state');
  await reset.listeners.click();
  assert.equal(requests.at(-1).action, 'read');
  await reset.listeners.click();
  assert.deepEqual(requests.at(-1), { action: 'reset', revision });
  assert.equal(editor()[0].children[0].textContent, 'Sky');
});

test('skill installation command can be copied on HTTPS or selected on local HTTP', async () => {
  const { context } = widgetHarness();
  vm.runInContext(between('let luaDraft;', '// Below the grid:'), context);
  const [field, copy] = vm.runInContext('luaEditor()', context).children.at(-1)
    .children[1].children;
  let selected = false;
  field.select = () => {
    selected = true;
  };
  context.navigator = {};
  await copy.listeners.click();
  assert.ok(selected);
  assert.equal(context.document.activeElement, field);
  let copied;
  context.navigator.clipboard = {
    writeText(text) {
      copied = text;
    },
  };
  context.setTimeout = () => {};
  await copy.listeners.click();
  assert.equal(copied, 'npx skills add ecklf/lg-luma --skill luma-widget');
});

test('one Add picker lists missing widgets and commits the typed widget only on placement', async () => {
  const { context, calls, grid } = widgetHarness();
  const [, , actions] = grid();
  assert.equal(actions.children.length, 2);
  const [picker, reset] = actions.children;
  assert.equal(reset.textContent, 'Reset');
  const [select] = picker.children;
  assert.equal(select.attributes['aria-label'], 'Add widget');
  assert.deepEqual(
    select.children.map((option) => option.textContent),
    ['Add', 'Weather', 'Stocks'],
  );
  select.value = select.children[1].value;
  select.listeners.change();
  const [board, , placing] = grid();
  assert.equal(placing.children[0].children[0].children[1].selected, true);
  assert.equal(board.children[0].disabled, true);
  assert.equal(board.children[1].disabled, false);
  assert.equal(calls.length, 0);
  board.children[1].listeners.click();
  await context.queue;
  assert.deepEqual(JSON.parse(JSON.stringify(calls)), [
    {
      route: 'api/widgets',
      body: { action: 'add', widget: { extra_weather: 0 }, column: 1, row: 0 },
      settings: { action: 'add', widget: { extra_weather: 0 }, column: 1, row: 0 },
    },
  ]);
});

test('Invoke Endpoint opens a fresh form or configures the selected endpoint by ID', () => {
  const { context, calls, grid } = widgetHarness();
  const tile = { id: 'custom.lamp', title: 'Lamp', method: 'POST' };
  context.state.tiles = [tile];
  context.state.tileLimit = 64;
  context.state.labels.invokeEndpoint = 'Invoke Endpoint';
  context.state.labels.configure = 'Configure';
  const opened = [];
  context.editEndpoint = (entry) => opened.push(entry);
  const select = grid()[2].children[0].children[0];
  const option = select.children.at(-1);
  assert.equal(option.textContent, 'Invoke Endpoint');
  select.value = option.value;
  select.listeners.change();
  context.selectedWidget = { shortcut: 0 };
  context.state.widgets.push({
    widget: context.selectedWidget,
    shortcut: tile.id,
    present: true,
    column: 1,
    row: 0,
    width: 1,
    height: 1,
  });
  const configure = grid()[2].children[0];
  assert.equal(configure.textContent, 'Configure');
  configure.listeners.click();
  assert.deepEqual(opened, [undefined, tile]);
  assert.equal(calls.length, 0);
});

test('the Add picker can cancel placement without saving', async () => {
  const { context, calls, grid } = widgetHarness();
  context.selectedWidget = 'stocks';
  const select = grid()[2].children[0].children[0];
  assert.equal(select.children[0].textContent, 'Cancel');
  select.value = select.children[0].value;
  select.listeners.change();
  await context.queue;
  assert.equal(context.selectedWidget, null);
  assert.equal(calls.length, 0);
});

test('widget reset requires confirmation and Cancel preserves pending placement', async () => {
  const { context, calls, grid } = widgetHarness();
  context.selectedWidget = 'stocks';
  const [, , actions, dialog] = grid();
  const [cancel, confirm] = dialog.children[2].children;
  const reset = actions.children.at(-1);
  reset.listeners.click();
  assert.equal(dialog.open, true);
  assert.equal(cancel.autofocus, true);
  assert.equal(dialog.children[1].textContent, context.state.labels.resetWidgetsHint);
  cancel.listeners.click();
  await context.queue;
  assert.equal(dialog.open, false);
  assert.equal(context.selectedWidget, 'stocks');
  assert.equal(calls.length, 0);
  reset.listeners.click();
  confirm.listeners.click();
  await context.queue;
  assert.equal(dialog.open, false);
  assert.equal(context.selectedWidget, null);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].settings.action, 'reset');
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

function remoteHarness() {
  const { context, elements, calls } = harness();
  Object.assign(context, {
    tab: 'general',
    navigator: {},
    remoteOpen: true,
    previewOnScreen: false,
    previewEnabled: false,
    previewError: '',
    tvReading: null,
    powerArmed: false,
    screen: { classList: { toggle() {} }, parentElement: { classList: { contains: () => false } } },
    showInputs() {},
    showSleep() {},
    watchTv() {},
    localStorage: { setItem() {} },
    refreshPreview() {},
    stopPreview() {},
    closeRemoteDialogs() {},
  });
  const buttons = ['quick', 'advanced', 'up', 'menu', 'switcher', 'back', 'home'].map((key) => {
    const button = context.element(`key-${key}`);
    button.dataset.key = key;
    return button;
  });
  context.element('remote').querySelectorAll = (selector) => {
    assert.equal(selector, '[data-key]', 'bind and update keys in both handset rows');
    return buttons;
  };
  vm.runInContext(between('function press(key)', '/* ---------- Whole TV:'), context);
  return { context, elements, calls };
}

test('Remote App Switcher requires connected Full Control but not a live preview', () => {
  const { context, elements, calls } = remoteHarness();
  const switcher = elements.get('key-switcher');
  const quick = elements.get('key-quick');
  const advanced = elements.get('key-advanced');
  context.state.labels.advancedSettings = 'Erweiterte Einstellungen';
  context.state.labels.quickSettings = 'Schnelleinstellungen';
  context.state.labels.appSwitcher = 'App-Umschalter';
  context.showRemote();
  assert.equal(switcher.attributes['aria-label'], 'App-Umschalter');
  assert.equal(switcher.title, 'App-Umschalter');
  assert.equal(quick.attributes['aria-label'], 'Schnelleinstellungen');
  assert.equal(advanced.attributes['aria-label'], 'Erweiterte Einstellungen');
  assert.equal(advanced.disabled, true);
  assert.equal(quick.disabled, true);
  assert.equal(switcher.disabled, true, 'Full Control is off even though the status is ready');
  for (const key of ['back', 'home', 'menu'])
    assert.equal(elements.get(`key-${key}`).disabled, false);

  context.state.settings.tv_remote = true;
  context.showRemote();
  assert.equal(elements.get('preview-panel').hidden, true);
  assert.equal(switcher.disabled, false);
  switcher.listeners.click();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].route, 'api/key');
  assert.equal(calls[0].settings.key, 'switcher');
  assert.equal(quick.disabled, false);
  quick.listeners.click();
  assert.equal(calls[1].settings.key, 'quick');
  assert.equal(advanced.disabled, false);
  advanced.listeners.click();
  assert.equal(calls[2].settings.key, 'advanced');

  context.state.tvRemote = 'unavailable';
  context.showRemote();
  assert.equal(switcher.disabled, true, 'losing Full Control disables the switcher again');
  assert.equal(advanced.disabled, true);
  assert.equal(quick.disabled, true);
  assert.equal(elements.get('key-home').disabled, false);
});

test('Remote navigation works without video and narrow screens require an explicit preview', () => {
  const { context, elements } = remoteHarness();
  const arrow = elements.get('key-up');
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('stage').hidden, false);
  assert.equal(elements.get('settings-panel').hidden, true);
  assert.equal(elements.get('preview-panel').hidden, true);
  assert.equal(arrow.disabled, false, 'navigation remains usable with the preview off');
  context.state.settings.tv_remote = true;
  context.state.runtime = 'Luma 3.21.1 · abcdef1234\nexe: /usr/bin/com.webos.app.home';
  context.state.tvRemote = 'unavailable';
  context.state.tvRemoteError = 'wss://127.0.0.1:3001: connect/upgrade: refused';
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('tv-remote-error').hidden, false);
  assert.match(elements.get('tv-remote-error').textContent, /connect\/upgrade/);
  assert.match(elements.get('tv-remote-error').textContent, /abcdef1234/);
  context.state.settings.tv_remote = false;
  vm.runInContext('showRemote()', context);
  assert.equal(elements.get('tv-remote-error').textContent, context.state.runtime);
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
});

test('wide preview follows layout until explicitly closed, and never polls on Settings', async () => {
  const { context, elements } = harness();
  let resize;
  let docked;
  const media = {
    matches: true,
    addEventListener: (_, handler) => {
      resize = handler;
    },
  };
  const screen = {
    classList: { toggle() {}, remove() {} },
    parentElement: { classList: { contains: () => false, remove() {} } },
  };
  context.document.querySelector = () => screen;
  context.document.visibilityState = 'visible';
  context.window.matchMedia = () => media;
  const requests = [];
  Object.assign(context, {
    remoteOpen: false,
    tab: 'general',
    tvReading: null,
    powerArmed: false,
    strings: { livePreview: 'Live preview' },
    localStorage: { setItem() {} },
    showInputs() {},
    showSleep() {},
    watchTv() {},
    iosPreview() {},
    pictureInPicture: ({ close, onClose }) => {
      close.addEventListener('click', onClose);
      return {
        sync: (inline) => {
          docked = inline;
        },
      };
    },
    AbortController,
    setTimeout,
    clearTimeout,
    fetch: (_, { signal }) => {
      requests.push(signal);
      return new Promise((_, reject) =>
        signal.addEventListener('abort', () => reject(signal.reason)),
      );
    },
  });
  const image = context.element('preview');
  image.classList.remove = () => {};
  image.removeAttribute = () => {};
  vm.runInContext(
    between('const screen = document.querySelector', '// A change made here') +
      between('function showRemote()', "element('view-toggle').addEventListener"),
    context,
  );
  await context.refreshPreview();
  assert.equal(requests.length, 0);
  context.openPage(true);
  assert.equal(docked, true);
  assert.equal(elements.get('preview-panel').hidden, false);
  assert.equal(elements.get('preview-caption').textContent, 'Live preview');
  assert.equal(requests.length, 1);
  media.matches = false;
  resize();
  await new Promise(setImmediate);
  assert.equal(docked, false);
  assert.equal(requests[0].aborted, true);
  assert.equal(elements.get('preview-panel').hidden, true);
  media.matches = true;
  resize();
  assert.equal(requests.length, 2);
  elements.get('pip-close').listeners.click();
  await new Promise(setImmediate);
  assert.equal(requests[1].aborted, true);
  assert.equal(elements.get('preview-resume').hidden, false);
  assert.equal(context.document.activeElement, elements.get('preview-toggle'));
  context.openPage(false);
  context.openPage(true);
  media.matches = false;
  resize();
  media.matches = true;
  resize();
  assert.equal(requests.length, 2, 'an explicit close survives navigation and resize');
  elements.get('preview-resume').listeners.click();
  assert.equal(requests.length, 3);
  assert.equal(elements.get('preview-resume').hidden, true);
  context.openPage(false);
  assert.equal(requests[2].aborted, true);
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
    nativePip: undefined,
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

test('only active native PiP keeps an opted-in preview polling with the document hidden', async () => {
  let requests = 0;
  const context = vm.createContext({
    state: {},
    remoteOpen: true,
    previewRunning: false,
    previewEnabled: true,
    previewGeneration: 0,
    previewFrame: '',
    previewController: undefined,
    document: { visibilityState: 'hidden' },
    nativePip: { active: false },
    AbortController,
    setTimeout,
    clearTimeout,
    connectionStatus() {},
    screen: { classList: { remove() {} } },
    fetch: async () => {
      requests++;
      context.nativePip.active = false;
      return { status: 204 };
    },
  });
  vm.runInContext(between('async function refreshPreview(', 'function stopPreview('), context);
  await context.refreshPreview();
  assert.equal(requests, 0);
  context.nativePip.active = true;
  await context.refreshPreview();
  assert.equal(requests, 1);
  assert.equal(context.previewRunning, false);
});

test('a hidden preview stays idle and hiding it aborts and discards an in-flight response', async () => {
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
    document: { visibilityState: 'visible', querySelector() {} },
    AbortController,
    setTimeout,
    clearTimeout,
    element: () => ({ addEventListener() {} }),
    pictureInPicture: () => ({ sync() {} }),
    wideRemote: { matches: false, addEventListener() {} },
    previewChoice: undefined,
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

test('center selection is larger and textless, navigation icons are centered and playback uses matching SVGs', async () => {
  const html = await fs.readFile(
    new URL('../assets/web-access/index.html', import.meta.url),
    'utf8',
  );
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.match(html, /data-key="ok" class="dpad-ok"><\/button>/);
  assert.match(css, /--center-key:\s*calc\(var\(--pad-key, 56px\) \* 1\.3\)/);
  assert.match(css, /\.remote-top\s*\{[^}]*grid-template-columns:\s*repeat\(5,/);
  assert.match(css, /\.remote-side\s*\{[^}]*grid-template-columns:\s*repeat\(4,/);
  assert.match(
    css,
    /\.remote-side \.pill-button\s*\{[^}]*align-items:\s*center;[^}]*justify-content:\s*center;/s,
  );
  assert.equal((html.match(/class="playback-icon"/g) ?? []).length, 2);
  assert.doesNotMatch(html, /▶|❚/);
  assert.match(source, /ok:\s*strings.select/);
  assert.equal((html.match(/class="dpad-chevron"/g) ?? []).length, 4);
  assert.match(css, /\.dpad \.dpad-ok\s*\{[^}]*background:\s*#161a1f/s);
  assert.equal((css.match(/clip-path:\s*polygon\(/g) ?? []).length, 4);
});

test('settings reserve scrollbar space and the category label is not a visible heading', async () => {
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.match(css, /html\s*\{[^}]*scrollbar-gutter:\s*stable/s);
  assert.match(css, /\.panel\s*\{[^}]*width:\s*100%;/s);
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

function whatsNewHarness(lang = 'en') {
  const { context, calls, elements, documentListeners } = pairingDialogHarness();
  const replayHint =
    'You can revisit this guide in Settings › System › What’s new.\nTo stop seeing guides, turn off “Show What’s new updates”.';
  const guide = {
    version: '3.26.0',
    finishTitle: 'Finish What’s New?',
    replayHint,
    replayLines: [
      {
        before: 'You can revisit this guide in ',
        label: 'Settings › System › What’s new',
        after: '.',
      },
      {
        before: 'To stop seeing guides, turn off “',
        label: 'Show What’s new updates',
        after: '”.',
      },
    ],
    slides: [
      {
        title: 'Revised App Switcher',
        body: 'Thanks to everyone who shared feedback in GitHub issues! Choose how the cards move and whether to show the time and date.',
        note: 'Settings › General › App Switcher',
        image: 'api/whats-new/0',
      },
      {
        title: 'Quick Settings',
        body: 'Press Down in the App Switcher to switch inputs, adjust brightness or change picture and sound modes.',
        note: null,
        credit: 'Inspired by webOS Quick Menu.',
        image: 'api/whats-new/1',
      },
      {
        title: 'Advanced settings',
        body: 'Press Down past “Screen off” to open Advanced. Fine-tune the picture, adjust gaming settings or check the video signal.',
        note: null,
        image: 'api/whats-new/2',
      },
      {
        title: 'Weather Forecast',
        body: 'See temperature, sunshine and precipitation in two-hour steps, plus daily highs and lows.\n\nCompact (2 × 2): 12 hours, 3 days\nWide (4 × 2): 24 hours, 6 days',
        note: 'Settings › Widgets › Add widget › Weather Forecast',
        image: 'api/whats-new/3',
      },
      { title: 'Thanks for using Luma.', body: null, note: replayHint, image: 'api/whats-new/4' },
    ],
  };
  Object.assign(context.state.labels, {
    whatsNew: 'What’s new',
    whatsNewAutomatic: 'Show What’s new updates',
    updateNotifications: 'Notifications',
    whatsNewNext: 'Next',
    whatsNewPrevious: 'Previous',
    whatsNewExit: lang === 'he' ? 'יציאה' : 'Exit',
    whatsNewFinish: 'Finish',
    cancel: 'Cancel',
    close: 'Close',
  });
  context.state.system = { tv_input: 'on' };
  context.state.settings.show_whats_new = true;
  context.state.settings.update_notifications = true;
  context.element('key-back').querySelector = (selector) => {
    assert.equal(selector, 'svg');
    return { cloneNode: () => ({ icon: 'back' }) };
  };
  context.document.documentElement = {};
  context.document.visibilityState = 'visible';
  context.document.body.append = (dialog) => {
    dialog.remove = () => elements.delete(dialog.id);
  };
  const section = context.element('sections');
  const rows = () => section.children[1].children[0].children;
  const dialog = () => elements.get('whats-new-dialog');
  context.document.querySelector = (selector) => selector === 'dialog[open]' && dialog()?.open;
  const { element, call } = context;
  let poll;
  Object.assign(context, {
    URL,
    AbortController,
    location: new URL('http://luma.test/'),
    PairingNeeded: class extends Error {},
    navigator: { userAgent: 'Android' },
    matchMedia: () => ({ matches: false }),
    strings: { lang, pairedAs: 'Paired as {device}' },
    tab: 'system',
    homeGuideDismissed: false,
    remoteOpen: false,
    cancelStockSearch: undefined,
    showMapperPrompt: () => false,
    sections: () => ({ system: context.systemSection }),
    renderCategories() {},
    showRemote() {},
    choiceRow: () => ({}),
    element: (id) => (id === 'whats-new-open' ? rows()[0] : element(id)),
    setInterval(callback) {
      poll = callback;
    },
    async call(route, body) {
      if (body !== undefined) return { ...context.state, ...(await call(route, body)) };
      calls.push({ route });
      return route === 'api/settings' ? { ...context.state } : guide;
    },
    apply(result) {
      context.state = result;
      context.render();
    },
  });
  vm.runInContext(
    between('// On a computer the keyboard works too', '/* ---------- Controls') +
      between('function switchControl(', 'function choiceControl(') +
      between('function homeScreenGuide()', 'let shortcutAsked') +
      between('async function replayWhatsNew()', 'function controlCenterSection(') +
      between('// Follow system tasks', '/* ---------- Own photos') +
      between('function render()', 'function show(view)'),
    context,
  );
  context.render();
  return { context, calls, section, rows, dialog, guide, poll, documentListeners };
}

test('System can mute update notifications independently of What’s new', async () => {
  const { section, calls, context } = whatsNewHarness();
  const input = section.children[0].children[0].children[1].querySelector('input');
  assert.equal(input.attributes['aria-label'], 'Notifications');
  assert.equal(input.checked, true);
  input.checked = false;
  input.listeners.change();
  await context.queue;
  assert.equal(calls[0].route, 'api/settings?change=update_notifications');
  assert.equal(calls[0].settings.update_notifications, false);
  assert.equal(calls[0].settings.show_whats_new, true);
});

test('System keeps manual replay available after opting out of automatic guides', async () => {
  const { section, rows, calls, context, dialog, guide } = whatsNewHarness();
  assert.equal(section.children[0].children[0].children[0].className, 'row stacked update-card');
  const [replay, automatic] = rows();
  assert.equal(replay.textContent, 'What’s new');
  assert.equal(replay.attributes['aria-haspopup'], 'dialog');
  assert.equal(section.children[2].className, 'row home-guide');
  assert.equal(calls.length, 0);
  assert.equal(automatic.id, 'whats-new-updates');
  const input = automatic.querySelector('input');
  assert.equal(input.attributes['aria-label'], 'Show What’s new updates');
  assert.equal(input.checked, true);
  input.checked = false;
  input.listeners.change();
  await context.queue;
  assert.equal(calls[0].route, 'api/settings?change=show_whats_new');
  assert.equal(calls[0].settings.show_whats_new, false);
  assert.equal(rows()[1].querySelector('input').checked, false);
  assert.equal(rows()[0].textContent, 'What’s new');
  await rows()[0].listeners.click();
  const [, content, actions] = dialog().children;
  for (const slide of guide.slides) {
    assert.equal(content.children[0].textContent, slide.title);
    actions.children[1].listeners.click();
  }
  assert.equal(dialog(), undefined);
  assert.equal(context.state.settings.show_whats_new, false);
  assert.deepEqual(calls.slice(1), [{ route: 'api/whats-new' }]);
});

function checkReplayNote(note, guide) {
  assert.equal(note.className, 'muted');
  assert.deepEqual(
    note.children.filter((child) => child.tagName === 'STRONG').map((child) => child.textContent),
    guide.replayLines.map((line) => line.label),
  );
  assert.equal(note.children.map((child) => child.textContent ?? child).join(''), guide.replayHint);
}

test('five-page replay survives a System poll and returns focus to the new trigger', async () => {
  const { context, calls, rows, dialog, guide, poll } = whatsNewHarness();
  const trigger = rows()[0];
  await trigger.listeners.click();
  const [header, content, actions] = dialog().children;
  const [previous, next] = actions.children;
  assert.equal(dialog().attributes['aria-label'], 'What’s new');
  assert.equal(content.attributes['aria-live'], 'polite');
  assert.equal(previous.textContent, 'Previous');
  assert.equal(context.document.activeElement, next);
  function checkPage(index) {
    const slide = guide.slides[index];
    const last = index === 4;
    assert.equal(
      header.children[0].textContent,
      index === 0 ? `What’s new · ${guide.version}` : `${index + 1} / 5`,
    );
    assert.equal(previous.hidden, index === 0);
    assert.equal(next.textContent, last ? 'Finish' : 'Next');
    assert.deepEqual(
      content.children.slice(0, last ? -2 : -1).map((child) => child.textContent),
      [slide.title, slide.body, !last && slide.note, slide.credit].filter(Boolean),
    );
    if (slide.note && !last) assert.equal(content.children.at(-2).className, 'whats-new-path');
    if (slide.credit) assert.equal(content.children.at(-2).className, 'whats-new-credit');
    const image = content.children.at(-1);
    assert.equal(image.src, `http://luma.test/api/whats-new/${index}`);
    assert.equal(image.alt, '');
    assert.deepEqual([image.width, image.height], last ? [268, 146] : [640, 360]);
  }
  checkPage(0);
  next.listeners.click();
  poll();
  await new Promise(setImmediate);
  assert.notEqual(trigger, rows()[0]);
  assert.equal(dialog().open, true);
  checkPage(1);
  previous.listeners.click();
  checkPage(0);
  for (let page = 1; page < 5; page++) {
    next.listeners.click();
    checkPage(page);
  }
  checkReplayNote(content.children[1], guide);
  previous.listeners.click();
  checkPage(3);
  next.listeners.click();
  checkPage(4);
  next.listeners.click();
  assert.equal(dialog(), undefined);
  assert.equal(context.document.activeElement, rows()[0]);
  assert.deepEqual(calls, [{ route: 'api/whats-new' }, { route: 'api/settings' }]);
});

test('replay mirrors arrows and confirms native Back without sending TV keys', async () => {
  for (const lang of ['en', 'he']) {
    const { context, calls, rows, dialog, guide, documentListeners } = whatsNewHarness(lang);
    await rows()[0].listeners.click();
    context.remoteOpen = true;
    const key = (name) => {
      let prevented = false;
      const event = { key: name, preventDefault: () => (prevented = true) };
      dialog().listeners.keydown(event);
      documentListeners.keydown(event);
      return prevented;
    };
    const back = () => {
      let prevented = false;
      dialog().listeners.cancel({ preventDefault: () => (prevented = true) });
      assert.equal(prevented, true);
    };
    const [header, content, actions, question] = dialog().children;
    const [cancel, finish] = question.children[2].children;
    const forward = lang === 'he' ? 'ArrowLeft' : 'ArrowRight';
    const exit = header.children[1];
    assert.equal(exit.textContent, context.state.labels.whatsNewExit);
    assert.equal(exit.attributes['aria-label'], exit.textContent);
    assert.equal(exit.children[0].icon, 'back');
    assert.equal(key(forward), true);
    assert.equal(exit.textContent, '×');
    assert.equal(exit.attributes['aria-label'], 'Close');
    assert.equal(header.children[0].dir, 'ltr', 'progress keeps the current page before the total');
    const quick = content.children[0];
    assert.equal(quick.textContent, 'Quick Settings');
    back();
    assert.equal(question.hidden, false);
    assert.equal(question.children[0].textContent, guide.finishTitle);
    checkReplayNote(question.children[1], guide);
    assert.equal(content.hidden && actions.hidden, true);
    assert.equal(cancel.textContent, 'Cancel');
    assert.equal(context.document.activeElement, cancel);
    key(forward);
    back();
    assert.equal(question.hidden, true);
    assert.equal(content.hidden, false);
    assert.equal(content.children[0], quick, 'resume the same slide, without a reload');
    key(lang === 'he' ? 'ArrowRight' : 'ArrowLeft');
    assert.equal(header.children[0].dir, lang === 'he' ? 'rtl' : 'ltr');
    assert.equal(content.children[0].textContent, 'Revised App Switcher');
    assert.equal(exit.textContent, context.state.labels.whatsNewExit);
    exit.listeners.click();
    assert.equal(context.document.activeElement, cancel);
    cancel.listeners.click();
    assert.equal(question.hidden, true);
    assert.equal(context.document.activeElement, actions.children[1]);
    for (const hidden of [false, true, false]) {
      assert.equal(key('Escape'), true);
      assert.equal(question.hidden, hidden);
    }
    assert.equal(finish.textContent, 'Finish');
    finish.listeners.click();
    assert.equal(dialog(), undefined);
    assert.equal(context.document.activeElement, rows()[0]);
    assert.deepEqual(calls, [{ route: 'api/whats-new' }]);
  }
});

test('unpairing closes replay and discards an outstanding guide response', async () => {
  const { context, rows, dialog, guide } = whatsNewHarness();
  let respond, request;
  context.call = (_route, _body, signal) =>
    new Promise((resolve) => {
      request = signal;
      respond = resolve;
    });
  const pending = rows()[0].listeners.click();
  const content = dialog().children[1];
  context.startPairing();
  assert.equal(request.aborted, true);
  respond(guide);
  await pending;
  assert.equal(dialog(), undefined);
  assert.equal(content.children.length, 0);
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

test('returning to automatic clock format sends an explicit null override', async () => {
  const { context, calls } = harness();
  vm.runInContext("change('hour_24', null)", context);
  await context.queue;
  assert.equal(calls[0].route, 'api/settings?change=hour_24');
  assert.equal(calls[0].settings.hour_24, null);
});

test('ordinary settings retain their existing route', async () => {
  const { context, calls } = harness();
  vm.runInContext("change('show_seconds', true)", context);
  await context.queue;
  assert.equal(calls[0].route, 'api/settings');
});

test('Content panel shows read-only Jellyfin status and connected controls', async () => {
  const { context } = harness();
  const groups = vm.runInContext('contentSection()', context);
  const copy = groups.flatMap((item) => texts(item));
  assert.ok(copy.includes('Connected'));
  assert.ok(copy.includes('Media') || copy.some((line) => line.includes('Media')));
  assert.ok(copy.includes('Account: Alex'));
  assert.ok(copy.includes('Playback app'));
  assert.ok(copy.includes('Home rows'));
  assert.ok(copy.includes('Continue Watching'));
  assert.ok(copy.includes('Next Up'));
  assert.ok(copy.includes('Recently Added'));
  assert.ok(copy.includes('Sign out'));
  const switches = groups.flatMap((item) => find(item, (node) => node.type === 'checkbox'));
  assert.equal(switches.length, 3);
  const playbacks = groups.flatMap((item) =>
    find(item, (node) => node.name === 'jellyfin-playback'),
  );
  assert.equal(playbacks.length, 1);
  assert.ok(copy.includes('Direct play'));
  const direct = groups.flatMap((item) =>
    find(item, (node) => node.className === 'capability-chip direct'),
  );
  assert.equal(direct.length, 1);
  assert.equal(direct[0].textContent, 'Direct play');

  context.state.content = {
    ...context.state.content,
    playbackApp: 'org.jellyfin.webos',
  };
  const appOnlyGroups = vm.runInContext('contentSection()', context);
  const appOnlyCopy = appOnlyGroups.flatMap((item) => texts(item));
  assert.ok(appOnlyCopy.includes('App only'));
  const appOnly = appOnlyGroups.flatMap((item) =>
    find(item, (node) => node.className === 'capability-chip app-only'),
  );
  assert.equal(appOnly.length, 1);
  assert.equal(appOnly[0].textContent, 'App only');
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  assert.match(css, /\.capability-row\s*\{[^}]*margin-top:\s*6px/);
  const directCss = css.match(/\.capability-chip\.direct\s*\{([^}]*)\}/)[1];
  const appOnlyCss = css.match(/\.capability-chip\.app-only\s*\{([^}]*)\}/)[1];
  assert.match(directCss, /background:\s*#255b9e/);
  assert.match(directCss, /color:\s*#fff/);
  assert.match(appOnlyCss, /color:\s*rgba\(213,\s*220,\s*232,\s*0\.78\)/);
  const channel = (value) => {
    const normalized = value / 255;
    return normalized <= 0.03928 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4;
  };
  const luminance = ([r, g, b]) => 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
  const contrast = (a, b) => {
    const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
    return (light + 0.05) / (dark + 0.05);
  };
  assert.ok(
    contrast([255, 255, 255], [0x25, 0x5b, 0x9e]) >= 4.5,
    'Direct play chip needs readable white-on-blue contrast',
  );
  const blendedAppOnly = [213, 220, 232].map((value, index) =>
    Math.round(value * 0.78 + [28, 35, 45][index] * 0.22),
  );
  assert.ok(
    contrast(blendedAppOnly, [28, 35, 45]) >= 4.5,
    'App only chip needs readable contrast on the dark panel',
  );
});

test('Content panel directs unconfigured and expired sessions to the TV', () => {
  for (const [status, guide] of [
    ['not_connected', 'Connect on TV'],
    ['session_expired', 'Sign in on TV'],
  ]) {
    const { context } = harness();
    context.state.content = { ...context.state.content, status };
    const groups = vm.runInContext('contentSection()', context);
    const copy = groups.flatMap((item) => texts(item));
    assert.ok(copy.includes(guide));
    assert.ok(copy.includes('Sign in and server changes stay on the TV.'));
    assert.equal(
      groups.flatMap((item) => find(item, (node) => node.type === 'checkbox')).length,
      0,
    );
    assert.equal(groups.flatMap((item) => find(item, (node) => node.type === 'button')).length, 0);
  }
});

test('Content panel guides a missing saved playback default to another compatible app', async () => {
  const { context, calls } = harness();
  context.state.content = {
    ...context.state.content,
    playbackApp: 'org.example.missing',
    playbackMissing: true,
  };
  const groups = vm.runInContext('contentSection()', context);
  const copy = groups.flatMap((item) => texts(item));
  assert.ok(copy.includes('Not installed — choose another compatible app'));
  const [select] = groups.flatMap((item) =>
    find(item, (node) => node.name === 'jellyfin-playback'),
  );
  assert.equal(select.children[0].textContent, 'Choose an app');
  assert.equal(select.children[0].selected, true, 'placeholder prompts a replacement choice');
  assert.equal(select.children[1].textContent, 'Litefin — Opens selected item');
  assert.equal(
    groups.flatMap((item) => find(item, (node) => node.className.includes('capability-chip')))
      .length,
    0,
    'no capability chip is shown until a replacement app is selected',
  );
  select.value = JSON.stringify('org.litefin.app');
  select.listeners.change();
  await context.queue;
  assert.equal(calls[0].route, 'api/content/jellyfin/playback');
  assert.equal(calls[0].body.appId, 'org.litefin.app');
  assert.equal(calls[0].body.epoch, 'boot-1');
});

test('Content panel uses its dedicated routes with revision, not api/settings', async () => {
  const { context, calls } = harness();
  vm.runInContext("changeJellyfinPlayback('org.jellyfin.webos')", context);
  await context.queue;
  assert.equal(calls[0].route, 'api/content/jellyfin/playback');
  assert.deepEqual(JSON.parse(JSON.stringify(calls[0].body)), {
    appId: 'org.jellyfin.webos',
    epoch: 'boot-1',
    revision: 4,
  });

  vm.runInContext(
    'changeJellyfinHomeRows({ continueWatching: true, nextUp: false, recentlyAdded: true })',
    context,
  );
  await context.queue;
  assert.equal(calls[1].route, 'api/content/jellyfin/home-rows');
  assert.deepEqual(JSON.parse(JSON.stringify(calls[1].body)), {
    continueWatching: true,
    nextUp: false,
    recentlyAdded: true,
    epoch: 'boot-1',
    revision: 4,
  });
  assert.ok(calls.every((call) => !call.route.startsWith('api/settings')));

  const content = between('function contentSection(', 'function group(');
  assert.doesNotMatch(content, /toggleRow\(/);
  assert.match(content, /switchControl\(/);
  const tabs = source.slice(
    source.indexOf('function sections()'),
    source.indexOf('function fitTabs()'),
  );
  assert.match(tabs, /content: contentSection,\s+background:/);
  assert.ok(
    tabs.indexOf('inputs:') === -1 ||
      tabs.indexOf('inputs:') < tabs.indexOf('content: contentSection,'),
  );
  for (const literal of ['Connect on TV', 'Sign in on TV', 'Content']) {
    assert.ok(!source.includes(`'${literal}'`), `raw UI literal: ${literal}`);
  }
});

test('Content rewrite handles stale 409 by applying the refreshed content', async () => {
  const { context, messages } = harness(
    () => true,
    () => {
      const error = new Error('changed');
      error.status = 409;
      error.result = {
        labels: context.state.labels,
        strings: context.strings,
        settings: context.state.settings,
        content: {
          ...context.state.content,
          revision: 9,
          homeRows: { ...context.state.content.homeRows, nextUp: false },
        },
        device: 'Phone',
      };
      return Promise.reject(error);
    },
  );
  vm.runInContext(
    'changeJellyfinHomeRows({ continueWatching: true, nextUp: false, recentlyAdded: true })',
    context,
  );
  await context.queue;
  assert.equal(context.state.content.revision, 9);
  assert.equal(context.state.content.homeRows.nextUp, false);
  assert.deepEqual(messages.at(-1), {
    text: 'Jellyfin settings changed on the TV. Refreshed.',
    error: true,
  });
});

test('Content rewrite ignores a stale 409 snapshot older than the current revision', async () => {
  const { context, messages } = harness(
    () => true,
    () => {
      const error = new Error('changed');
      error.status = 409;
      error.result = {
        labels: context.state.labels,
        strings: context.strings,
        settings: context.state.settings,
        content: {
          ...context.state.content,
          revision: 3,
          homeRows: { ...context.state.content.homeRows, nextUp: false },
        },
        device: 'Phone',
      };
      return Promise.reject(error);
    },
  );
  vm.runInContext(
    'changeJellyfinHomeRows({ continueWatching: true, nextUp: false, recentlyAdded: true })',
    context,
  );
  await context.queue;
  assert.equal(context.state.content.revision, 4);
  assert.equal(context.state.content.homeRows.nextUp, true);
  assert.deepEqual(messages.at(-1), {
    text: 'Jellyfin settings changed on the TV. Refreshed.',
    error: true,
  });
});

test('Sign out asks for browser confirmation and posts idempotently', async () => {
  // Cancel keeps the session and sends nothing.
  const cancelled = harness(() => false);
  let groups = vm.runInContext('contentSection()', cancelled.context);
  let button = groups.flatMap((item) =>
    find(item, (node) => node.type === 'button' && node.className.includes('danger')),
  )[0];
  button.listeners.click();
  await cancelled.context.queue;
  assert.equal(cancelled.calls.length, 0);

  let asked = null;
  const confirmed = harness((text) => {
    asked = text;
    return true;
  });
  groups = vm.runInContext('contentSection()', confirmed.context);
  button = groups.flatMap((item) =>
    find(item, (node) => node.type === 'button' && node.className.includes('danger')),
  )[0];
  button.listeners.click();
  await confirmed.context.queue;
  assert.equal(asked, 'Sign out of Jellyfin on the TV?');
  assert.equal(confirmed.calls[0].route, 'api/content/jellyfin/signout');
  assert.deepEqual(JSON.parse(JSON.stringify(confirmed.calls[0].body)), {});
  assert.deepEqual(confirmed.messages.at(-1), {
    text: 'Signed out of Jellyfin on the TV',
    error: false,
  });
});

test('queued Content mutations use the latest revision', async () => {
  const { context, calls } = harness(
    () => true,
    (route, body, context) => ({
      ...context.state,
      content: { ...context.state.content, revision: context.state.content.revision + 1 },
    }),
  );
  vm.runInContext(
    "changeJellyfinPlayback('org.jellyfin.webos'); changeJellyfinPlayback('org.litefin.app');",
    context,
  );
  await context.queue;
  assert.deepEqual(
    calls.map((call) => call.route),
    ['api/content/jellyfin/playback', 'api/content/jellyfin/playback'],
  );
  assert.equal(calls[0].body.revision, 4);
  assert.equal(calls[1].body.revision, 5);
});

test('queued Content row edits merge against the latest row flags', async () => {
  const { context, calls } = harness(
    () => true,
    (route, body, context) => ({
      ...context.state,
      content: {
        ...context.state.content,
        revision: context.state.content.revision + 1,
        homeRows: {
          continueWatching: body.continueWatching,
          nextUp: body.nextUp,
          recentlyAdded: body.recentlyAdded,
        },
      },
    }),
  );
  vm.runInContext(
    'changeJellyfinHomeRows({ nextUp: false }); changeJellyfinHomeRows({ recentlyAdded: false });',
    context,
  );
  await context.queue;
  assert.equal(calls.length, 2);
  assert.deepEqual(
    { ...calls[0].body },
    {
      continueWatching: true,
      nextUp: false,
      recentlyAdded: true,
      epoch: 'boot-1',
      revision: 4,
    },
  );
  assert.deepEqual(
    { ...calls[1].body },
    {
      continueWatching: true,
      nextUp: false,
      recentlyAdded: false,
      epoch: 'boot-1',
      revision: 5,
    },
  );
});

test('Content pending mutations disable controls until the TV answers', async () => {
  let release;
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  let asked = 0;
  const { context } = harness(
    () => {
      asked += 1;
      return true;
    },
    async (route, _body, context) => {
      if (route === 'api/content/jellyfin/playback') await gate;
      return {
        ...context.state,
        content: { ...context.state.content, revision: 5 },
      };
    },
  );
  let renders = 0;
  context.render = () => {
    renders += 1;
  };
  let groups = vm.runInContext('contentSection()', context);
  const live = groups.flatMap((item) =>
    find(item, (node) => node.attributes['data-content-control'] !== undefined),
  );
  const select = live.find((node) => node.name === 'jellyfin-playback');
  context.document.activeElement = select;
  context.document.querySelectorAll = (selector) =>
    selector === '[data-content-control]' ? live : [];
  vm.runInContext("changeJellyfinPlayback('org.jellyfin.webos')", context);
  assert.equal(context.state.content.playbackApp, 'org.litefin.app');
  assert.equal(renders, 0, 'pending mutation must not rebuild controls immediately');
  assert.equal(select.disabled, true);
  await Promise.resolve();
  const next = vm.runInContext('contentSection()', context);
  const controls = next.flatMap((item) =>
    find(item, (node) => ['checkbox', 'radio', 'button'].includes(node.type)),
  );
  assert.ok(controls.length > 0);
  assert.ok(controls.every((control) => control.disabled === true));
  const danger = groups.flatMap((item) =>
    find(item, (node) => node.type === 'button' && node.className.includes('danger')),
  )[0];
  assert.equal(danger.disabled, true);
  danger.listeners.click();
  assert.equal(asked, 0, 'disabled sign-out is guarded while another mutation is pending');
  release();
  await context.queue;
  assert.equal(renders, 1);
  assert.equal(context.document.activeElement, select, 'focus returns to the edited control');
  groups = vm.runInContext('contentSection()', context);
  const enabled = groups.flatMap((item) =>
    find(item, (node) => ['checkbox', 'radio', 'button'].includes(node.type)),
  );
  assert.ok(enabled.every((control) => !control.disabled));
});

test('Sign out failure reports an error, reloads connected state, and allows retry', async () => {
  let attempts = 0;
  const { context, calls, messages } = harness(
    () => true,
    async (route, _body, context) => {
      if (route === 'api/content/jellyfin/signout') {
        attempts += 1;
        if (attempts === 1) {
          const error = new Error('Sign-out failed. Try again.');
          error.status = 503;
          error.result = { error: error.message };
          throw error;
        }
        return {
          ...context.state,
          content: {
            ...context.state.content,
            revision: 6,
            status: 'not_connected',
            accountName: '',
            playbackApp: '',
            playbackMissing: false,
            playbackApps: [],
          },
        };
      }
      return {
        ...context.state,
        device: 'Phone',
      };
    },
  );
  let groups = vm.runInContext('contentSection()', context);
  let button = groups.flatMap((item) =>
    find(item, (node) => node.type === 'button' && node.className.includes('danger')),
  )[0];
  let reloads = 0;
  context.load = () => {
    reloads += 1;
  };
  button.listeners.click();
  await context.queue;
  assert.equal(attempts, 1);
  assert.equal(reloads, 1);
  assert.equal(calls[0].route, 'api/content/jellyfin/signout');
  assert.equal(context.state.content.status, 'connected');
  assert.ok(messages.some((entry) => entry.text === 'Sign-out failed. Try again.' && entry.error));
  assert.ok(messages.every((entry) => entry.text !== 'Signed out of Jellyfin on the TV'));

  groups = vm.runInContext('contentSection()', context);
  button = groups.flatMap((item) =>
    find(item, (node) => node.type === 'button' && node.className.includes('danger')),
  )[0];
  button.listeners.click();
  await context.queue;
  assert.equal(attempts, 2);
  assert.equal(context.state.content.status, 'not_connected');
  assert.deepEqual(messages.at(-1), {
    text: 'Signed out of Jellyfin on the TV',
    error: false,
  });
  const copy = vm.runInContext('contentSection()', context).flatMap((item) => texts(item));
  assert.ok(copy.includes('Connect on TV'));
  assert.equal(
    vm
      .runInContext('contentSection()', context)
      .flatMap((item) => find(item, (node) => node.type === 'button')).length,
    0,
  );
});

test('Content polling ignores listings with an older revision in the same boot epoch', () => {
  const start = source.indexOf("if (tab === 'system'");
  const end = source.indexOf('} else if (remoteOpen)', start);
  const poll = source.slice(start, end);
  assert.match(poll, /tab === 'content'/);
  assert.match(poll, /contentIsOlder\(result\.content, state\.content\)/);
  assert.match(source, /candidate\.epoch === current\.epoch/);
  assert.match(poll, /apply\(result\)/);
});

test('Content revision tracking resets when the TV restarts with a new epoch', () => {
  const { context } = harness();
  const older = vm.runInContext(
    "contentIsOlder({ epoch: 'boot-2', revision: 1 }, { epoch: 'boot-1', revision: 9 })",
    context,
  );
  const sameBoot = vm.runInContext(
    "contentIsOlder({ epoch: 'boot-1', revision: 1 }, { epoch: 'boot-1', revision: 9 })",
    context,
  );
  const newer = vm.runInContext(
    "contentIsOlder({ epoch: 'boot-1', revision: 10 }, { epoch: 'boot-1', revision: 9 })",
    context,
  );
  assert.equal(older, false);
  assert.equal(sameBoot, true);
  assert.equal(newer, false);
});

test('Content 409 applies a lower revision from a restarted TV epoch', async () => {
  const { context, messages } = harness(
    () => true,
    () => {
      const error = new Error('changed');
      error.status = 409;
      error.result = {
        labels: context.state.labels,
        strings: context.strings,
        settings: context.state.settings,
        content: {
          ...context.state.content,
          epoch: 'boot-2',
          revision: 1,
          homeRows: { ...context.state.content.homeRows, nextUp: false },
        },
        device: 'Phone',
      };
      return Promise.reject(error);
    },
  );
  context.state.content.epoch = 'boot-1';
  context.state.content.revision = 9;
  vm.runInContext(
    'changeJellyfinHomeRows({ continueWatching: true, nextUp: false, recentlyAdded: true })',
    context,
  );
  await context.queue;
  assert.equal(context.state.content.epoch, 'boot-2');
  assert.equal(context.state.content.revision, 1);
  assert.equal(context.state.content.homeRows.nextUp, false);
  assert.deepEqual(messages.at(-1), {
    text: 'Jellyfin settings changed on the TV. Refreshed.',
    error: true,
  });
});

test('paired Remote shortcuts load lazily, block busy changes and allow recovery', async () => {
  const { context } = harness();
  const calls = [];
  const labels = {
    pleaseWait: 'Please wait',
    remoteShortcut: 'Open Luma with',
    remoteShortcutHelp: 'Choose Off to restore the usual action.',
    shortcutConflict: 'Button in use',
    shortcutBlocked: 'Turn off the other remote mapper first',
    shortcutInactive: 'Start Magic Mapper or choose Off',
    shortcutUnavailable: 'Check Homebrew Channel',
  };
  Object.assign(context, {
    tab: 'system',
    strings: { select: 'Select' },
    state: {
      labels,
      system: { shortcut: 'unknown' },
      choices: {
        shortcut: [
          { value: 'off', label: 'Off' },
          { value: 'lg_channels', label: 'LG Channels' },
        ],
      },
    },
    call: async (route, { action }) => {
      assert.equal(route, 'api/action');
      calls.push(action);
      return context.state;
    },
  });
  vm.runInContext(
    between('function choiceControl(', "// The TV's gradient row") +
      between('function runAction(', '/* ---------- Undo') +
      between('let shortcutAsked', 'function systemSection()'),
    context,
  );
  const section = () => context.shortcutSection().children[0].children;
  const select = () => section()[0].querySelector('select');
  assert.equal(select().disabled, true);
  await context.queue;
  assert.deepEqual(calls, []);
  context.tab = 'remote';
  for (const status of ['unknown', 'busy']) {
    context.state.system.shortcut = status;
    const [row, help] = section();
    const picker = row.querySelector('select');
    assert.equal(picker.disabled, true);
    assert.equal(picker.children[0].selected, true);
    assert.equal(picker.children[0].disabled, true);
    assert.equal(picker.children[0].textContent, labels.pleaseWait);
    assert.equal(help.textContent, labels.remoteShortcutHelp);
    await context.queue;
  }
  assert.deepEqual(calls, ['shortcut_status']);
  for (const [status, notice, value] of [
    ['conflict', labels.shortcutConflict, 'lg_channels'],
    ['blocked', labels.shortcutBlocked, 'lg_channels'],
    ['inactive', labels.shortcutInactive, 'off'],
    ['unavailable', labels.shortcutUnavailable, 'off'],
  ]) {
    context.state.system.shortcut = status;
    const [row, warning, help] = section();
    const picker = row.querySelector('select');
    assert.equal(picker.disabled, false);
    assert.equal(picker.attributes['aria-label'], labels.remoteShortcut);
    assert.equal(picker.children[0].selected, true);
    assert.equal(picker.children[0].disabled, true);
    assert.equal(picker.children[0].textContent, context.strings.select);
    assert.equal(warning.textContent, notice);
    assert.equal(help.textContent, labels.remoteShortcutHelp);
    picker.value = JSON.stringify(value);
    picker.listeners.change();
    assert.equal(picker.disabled, true);
    await context.queue;
    assert.equal(calls.at(-1), 'shortcut_' + value);
  }
  context.state.system.shortcut = 'lg_channels';
  assert.equal(select().children[1].selected, true);
  assert.equal(section().length, 2);
  context.state.system.button_mapper = { busy: true };
  assert.equal(select().disabled, true);
  assert.equal(select().children[1].selected, true);
  context.state.labels.remoteSwitcher = 'Open App Switcher with';
  context.state.choices.switcher = [
    { value: 'off', label: 'Off' },
    { value: 'back_long', label: 'Back (Long press)' },
  ];
  context.state.system.switcher = 'back_long';
  const switcher = () => context.switcherSection('switcher', 'remoteSwitcher').children[0].children;
  assert.equal(switcher()[0].querySelector('select').disabled, true);
  context.state.system.button_mapper.busy = false;
  const picker = switcher()[0].querySelector('select');
  assert.equal(picker.children[1].selected, true);
  picker.value = JSON.stringify('off');
  picker.listeners.change();
  await context.queue;
  assert.equal(calls.at(-1), 'switcher_off');
  context.state.system.switcher_notice = 'shortcutConflict';
  assert.equal(switcher()[1].textContent, labels.shortcutConflict);
  context.state.labels.remoteQuick = 'Open Quick Settings with';
  context.state.system.quick = 'off';
  const quick = context.switcherSection('quick', 'remoteQuick').children[0].children;
  assert.equal(quick.length, 1);
  const quickPicker = quick[0].querySelector('select');
  assert.equal(quickPicker.children[0].selected, true);
  quickPicker.value = JSON.stringify('back_long');
  quickPicker.listeners.change();
  await context.queue;
  assert.equal(calls.at(-1), 'quick_back_long');
  context.state.labels.remoteAdvanced = 'Open Advanced Settings with';
  context.state.system.advanced = 'off';
  const advanced = context.switcherSection('advanced', 'remoteAdvanced').children[0].children;
  const advancedPicker = advanced[0].querySelector('select');
  assert.equal(advancedPicker.children[0].selected, true);
  advancedPicker.value = JSON.stringify('back_long');
  advancedPicker.listeners.change();
  await context.queue;
  assert.equal(calls.at(-1), 'advanced_back_long');
});

test('remote button labels cover all TV languages', async () => {
  const catalog = JSON.parse(
    await fs.readFile(new URL('../assets/messages.json', import.meta.url), 'utf8'),
  );
  for (const key of [
    'remoteShortcut',
    'remoteSwitcher',
    'remoteQuick',
    'remoteAdvanced',
    'appSwitcher',
    'remoteShortcutHelp',
    'pleaseWait',
    'mapperSearch',
    'mapperNoMatches',
    'mapperResetHint',
    'mapperResetChanged',
    'mapperSetup',
    'mapperManual',
    'mapperAdvanced',
    'mapperParameters',
    'mapperPickSave',
    'mapperRegion',
    'mapperOpen',
    'mapperCopy',
    'mapperCopyByName',
    'mapperDisableButton',
    'mapperStart',
    'mapperAdd',
    'mapperPictureHelp',
    'mapperAutomationHelp',
    'mapperExperimentalHelp',
    'mapperRulesHelp',
    'mapperPressButton',
    'mapperNoButton',
    'mapperReconnect',
    'mapperRemoteBusy',
    'mapperStopOther',
    'mapperUnsupported',
    'mapperRestore',
    'mapperRestart',
    'mapperInstalled',
    'mapperStartupDetected',
    'mapperStartupHint',
    'mapperDisableStartup',
    'tvInput',
    'checkAgain',
    'mapperDetected',
    'mapperUninstall',
    'mapperUninstallCheck',
    'mapperRestartRequired',
    'mapperSession',
    'mapperBlocked',
    'mapperUnchanged',
    'mapperDisable',
    'shortcutConflict',
    'shortcutBlocked',
    'shortcutInactive',
    'shortcutUnavailable',
    'shortcutRed',
    'shortcutGreen',
    'shortcutYellow',
    'shortcutBlue',
  ]) {
    for (const [lang, off] of Object.entries(catalog.stateOff)) {
      assert.ok(catalog[key][lang]?.trim(), key + ' in ' + lang);
      if (key === 'remoteShortcutHelp' || key === 'shortcutInactive')
        assert.ok(catalog[key][lang].includes(off));
    }
  }
});

test('Full Control status polls refresh the runtime identity with the error', async () => {
  const { context } = harness();
  let poll;
  let rendered = 0;
  Object.assign(context, {
    tab: 'general',
    remoteOpen: true,
    document: { visibilityState: 'visible' },
    setInterval(callback) {
      poll = callback;
    },
    call: async () => ({
      enabled: true,
      status: 'unavailable',
      error: 'Origin null: registration read: invalid origin',
      runtime: 'Luma 3.22.0 · new-revision',
    }),
    showRemote() {
      rendered++;
    },
  });
  context.state.runtime = 'Luma 3.21.1 · old-revision';
  vm.runInContext(between('// Follow system tasks', '/* ---------- Own photos'), context);
  poll();
  await new Promise(setImmediate);
  assert.equal(context.state.runtime, 'Luma 3.22.0 · new-revision');
  assert.equal(context.state.tvRemote, 'unavailable');
  assert.equal(context.state.tvRemoteError, 'Origin null: registration read: invalid origin');
  assert.equal(context.state.settings.tv_remote, true);
  assert.equal(rendered, 1);
});

test('a passive settings poll leaves the remote button picker in place until blur', async () => {
  const { context } = harness();
  let poll;
  const updates = [];
  Object.assign(context, {
    tab: 'remote',
    document: { visibilityState: 'visible', activeElement: { name: 'shortcut' } },
    setInterval(callback) {
      poll = callback;
    },
    call: async () => ({ system: { shortcut: 'blue' } }),
    apply: (result) => updates.push(result.system.shortcut),
  });
  vm.runInContext(between('// Follow system tasks', '/* ---------- Own photos'), context);
  poll();
  await new Promise(setImmediate);
  assert.deepEqual(updates, []);
  context.document.activeElement = null;
  poll();
  await new Promise(setImmediate);
  assert.deepEqual(updates, ['blue']);
});

function mapperHarness() {
  const { context, calls } = harness();
  let poll;
  const panel = {
    revision: 12,
    title: 'Red',
    hint: 'Pick a gesture',
    message: '',
    field: null,
    busy: false,
    rows: [
      { title: 'Single press', detail: 'Opens Luma', adjust: false, press: true },
      { title: 'Brightness', detail: '40%', adjust: true },
    ],
  };
  context.document.visibilityState = 'visible';
  Object.assign(context, {
    state: {
      system: { button_mapper: null },
      labels: {
        close: 'Close',
        done: 'Done',
        pleaseWait: 'Please wait',
        mapperTextTooLong: 'Too long',
        mapperResetHint: 'Clear all button mappings?',
        cancel: 'Cancel',
        reset: 'Reset',
      },
    },
    strings: { back: 'Back', left: 'Left', right: 'Right' },
    tab: 'remote',
    remoteOpen: false,
    TextEncoder,
    PairingNeeded: class extends Error {},
    setInterval(callback) {
      poll = callback;
    },
    call: async (route, body) => {
      calls.push({ route, body });
      return context.state;
    },
  });
  vm.runInContext(
    between('function runAction(', '/* ---------- Undo') +
      between('function buttonMapperSection()', 'function controlCenterSection()') +
      between('// Follow system tasks', '/* ---------- Own photos'),
    context,
  );
  const rows = () => context.buttonMapperSection().children.at(-1).children;
  return { context, calls, panel, rows, poll };
}

test('app search keeps original row indices and separate nested filters', async () => {
  const { context, panel, rows, calls } = mapperHarness();
  const picker = {
    ...panel,
    depth: 2,
    appPicker: true,
    hint: '',
    rows: [{ title: 'Browser' }, { title: 'Netflix' }],
  };
  context.state.system.button_mapper = picker;
  const [, search, browser, netflix, empty] = rows();
  search.value = 'missing';
  search.listeners.input();
  assert.equal(empty.hidden, false);
  search.value = 'NETF';
  search.listeners.input();
  assert.equal(browser.hidden, true);
  assert.equal(netflix.hidden, false);
  assert.equal(empty.hidden, true);
  netflix.children[0].listeners.click();
  await context.queue;
  assert.equal(calls.at(-1).body.action, 'buttons_12_pick_1');
  context.state.system.button_mapper = { ...picker, depth: 4 };
  assert.equal(rows()[1].value, '');
  context.state.system.button_mapper = picker;
  assert.equal(rows()[1].value, 'NETF');
  context.state.system.button_mapper = panel;
  rows();
  context.state.system.button_mapper = picker;
  assert.equal(rows()[1].value, '');
});

test('Remote only shows controls for the current setup state and groups gestures in editors', async () => {
  const { context, panel, rows, poll, calls } = mapperHarness();
  const { system } = context.state;
  system.shortcut = 'unknown';
  const shortcut = { textContent: 'Open Luma with' };
  context.shortcutSection = () => shortcut;
  const root = { ...panel, root: true, title: '', hint: '', shortcut: false };
  system.button_mapper = { ...root, rows: [{ title: 'Set up mapper' }] };
  assert.equal(rows().length, 1);
  assert.equal(rows()[0].children[0].children[0].textContent, 'Set up mapper');
  const hint = "Uninstall Magic Mapper to use Luma's built-in button mapping.";
  system.button_mapper = {
    ...root,
    title: 'Magic Mapper is installed',
    hint,
    rows: [{ title: 'Check again' }],
  };
  const conflict = rows();
  assert.equal(conflict.length, 3);
  assert.equal(conflict[0].children[0].textContent, 'Magic Mapper is installed');
  assert.equal(conflict[1].textContent, hint);
  assert.equal(conflict[2].children[0].children[0].textContent, 'Check again');
  assert.deepEqual(calls, []);
  conflict[2].children[0].listeners.click();
  await context.queue;
  assert.equal(calls[0].body.action, 'buttons_12_pick_0');
  system.button_mapper = {
    ...root,
    title: 'Previous mapper startup detected',
    hint: 'Disable it to let Luma manage your remote.',
    rows: [{ title: 'Disable at startup' }],
  };
  const startup = rows();
  assert.equal(startup.length, 3);
  assert.equal(startup[2].children[0].children[0].textContent, 'Disable at startup');
  system.button_mapper = {
    ...root,
    title: 'Restart your TV',
    hint: 'Fully restart the TV to finish switching to Luma.',
    rows: [{ title: 'Check again' }],
  };
  const restart = rows();
  assert.equal(restart[0].children.length, 1);
  assert.equal(restart[0].children[0].textContent, system.button_mapper.title);
  assert.equal(restart[1].textContent, system.button_mapper.hint);
  assert.equal(restart.length, 3);
  restart[2].children[0].listeners.click();
  await context.queue;
  assert.equal(calls[1].body.action, 'buttons_12_pick_0');
  system.button_mapper = {
    ...root,
    root: false,
    rows: [],
    busy: true,
    listening: true,
    hint: 'OK · Choose by name',
    title: 'Press a button to continue',
  };
  const dialog = context.element('mapper-listening');
  let opens = 0;
  dialog.showModal = () => {
    dialog.open = true;
    opens++;
  };
  dialog.close = () => {
    dialog.open = false;
  };
  assert.equal(context.showMapperPrompt(), true);
  assert.equal(context.showMapperPrompt(), true);
  assert.equal(opens, 1);
  assert.equal(context.element('mapper-listening-hint').textContent, 'OK · Choose by name');
  assert.equal(context.element('mapper-listening-title').textContent, 'Press a button to continue');
  const html = await fs.readFile(
    new URL('../assets/web-access/index.html', import.meta.url),
    'utf8',
  );
  assert.doesNotMatch(html.split('id="mapper-listening"')[1].split('</dialog>')[0], /<button/);
  system.button_mapper = { ...root, root: false, rows: [{ title: 'Magic Remote pointer' }] };
  assert.equal(context.showMapperPrompt(), false);
  assert.equal(dialog.open, false);
  assert.equal(rows()[0].children.length, 2);
  assert.equal(rows()[1].children[0].children[0].textContent, 'Magic Remote pointer');
  system.button_mapper = {
    ...root,
    shortcut: true,
    rows: [
      { title: 'Map button', group: true },
      { title: 'Red' },
      { title: 'Settings', group: true },
    ],
  };
  const running = rows();
  assert.equal(running[0], shortcut);
  assert.equal(running[1].children[0].children[0].textContent, 'Map button');
  assert.match(running[1].className, /mapper-group-start/);
  assert.equal(running[2].children[0].children[0].textContent, 'Red');
  assert.doesNotMatch(running[2].className, /mapper-group-start/);
  assert.equal(running[3].children[0].children[0].textContent, 'Settings');
  assert.match(running[3].className, /mapper-group-start/);
  context.document.activeElement = { closest: () => true };
  context.call = async () => ({ ...context.state, system: { ...system, shortcut: 'off' } });
  poll();
  await new Promise(setImmediate);
  assert.equal(context.state.system.shortcut, 'off');
  panel.rows[1].group = true;
  context.state.system.button_mapper = { ...panel, root: false };
  const editor = rows();
  assert.equal(editor.includes(shortcut), false);
  assert.doesNotMatch(editor[2].className, /mapper-group-start/);
  assert.match(editor[3].className, /mapper-group-start/);
});

test('Remote shows one static, accessible mapper row before opening and while the root loads', async () => {
  const { context, calls, panel, rows } = mapperHarness();
  const checkLoading = () => {
    const list = rows();
    assert.equal(list.length, 1);
    const [loading] = list;
    assert.equal(loading.className, 'row mapper-row mapper-skeleton');
    assert.equal(loading.attributes.role, 'status');
    assert.equal(loading.children.length, 1);
    assert.equal(loading.children[0].className, 'sr-only');
    assert.equal(loading.children[0].textContent, context.state.labels.pleaseWait);
  };
  context.remoteOpen = true;
  checkLoading();
  assert.equal(calls.length, 0);
  context.remoteOpen = false;
  checkLoading();
  checkLoading();
  await context.queue;
  context.state.system.button_mapper = { ...panel, root: true, busy: true, rows: [] };
  checkLoading();
  await context.queue;
  assert.equal(calls.length, 1);
  assert.equal(calls[0].route, 'api/action');
  assert.equal(calls[0].body.action, 'buttons_open');
  const css = await fs.readFile(new URL('../assets/web-access/web.css', import.meta.url), 'utf8');
  const bar = css.match(/\.mapper-skeleton::before\s*\{([^}]*)\}/)[1];
  assert.match(bar, /width: 120px/);
  assert.match(bar, /height: 12px/);
  assert.match(bar, /border-radius:/);
  assert.doesNotMatch(bar, /animation/);
});

test('Button Mapper uses the displayed revision, prevents duplicate taps and blocks stale controls', async () => {
  const { context, calls, panel, rows } = mapperHarness();
  context.state.system.button_mapper = panel;
  const [header, hint, simple, adjustable] = rows();
  assert.equal(header.children[1].textContent, panel.title);
  assert.equal(hint.textContent, panel.hint);
  assert.equal(simple.children.length, 1);
  assert.match(simple.children[0].className, /mapper-press/);
  assert.equal(simple.children[0].children[1].textContent, 'Opens Luma');
  const [pick, previous, next] = adjustable.children;
  assert.equal(previous.attributes['aria-label'], 'Left · Brightness');
  assert.equal(next.attributes['aria-label'], 'Right · Brightness');
  for (const [control, operation] of [
    [pick, 'pick_1'],
    [previous, 'prev_1'],
    [next, 'next_1'],
    [header.children[0], 'back'],
    [header.children[2], 'close'],
  ]) {
    control.listeners.click();
    assert.equal(pick.disabled, true);
    assert.equal(header.children[0].disabled, true);
    await context.queue;
    assert.equal(calls.at(-1).body.action, 'buttons_12_' + operation);
    assert.equal(pick.disabled, false);
  }
  context.state.system.button_mapper = { ...panel, revision: 13, busy: true, message: 'Waiting' };
  pick.listeners.click();
  const [busyHeader, , status, busy] = rows();
  assert.equal(busyHeader.children[0].disabled, true);
  assert.equal(status.textContent, 'Waiting');
  assert.equal(busy.children[0].disabled, true);
  busy.children[0].listeners.click();
  await context.queue;
  assert.equal(calls.length, 5);
});

test('Remote reset only sends the confirmed row and revision, never a normal pick', async () => {
  const { context, calls, panel, rows, poll } = mapperHarness();
  const { labels } = context.state;
  const reset = { title: 'Reset to defaults', detail: 'Changed', reset: true };
  panel.rows = [{ title: 'Backup' }, reset];
  context.state.system.button_mapper = panel;
  const [, , backup, line, dialog] = rows();
  const [trigger] = line.children;
  const [heading, hint, actions] = dialog.children;
  const [cancel, confirm] = actions.children;
  assert.equal(trigger.children[0].textContent, reset.title);
  assert.equal(trigger.children[1].textContent, reset.detail);
  assert.equal(trigger.attributes['aria-haspopup'], 'dialog');
  assert.equal(dialog.attributes['aria-labelledby'], heading.id);
  assert.equal(dialog.attributes['aria-describedby'], hint.id);
  assert.equal(heading.textContent, reset.title);
  assert.equal(hint.textContent, labels.mapperResetHint);
  assert.equal(cancel.textContent, labels.cancel);
  assert.equal(cancel.autofocus, true);
  assert.equal(confirm.textContent, labels.reset);
  trigger.listeners.click();
  assert.equal(dialog.open, true);
  cancel.listeners.click();
  assert.equal(dialog.open, false);
  trigger.listeners.click();
  // Escape dispatches cancel, then closes a native dialog by default.
  dialog.listeners.cancel?.();
  dialog.close();
  await context.queue;
  assert.deepEqual(calls, []);

  const before = context.state;
  let result = { ...before };
  const call = context.call;
  context.call = (route, body) =>
    route === 'api/settings' ? Promise.resolve(result) : call(route, body);
  trigger.listeners.click();
  poll();
  await new Promise(setImmediate);
  assert.equal(context.state, before, 'an unchanged poll must not replace the dialog');
  confirm.listeners.click();
  assert.equal(dialog.open, false);
  assert.equal(backup.children[0].disabled, true);
  await context.queue;
  assert.deepEqual(
    calls.map((entry) => entry.body.action),
    ['buttons_12_reset_1'],
  );

  trigger.listeners.click();
  result = { ...before, system: { button_mapper: { ...panel, revision: 13 } } };
  poll();
  await new Promise(setImmediate);
  assert.equal(context.state, result);
  confirm.listeners.click();
  await context.queue;
  assert.equal(calls.length, 1, 'a stale confirmation cannot target a new revision');
});

test('Button Mapper uses a blank replacement field with a byte limit and retries failed requests', async () => {
  const { context, panel, rows } = mapperHarness();
  const calls = [];
  context.state.system.button_mapper = {
    ...panel,
    revision: 33,
    field: { label: 'Body', multiline: true, placeholder: 'Example' },
  };
  const form = rows().at(-1);
  const [label, input, error, done] = form.children;
  assert.equal(label.textContent, 'Body');
  assert.equal(input.placeholder, 'Example');
  assert.ok(!input.value);
  const submit = () => form.listeners.submit({ preventDefault() {} });
  input.value = 'é'.repeat(2049);
  submit();
  assert.equal(error.textContent, 'Too long');
  assert.equal(context.document.activeElement, input);
  assert.equal(done.disabled, false);
  const text = 'a_\nb ' + 'é'.repeat(2045) + 'x';
  assert.equal(Buffer.byteLength(text), 4096);
  input.value = text;
  input.listeners.input();
  assert.equal(error.textContent, '');
  context.call = async (route, { action }) => {
    calls.push(action);
    if (calls.length === 1) throw new Error('offline');
    return context.state;
  };
  submit();
  await context.queue;
  assert.equal(input.value, text);
  assert.equal(input.disabled, false);
  submit();
  await context.queue;
  assert.deepEqual(calls, ['buttons_33_text_' + text, 'buttons_33_text_' + text]);
});

test('the Remote poll refreshes a busy mapper and discards a late listing after an action', async () => {
  const { context, panel, poll, rows } = mapperHarness();
  context.state.system.button_mapper = { ...panel, busy: true };
  const updated = { ...context.state, system: { button_mapper: { ...panel, revision: 13 } } };
  let finish;
  context.call = async (route) =>
    route === 'api/settings'
      ? new Promise((resolve) => {
          finish = resolve;
        })
      : { ...updated, system: { button_mapper: { ...panel, revision: 14 } } };
  poll();
  finish(updated);
  await new Promise(setImmediate);
  assert.equal(context.state.system.button_mapper.busy, false);
  poll();
  rows()[0].children[0].listeners.click();
  await context.queue;
  finish({ ...updated, system: { button_mapper: null } });
  await new Promise(setImmediate);
  assert.equal(context.state.system.button_mapper.revision, 14);
});

test('stock search cancels stale replies and only saves a selected listing to its widget', async () => {
  const { context } = harness();
  const searches = [];
  const edits = [];
  Object.assign(context, {
    AbortController,
    cancelStockSearch: undefined,
    PairingNeeded: class extends Error {},
    call: (route, body, signal) =>
      new Promise((resolve, reject) => searches.push({ route, body, signal, resolve, reject })),
    changeWidgets: (change) => edits.push(change),
  });
  Object.assign(context.state.labels, {
    stockSearch: 'Find',
    stockNoResults: 'Empty',
    stockSearchFailed: 'Offline',
    searching: 'Looking',
  });
  vm.runInContext(
    between('function widgetKind(', '// What a city or symbol tells apart') +
      between('function stockSearch(', '// Below the grid:'),
    context,
  );
  const widget = { extra_stocks: 1 };
  const [, form, results] = context.marketRows({
    widget,
    market: { symbol: 'SAP.DE', currency: 'EUR' },
  });
  const field = form.children[0];
  const submit = (query) => {
    field.value = query;
    field.listeners.input();
    return form.listeners.submit({ preventDefault() {} });
  };
  const old = submit('A');
  assert.equal(searches[0].route, 'api/stocks');
  const current = submit('Berkshire');
  assert.ok(searches[0].signal.aborted);
  searches[1].resolve({ results: [{ symbol: 'BRK-B', name: 'Berkshire', exchange: 'NYSE' }] });
  await current;
  searches[0].resolve({ results: [] });
  await old;
  assert.equal(edits.length, 0);
  assert.equal(results.children[0].children[0].textContent, 'BRK-B · Berkshire');
  results.children[0].listeners.click();
  assert.deepEqual(JSON.parse(JSON.stringify(edits)), [
    { action: 'market', symbol: 'BRK-B', currency: 'EUR', widget },
  ]);
  const fail = submit('offline');
  searches[2].reject(new Error('offline'));
  await fail;
  assert.equal(results.children[0].textContent, 'Offline');
  const retry = submit('none');
  searches[3].resolve({ results: [] });
  await retry;
  assert.equal(results.children[0].textContent, 'Empty');
  assert.equal(edits.length, 1);
});

test('general and apps tabs poll settings until initial inputs are ready and then stop', async () => {
  for (const startTab of ['general', 'apps']) {
    const { context } = harness();
    let poll;
    const routes = [];
    const applied = [];
    let reply = { ...context.state, inputs: [], inputsReady: false };
    Object.assign(context, {
      tab: startTab,
      remoteOpen: false,
      document: { visibilityState: 'visible', activeElement: null },
      setInterval(callback) {
        poll = callback;
      },
      call: async (route) => {
        routes.push(route);
        return reply;
      },
      apply(result) {
        context.state = result;
        applied.push(result);
      },
    });
    context.state = { ...context.state, inputs: [], inputsReady: false };
    vm.runInContext(between('// Follow system tasks', '/* ---------- Own photos'), context);

    // While inputsReady is still false and no inputs arrived, poll without rebuilding the tab.
    poll();
    await new Promise(setImmediate);
    assert.deepEqual(routes, ['api/settings']);
    assert.equal(applied.length, 0);

    // Once the initial input read completes, apply the updated catalog (including Inputs).
    reply = {
      ...context.state,
      inputsReady: true,
      inputs: [
        {
          id: 'com.webos.app.hdmi1',
          port: 'HDMI 1',
          name: '',
          mode: 'auto',
          icon: '',
          auto_icon: 'hdmi',
        },
      ],
    };
    poll();
    await new Promise(setImmediate);
    assert.deepEqual(routes, ['api/settings', 'api/settings']);
    assert.equal(applied.length, 1);
    assert.equal(context.state.inputsReady, true);
    assert.equal(context.state.inputs.length, 1);

    // Afterwards, non-live tabs stop polling api/settings.
    poll();
    await new Promise(setImmediate);
    assert.deepEqual(routes, ['api/settings', 'api/settings']);
  }
});

test('first inputs reach both menus without rebuilding a focused widget editor', async () => {
  const { context } = harness();
  let poll;
  let calls = 0;
  let renders = 0;
  Object.assign(context, {
    tab: 'widgets',
    remoteOpen: false,
    dragging: false,
    appsSection() {},
    systemSection() {},
    render() {
      renders++;
    },
    setInterval(callback) {
      poll = callback;
    },
    call: async () => {
      calls++;
      return {
        ...context.state,
        inputsReady: true,
        inputs: [{ id: 'hdmi1', port: 'HDMI 1' }],
      };
    },
  });
  Object.assign(context.state, { inputsReady: false, inputs: [] });
  context.document.visibilityState = 'visible';
  context.document.activeElement = { tagName: 'INPUT', classList: { contains: () => true } };
  vm.runInContext(
    between('function sections()', '// Desktop sidebar') +
      between('function renderCategories(', 'function render()') +
      between('function showInputs()', 'function closeInputs(') +
      between('function apply(result)', 'function change(key,') +
      between('// Follow system tasks', '/* ---------- Own photos'),
    context,
  );
  poll();
  await new Promise(setImmediate);
  context.document.activeElement = null;
  poll();
  await new Promise(setImmediate);
  assert.equal(calls, 1);
  assert.equal(renders, 0);
  assert.ok(context.element('category-select').children.some((item) => item.value === 'inputs'));
  assert.equal(context.element('input-menu').children[0].textContent, 'HDMI 1');
});

test('initial input readiness polling stops after a bounded number of persistent failures', async () => {
  const { context } = harness();
  let poll;
  const routes = [];
  Object.assign(context, {
    tab: 'general',
    remoteOpen: false,
    document: { visibilityState: 'visible', activeElement: null },
    setInterval(callback) {
      poll = callback;
    },
    call: async (route) => {
      routes.push(route);
      return { ...context.state, inputs: [], inputsReady: false };
    },
    apply() {
      throw new Error('must not rebuild while inputsReady stays false');
    },
  });
  context.state = { ...context.state, inputs: [], inputsReady: false };
  vm.runInContext(between('// Follow system tasks', '/* ---------- Own photos'), context);

  for (let i = 0; i < 25; i++) {
    poll();
    await new Promise(setImmediate);
  }
  assert.equal(routes.length, 20);
  assert.ok(routes.every((route) => route === 'api/settings'));
});
