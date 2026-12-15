import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import test from 'node:test';
import vm from 'node:vm';

const source = await fs.readFile(new URL('../assets/web-access/app.js', import.meta.url), 'utf8');
const between = (start, end) => source.slice(source.indexOf(start), source.indexOf(end));

function harness(confirm = () => true) {
  const elements = new Map();
  const node = () => ({
    children: [],
    listeners: {},
    append(...children) {
      this.children.push(...children);
    },
    setAttribute() {},
    addEventListener(name, callback) {
      this.listeners[name] = callback;
    },
  });
  const calls = [];
  const context = vm.createContext({
    document: { createElement: node },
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
    startPairing() {
      context.state = undefined;
    },
    call: async (route, settings) => {
      calls.push({ route, settings });
      return { labels: context.state.labels, settings };
    },
  });
  vm.runInContext(
    between('function create(', 'function segmentRow(') +
      between('function controlCenterSection(', 'let tvInputAsked') +
      between('function group(', '// Build only the current tab.') +
      between('function change(key,', '/* ---------- Pairing ---------- */'),
    context,
  );
  return { context, calls, elements };
}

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
    source.indexOf('function fitTabs()'),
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
