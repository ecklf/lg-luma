import { cropRect, panPosition } from './crop.js';
import { iosPreview, pictureInPicture } from './pip.js';

const element = (id) => document.getElementById(id);
const status = element('status');
let state;
let strings = {};
let tab = 'general';
let homeGuideDismissed = false;
let queue = Promise.resolve();
let statusTimer;
let connectionLost = false;

try {
  tab = localStorage.getItem('luma-tab') || tab;
  homeGuideDismissed = localStorage.getItem('luma-home-guide') === 'dismissed';
} catch {
  // Storage can be unavailable in private windows; the first tab is fine then.
}

function message(text, error = false, sticky = false) {
  clearTimeout(statusTimer);
  if (error && connectionLost) text = '';
  status.textContent = text;
  status.classList.toggle('error', error);
  if (text && !error && !sticky) statusTimer = setTimeout(() => (status.textContent = ''), 2200);
}

function connectionStatus(lost) {
  connectionLost = lost;
  const button = element('reconnect');
  button.hidden = !lost;
  button.textContent = `${strings.notConnected ?? 'Not connected'} · ${strings.reconnect ?? 'Reconnect'}`;
  if (lost) message('');
}

class PairingNeeded extends Error {}

async function call(route, body, signal) {
  const controller = new AbortController();
  const cancel = () => controller.abort();
  signal?.addEventListener('abort', cancel, { once: true });
  const timeout = setTimeout(() => controller.abort(), 15000);
  try {
    const response = await fetch(route, {
      method: body === undefined ? 'GET' : 'POST',
      cache: 'no-store',
      credentials: 'same-origin',
      // The custom header is what the TV accepts writes with; other sites cannot send it.
      headers:
        body === undefined ? {} : { 'Content-Type': 'application/json', 'X-Luma-Request': '1' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: controller.signal,
    });
    const result = await response.json().catch(() => ({}));
    if (signal?.aborted) return;
    connectionStatus(false);
    // Only the server's flag; the strings themselves have a "pair" label.
    if (result.pair === true) throw new PairingNeeded(result.error);
    if (!response.ok) {
      const error = new Error(result.error || strings.offline);
      error.status = response.status;
      error.result = result;
      throw error;
    }
    return result;
  } catch (error) {
    if (signal?.aborted) return;
    if (error instanceof PairingNeeded) throw error;
    if (error.name === 'AbortError' || error instanceof TypeError) {
      connectionStatus(true);
      throw new Error(error.name === 'AbortError' ? strings.timeout : strings.offline);
    }
    throw error;
  } finally {
    signal?.removeEventListener('abort', cancel);
    clearTimeout(timeout);
  }
}

// A readable default name for the TV's device list.
function deviceName() {
  const agent = navigator.userAgent;
  const system = /iPhone/.test(agent)
    ? 'iPhone'
    : /iPad/.test(agent) || (/Macintosh/.test(agent) && navigator.maxTouchPoints > 1)
      ? 'iPad'
      : /Android/.test(agent)
        ? 'Android'
        : /Macintosh/.test(agent)
          ? 'Mac'
          : /Windows/.test(agent)
            ? 'Windows'
            : /Linux/.test(agent)
              ? 'Linux'
              : 'Browser';
  const browser = /Edg\//.test(agent)
    ? 'Edge'
    : /Firefox\//.test(agent)
      ? 'Firefox'
      : /Chrome\//.test(agent)
        ? 'Chrome'
        : /Safari\//.test(agent)
          ? 'Safari'
          : '';
  return browser ? `${system} · ${browser}` : system;
}

/* ---------- Live preview ---------- */

// Long polling: the TV holds each request until its screen changes, so a new picture arrives as
// soon as Luma has drawn it. Poll only while the page or native PiP is visible.
const screen = document.querySelector('.screen');
const previewImage = element('preview');
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let previewUrl;
let previewFrame = '';
let previewRunning = false;
let previewOnScreen = false;
let previewError = '';
// Only the paired Remote page polls. Follow the layout until the user explicitly
// shows or hides the preview, then keep that choice for this page session.
const wideRemote = window.matchMedia('(min-width: 900px) and (min-height: 541px)');
let previewChoice;
let previewEnabled = wideRemote.matches;
let previewController;
let previewGeneration = 0;
const nativePip = iosPreview(element('pip-native'), showRemote, () => setPreview(false));

function clearPreview() {
  nativePip?.reset();
  if (previewUrl) URL.revokeObjectURL(previewUrl);
  previewUrl = undefined;
  previewFrame = '';
  previewOnScreen = false;
  previewError = '';
  previewImage.classList.remove('ready');
  previewImage.removeAttribute('src');
  element('preview-empty').hidden = true;
  screen.classList.remove('stale');
  screen.parentElement.classList.remove('behind');
  showRemote();
}

async function showFrame(response, generation = previewGeneration) {
  const frame = response.headers.get('X-Luma-Frame') || '';
  const onScreen = response.headers.get('X-Luma-On-Screen') !== 'false';
  const display = response.headers.get('X-Luma-Display') === 'true';
  const url = URL.createObjectURL(await response.blob());
  if (generation !== previewGeneration) {
    URL.revokeObjectURL(url);
    return;
  }
  const image = new Image();
  image.src = url;
  try {
    await image.decode();
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }
  if (generation !== previewGeneration) {
    URL.revokeObjectURL(url);
    return;
  }
  previewImage.src = url;
  nativePip?.frame(image);
  if (previewUrl) URL.revokeObjectURL(previewUrl);
  previewUrl = url;
  previewFrame = frame;
  previewOnScreen = onScreen;
  previewError = '';
  previewImage.alt = onScreen || display ? strings.preview : strings.previewBackground;
  screen.parentElement.classList.toggle('behind', !onScreen && !display);
  showRemote();
  previewImage.classList.add('ready');
  element('preview-empty').hidden = true;
}

async function refreshPreview() {
  if (previewRunning) return;
  previewRunning = true;
  while (
    state &&
    remoteOpen &&
    previewEnabled &&
    (document.visibilityState === 'visible' || nativePip?.active)
  ) {
    const generation = previewGeneration;
    const controller = new AbortController();
    previewController = controller;
    const timeout = setTimeout(() => controller.abort(), 30000);
    try {
      const wait = previewFrame ? '&wait=1' : '';
      const response = await fetch(`api/preview.jpg?known=${previewFrame}${wait}`, {
        cache: 'no-store',
        signal: controller.signal,
      });
      if (generation !== previewGeneration) continue;
      connectionStatus(false);
      if (response.status === 401) {
        startPairing();
        break;
      }
      if (response.status === 503) {
        clearPreview();
        const failure = await response.json();
        if (generation !== previewGeneration) continue;
        previewError = String(failure.error ?? strings.previewUnavailable).slice(0, 1024);
        showRemote();
      }
      if (response.status === 200) await showFrame(response, generation);
      else if (response.status !== 204) throw new Error();
      screen.classList.remove('stale');
    } catch (error) {
      if (generation !== previewGeneration) continue;
      // A quiet long poll reaching its deadline is normal, not a lost connection.
      if (error instanceof TypeError) connectionStatus(true);
      if (previewUrl) {
        screen.classList.add('stale');
      } else {
        element('preview-empty').textContent = strings.previewUnavailable;
        element('preview-empty').hidden = false;
      }
      await sleep(2000);
    } finally {
      clearTimeout(timeout);
      if (previewController === controller) previewController = undefined;
    }
  }
  previewRunning = false;
}

function stopPreview() {
  previewGeneration++;
  previewController?.abort();
  clearPreview();
}

function setPreview(enabled) {
  previewChoice = enabled;
  previewEnabled = enabled ?? wideRemote.matches;
  if (!previewEnabled) return stopPreview();
  showRemote();
  refreshPreview();
}

element('preview-toggle').addEventListener('click', () => setPreview(!previewEnabled));
const pip = pictureInPicture({
  toolbar: document.querySelector('.remote-top'),
  panel: element('preview-panel'),
  handle: element('pip-handle'),
  size: element('pip-size'),
  close: element('pip-close'),
  onClose: () => {
    setPreview(false);
    element('preview-toggle').focus();
  },
});

element('preview-resume').addEventListener('click', () => {
  setPreview(true);
  element('preview-toggle').focus();
});
wideRemote.addEventListener('change', () => {
  if (!nativePip?.active) setPreview(previewChoice);
});

// A change made here shows up through the open request; this only restarts a stopped loop.
function schedulePreview() {
  refreshPreview();
}

/* ---------- Remote ---------- */

// Buttons, taps on the picture and keyboard keys go to Luma like the TV remote's presses.
let remoteOpen = false;
try {
  remoteOpen = localStorage.getItem('luma-page') === 'remote';
} catch {
  // Remembering the remote is only a convenience.
}

function press(key) {
  navigator.vibrate?.(8);
  call('api/key', { key }).catch((error) => {
    if (error instanceof PairingNeeded) startPairing(error.message);
    else message(error.message, true);
  });
}

function showRemote() {
  document.body.classList.toggle('remote-view', Boolean(state && remoteOpen));
  element('stage').hidden = !remoteOpen;
  element('settings-panel').hidden = remoteOpen;
  element('remote').hidden = !remoteOpen;
  element('view-toggle').setAttribute('aria-pressed', String(remoteOpen));
  element('view-toggle').setAttribute('aria-controls', remoteOpen ? 'settings-panel' : 'stage');
  element('show-remote').textContent = strings.remote ?? '';
  element('show-settings').textContent = state?.labels.settings ?? '';
  const docked = wideRemote.matches;
  const showPanel = Boolean(state && remoteOpen && !nativePip?.active);
  element('stage').classList.toggle('docked', docked);
  element('preview-panel').hidden = !showPanel || !previewEnabled;
  element('preview-panel').setAttribute(
    'aria-labelledby',
    docked ? 'preview-caption' : 'pip-title',
  );
  element('preview-resume').hidden = !showPanel || !docked || previewEnabled;
  element('preview-resume-label').textContent = strings.livePreview ?? '';
  element('preview-caption').textContent = screen.parentElement.classList.contains('behind')
    ? strings.previewBackground
    : (strings.livePreview ?? '');
  element('pip-native').setAttribute('aria-label', `${strings.livePreview ?? ''} (iOS PiP)`);
  pip.sync(docked);
  element('pip-title').textContent = strings.livePreview ?? '';
  for (const [id, label] of [
    ['pip-handle', strings.movePreview],
    ['pip-size', strings.resizePreview],
    ['pip-close', strings.closePreview],
  ]) {
    element(id).setAttribute('aria-label', label ?? '');
    element(id).title = label ?? '';
  }
  element('preview-toggle').setAttribute('aria-expanded', String(previewEnabled));
  element('preview-toggle').setAttribute(
    'aria-label',
    strings.livePreview ?? strings.preview ?? '',
  );
  element('preview-toggle').title = strings.livePreview ?? strings.preview ?? '';
  for (const [id, label] of [
    ['key-quick', state?.labels.quickSettings],
    ['key-advanced', state?.labels.advancedSettings],
    ['key-menu', strings.options],
    ['key-switcher', state?.labels.appSwitcher],
    ['key-back', strings.back],
    ['key-home', strings.home],
  ]) {
    element(id).setAttribute('aria-label', label ?? '');
    element(id).title = label ?? '';
  }
  // With the TV's remote interface every button works in any app; otherwise inside Luma only.
  const whole = state?.settings.tv_remote && state.tvRemote === 'ready';
  const diagnostic = [
    state?.runtime,
    state?.settings.tv_remote ? state.tvRemoteError : null,
    previewError,
  ]
    .filter(Boolean)
    .join('\n');
  element('tv-remote-error').hidden = !diagnostic;
  element('tv-remote-error').textContent = diagnostic ?? '';
  element('tv-remote-error').setAttribute('aria-label', state?.labels.tvRemote ?? '');
  // Launcher navigation must not depend on fetching video. The TV enforces foreground/privacy.
  for (const button of element('remote').querySelectorAll('[data-key]'))
    button.disabled = ['switcher', 'quick', 'advanced'].includes(button.dataset.key)
      ? !whole
      : !state;
  for (const [key, label] of Object.entries({
    up: strings.up,
    down: strings.down,
    left: strings.left,
    right: strings.right,
    ok: strings.select,
    volume_up: strings.volumeUp,
    volume_down: strings.volumeDown,
    play: strings.play,
    pause: strings.pause,
  }))
    element('remote')
      .querySelector(`[data-key="${key}"]`)
      ?.setAttribute('aria-label', label ?? '');
  for (const [id, label] of [
    ['keyboard-open', strings.keyboard],
    ['sleep-open', state?.labels.sleepTimer],
    ['power-open', strings.powerMenu],
  ]) {
    const button = element(id);
    button.disabled = !whole;
    button.setAttribute('aria-label', label ?? '');
    button.title = label ?? '';
  }
  element('keyboard-title').textContent = strings.keyboard ?? '';
  element('power-title').textContent = strings.powerMenu ?? '';
  for (const button of document.querySelectorAll('[data-close-dialog]'))
    button.textContent = state?.labels.done ?? '';
  if (!whole) closeRemoteDialogs();
  element('tv-keys').hidden = !whole;
  element('tv-volume').hidden = !whole;
  element('tv-volume').style.visibility = tvReading ? '' : 'hidden';
  element('tv-audio').hidden = !whole;
  element('key-mute').setAttribute('aria-label', state?.labels.mute ?? '');
  element('key-mute').title = state?.labels.mute ?? '';
  element('key-mute').setAttribute('aria-pressed', String(Boolean(tvReading?.muted)));
  element('key-screen').textContent = tvReading?.screen_off
    ? (state?.labels.screenOn ?? '')
    : (state?.labels.screenOff ?? '');
  element('key-screen').title = state?.labels.screenOffHint ?? '';
  showInputs();
  showSleep();
  if (whole && remoteOpen) watchTv();
  element('key-power').textContent =
    powerArmed && whole ? `${state.labels.powerOff}?` : (state?.labels.powerOff ?? '');
  element('tv-text-send').textContent = state?.labels.sendText ?? '';
  element('tv-text-field').placeholder = state?.labels.textPlaceholder ?? '';
  screen.classList.toggle('tappable', remoteOpen && previewEnabled && previewOnScreen);
  screen.title = remoteOpen && previewEnabled && previewOnScreen ? (strings.tapHint ?? '') : '';
}

let cancelStockSearch;
function openPage(remote) {
  cancelStockSearch?.();
  remoteOpen = remote;
  closeInputs();
  closeRemoteDialogs();
  if (!remote) stopPreview();
  try {
    localStorage.setItem('luma-page', remote ? 'remote' : 'settings');
  } catch {
    // Remembering the remote is only a convenience.
  }
  showRemote();
  if (!remote && state && tab === 'remote') render();
  if (remote && previewEnabled) refreshPreview();
}

element('view-toggle').addEventListener('click', () => openPage(!remoteOpen));

for (const button of element('remote').querySelectorAll('[data-key]')) {
  button.addEventListener('click', () => press(button.dataset.key));
}

/* ---------- Whole TV: inputs, volume, picture, sleep timer ---------- */

// The TV's inputs open like on Home, without requiring the TV's remote interface.
function showInputs() {
  const button = element('input-open');
  const menu = element('input-menu');
  const inputs = state?.inputs ?? [];
  button.disabled = !inputs.length;
  button.setAttribute('aria-label', state?.labels.inputs ?? '');
  button.title = state?.labels.inputs ?? '';
  if (!inputs.length) closeInputs();
  const signature = JSON.stringify([
    state?.labels.inputs,
    inputs.map(({ id, name, port }) => [id, name, port]),
  ]);
  if (menu.dataset.inputs === signature) return;
  menu.dataset.inputs = signature;
  menu.replaceChildren(
    ...inputs.map((input) => {
      const option = create('button', '', input.name || input.port);
      option.type = 'button';
      option.setAttribute('role', 'menuitem');
      option.addEventListener('click', () => {
        launch(input.id);
        closeInputs(true);
      });
      return option;
    }),
  );
  if (!menu.hidden) menu.querySelector('button')?.focus();
}

function closeInputs(focus = false) {
  element('input-menu').hidden = true;
  element('input-open').setAttribute('aria-expanded', 'false');
  if (focus) element('input-open').focus();
}

function openInputs(last = false) {
  const menu = element('input-menu');
  if (!state?.inputs.length) return;
  menu.hidden = false;
  menu.style.left = '0px';
  const bounds = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(12 - bounds.left, Math.min(0, innerWidth - 12 - bounds.right))}px`;
  const anchor = element('tv-inputs').getBoundingClientRect();
  const top = Math.max(12, Math.min(anchor.bottom + 8, innerHeight - bounds.height - 12));
  menu.style.top = `${top - anchor.top}px`;
  element('input-open').setAttribute('aria-expanded', 'true');
  const items = menu.querySelectorAll('button');
  (last ? items[items.length - 1] : items[0])?.focus();
}

element('input-open').addEventListener('click', () => {
  if (element('input-menu').hidden) openInputs();
  else closeInputs();
});
element('input-open').addEventListener('keydown', (event) => {
  if (!['ArrowDown', 'ArrowUp'].includes(event.key)) return;
  event.preventDefault();
  event.stopPropagation();
  openInputs(event.key === 'ArrowUp');
});
element('input-menu').addEventListener('keydown', (event) => {
  if (event.key === 'Tab') {
    closeInputs(true);
    event.stopPropagation();
    return;
  }
  if (!['ArrowDown', 'ArrowUp', 'Home', 'End', 'Escape'].includes(event.key)) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.key === 'Escape') return closeInputs(true);
  const items = [...element('input-menu').querySelectorAll('button')];
  const current = items.indexOf(document.activeElement);
  const next =
    event.key === 'Home'
      ? 0
      : event.key === 'End'
        ? items.length - 1
        : (current + (event.key === 'ArrowUp' ? -1 : 1) + items.length) % items.length;
  items[next]?.focus();
});
document.addEventListener('pointerdown', (event) => {
  if (!element('tv-inputs').contains(event.target)) closeInputs();
});
window.addEventListener('resize', () => closeInputs());

function closeRemoteDialogs() {
  for (const dialog of document.querySelectorAll('.remote-dialog[open]')) dialog.close();
}

for (const button of document.querySelectorAll('[data-dialog]')) {
  const dialog = element(button.dataset.dialog);
  button.addEventListener('click', () => {
    if (!state?.settings.tv_remote || state.tvRemote !== 'ready') return;
    dialog.showModal();
    button.setAttribute('aria-expanded', 'true');
    if (dialog.id === 'keyboard-dialog') {
      element('keyboard-error').hidden = true;
      element('tv-text-field').focus();
    }
  });
  dialog.addEventListener('close', () => {
    button.setAttribute('aria-expanded', 'false');
    if (dialog.id === 'power-dialog') {
      clearTimeout(powerTimer);
      powerArmed = false;
      element('key-power').textContent = state?.labels.powerOff ?? '';
    }
  });
}
for (const button of document.querySelectorAll('[data-close-dialog]')) {
  button.addEventListener('click', () => button.closest('dialog').close());
}

// The TV's volume and picture state, read while the remote is open.
let tvReading = null;
let sleepLeft = null;
let tvWatch = null;
let volumeHeld = false;

async function tv(change = {}) {
  try {
    const result = await call('api/tv', change);
    tvReading = result.reading;
    sleepLeft = result.sleepLeft ?? null;
  } catch (error) {
    if (error instanceof PairingNeeded) return startPairing(error.message);
    tvReading = null;
  }
  if (!volumeHeld && tvReading) {
    const slider = element('volume');
    slider.max = String(tvReading.max_volume);
    slider.value = String(tvReading.volume);
    showVolume();
  }
  showRemote();
}

// Polls only while someone looks at the open remote of a TV that allows it.
function watchTv() {
  if (tvWatch) return;
  tv();
  tvWatch = setInterval(() => {
    const whole = state?.settings.tv_remote && state.tvRemote === 'ready';
    if (!whole || !remoteOpen || document.visibilityState !== 'visible') {
      clearInterval(tvWatch);
      tvWatch = null;
      return;
    }
    if (!volumeHeld) tv();
  }, 5000);
}

function showVolume() {
  const slider = element('volume');
  const muted = tvReading?.muted;
  element('volume-value').textContent = muted ? '🔇' : slider.value;
  slider.setAttribute('aria-label', state?.labels.volume ?? '');
  slider.style.setProperty(
    '--fill',
    `${(Number(slider.value) / Number(slider.max || 100)) * 100}%`,
  );
}

let volumeTimer = null;
element('volume').addEventListener('input', () => {
  volumeHeld = true;
  showVolume();
  // Follows the finger without sending every step.
  clearTimeout(volumeTimer);
  volumeTimer = setTimeout(() => tv({ volume: Number(element('volume').value) }), 120);
});
element('volume').addEventListener('change', () => {
  clearTimeout(volumeTimer);
  tv({ volume: Number(element('volume').value) }).finally(() => (volumeHeld = false));
});
for (const key of ['volume_up', 'volume_down', 'mute']) {
  element('remote')
    .querySelector(`[data-key="${key}"]`)
    .addEventListener('click', () => setTimeout(() => tv(), 350));
}

element('key-screen').addEventListener('click', () => {
  navigator.vibrate?.(8);
  tv({ screen: Boolean(tvReading?.screen_off) });
});

const SLEEP_CHOICES = [0, 30, 60, 90];
function showSleep() {
  const l = state?.labels;
  if (!l) return;
  element('sleep-label').textContent = l.sleepTimer;
  const minutesLeft = sleepLeft === null ? null : Math.max(1, Math.ceil(sleepLeft / 60));
  // The running timer marks the choice it came from, rounded up to the next one.
  const current =
    minutesLeft === null ? 0 : (SLEEP_CHOICES.find((value) => value >= minutesLeft) ?? 90);
  const choices = element('sleep-choices');
  choices.setAttribute('aria-label', l.sleepTimer);
  const labels = SLEEP_CHOICES.map((value) =>
    value ? l.minutes.replace('{minutes}', value) : l.sleepOff,
  );
  const signature = JSON.stringify(labels);
  if (choices.dataset.labels !== signature) {
    choices.dataset.labels = signature;
    choices.replaceChildren(
      ...SLEEP_CHOICES.map((value) => {
        const option = create('label');
        const radio = create('input');
        radio.type = 'radio';
        radio.name = 'sleep';
        radio.checked = value === current;
        radio.addEventListener('change', () => tv({ sleep: value }));
        option.append(radio, create('span', '', labels[SLEEP_CHOICES.indexOf(value)]));
        return option;
      }),
    );
  } else {
    for (const [index, radio] of [...choices.querySelectorAll('input')].entries())
      radio.checked = SLEEP_CHOICES[index] === current;
  }
  element('sleep-left').textContent =
    minutesLeft === null ? '' : l.sleepLeft.replace('{minutes}', minutesLeft);
}

// Turning the TV off from a phone deserves a second tap.
let powerArmed = false;
let powerTimer;
element('key-power').addEventListener('click', () => {
  if (!powerArmed) {
    powerArmed = true;
    element('key-power').textContent = `${state.labels.powerOff}?`;
    clearTimeout(powerTimer);
    powerTimer = setTimeout(() => {
      powerArmed = false;
      showRemote();
    }, 4000);
    return;
  }
  powerArmed = false;
  clearTimeout(powerTimer);
  press('power');
  element('power-dialog').close();
});

element('tv-text').addEventListener('submit', (event) => {
  event.preventDefault();
  const field = element('tv-text-field');
  if (!field.value) return;
  element('keyboard-error').hidden = true;
  call('api/text', { text: field.value, enter: true })
    .then(() => {
      field.value = '';
      message(strings.saved);
    })
    .catch((error) => {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      element('keyboard-error').textContent = error.message;
      element('keyboard-error').hidden = false;
    });
});

// A tap on the picture clicks the same spot on the TV, like the Magic Remote's pointer.
previewImage.addEventListener('click', (event) => {
  if (!remoteOpen || !previewEnabled || !previewOnScreen) return;
  const box = previewImage.getBoundingClientRect();
  const x = ((event.clientX - box.left) / box.width) * 1920;
  const y = ((event.clientY - box.top) / box.height) * 1080;
  navigator.vibrate?.(8);
  call('api/tap', { x, y }).catch((error) => message(error.message, true));
});

// On a computer the keyboard works too, unless someone is typing in a field.
document.addEventListener('keydown', (event) => {
  if (!state || !remoteOpen || event.altKey || event.ctrlKey || event.metaKey) return;
  // Dialog keys belong to the browser: Escape closes and Enter activates its controls.
  if (document.querySelector('dialog[open]')) return;
  if (!element('input-menu').hidden) return;
  if (event.target.closest?.('input, select, textarea')) return;
  if (event.target.closest?.('[data-pip-handle]')) return;
  if (event.key === 'Enter' && event.target.closest?.('button')) return;
  const key = {
    ArrowUp: 'up',
    ArrowDown: 'down',
    ArrowLeft: 'left',
    ArrowRight: 'right',
    Enter: 'ok',
    Backspace: 'back',
    Escape: 'back',
    Home: 'home',
    h: 'home',
  }[event.key];
  if (!key) return;
  event.preventDefault();
  press(key);
});

/* ---------- Controls ---------- */

function create(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function title(text) {
  return create('span', 'title', text);
}

function resetDialog(trigger, id, headingText, hintText, onReset) {
  const { labels } = state;
  const dialog = create('dialog', 'remote-dialog reset-dialog');
  dialog.id = id;
  trigger.setAttribute('aria-haspopup', 'dialog');
  trigger.addEventListener('click', () => dialog.showModal());
  const heading = create('h2', '', headingText);
  heading.id = id + '-title';
  const hint = create('p', 'muted', hintText);
  hint.id = id + '-hint';
  dialog.setAttribute('aria-labelledby', heading.id);
  dialog.setAttribute('aria-describedby', hint.id);
  const actions = create('div', 'pairing-info-actions');
  const cancel = create('button', 'pill-button', labels.cancel);
  cancel.type = 'button';
  cancel.autofocus = true;
  cancel.addEventListener('click', () => dialog.close());
  const confirm = create('button', 'pill-button strong', labels.reset);
  confirm.type = 'button';
  confirm.addEventListener('click', () => {
    dialog.close();
    onReset();
  });
  actions.append(cancel, confirm);
  dialog.append(heading, hint, actions);
  return dialog;
}

function toggleRow(key, label) {
  const row = create('label', 'row inline');
  const holder = create('span', 'switch');
  const input = create('input');
  input.type = 'checkbox';
  input.role = 'switch';
  input.checked = state.settings[key];
  input.setAttribute('aria-label', label);
  input.addEventListener('change', () => {
    if (key === 'web_access' && !input.checked && !confirm(state.labels.disableWebAccess)) {
      input.checked = true;
      return;
    }
    change(key, input.checked);
  });
  holder.append(input, create('span'));
  row.append(title(label), holder);
  return row;
}

function pickerRow(key, label) {
  return choiceControl(label, key, state.choices[key], state.settings[key], (value) =>
    change(key, value),
  );
}

// Free text saved when the field is left or Enter is pressed, like the TV's keyboard.
function textRow(key, label, placeholder = '') {
  const row = create('label', 'row stacked');
  const field = create('input', 'text-field');
  field.type = 'text';
  field.maxLength = 40;
  field.autocomplete = 'off';
  field.enterKeyHint = 'done';
  field.placeholder = placeholder;
  field.value = state.settings[key];
  field.setAttribute('aria-label', label);
  field.addEventListener('change', () => change(key, field.value.trim()));
  field.addEventListener('keydown', (event) => event.key === 'Enter' && field.blur());
  row.append(title(label), field);
  return row;
}

// The same switch and choice rows for a value that is not a plain setting (a widget's own).
function switchControl(label, checked, onChange) {
  const row = create('label', 'row inline');
  const holder = create('span', 'switch');
  const input = create('input');
  input.type = 'checkbox';
  input.role = 'switch';
  input.checked = checked;
  input.setAttribute('aria-label', label);
  input.addEventListener('change', () => onChange(input.checked));
  holder.append(input, create('span'));
  row.append(title(label), holder);
  return row;
}

function choiceControl(label, name, choices, value, onChange) {
  const row = create('label', 'row picker');
  row.append(title(label), selectControl(label, name, choices, value, onChange));
  return row;
}

/** The same card for a value that is typed: its name on the left, the field on the right. */
function fieldControl(label, field) {
  const row = create('label', 'row picker');
  field.setAttribute('aria-label', label);
  row.append(title(label), field);
  return row;
}

function selectControl(label, name, choices, value, onChange) {
  const current = choices.find((choice) => choice.value === value);
  const select = create('select');
  select.name = name;
  select.setAttribute('aria-label', label);
  for (const choice of choices) {
    const option = create('option', '', choice.label);
    option.value = JSON.stringify(choice.value);
    option.selected = choice === current;
    option.disabled = choice.disabled === true;
    select.append(option);
  }
  select.addEventListener('change', () => onChange(JSON.parse(select.value)));
  const control = create('span', 'select-control');
  control.append(select);
  return control;
}

// The TV's gradient row covers two settings: on, subtle (uploaded photos only) or off.
function gradientRow() {
  const { wallpaper_gradient: on, subtle_photo_gradient: subtle } = state.settings;
  return choiceControl(
    state.labels.wallpaperGradient,
    'gradient',
    state.choices.gradient,
    on ? (subtle ? 'subtle' : 'on') : 'off',
    (value) =>
      changeMany({
        wallpaper_gradient: value !== 'off',
        subtle_photo_gradient: value === 'subtle',
      }),
  );
}

function rotationRow() {
  const { wallpaper_cycle, wallpaper_interval_minutes } = state.settings;
  return choiceControl(
    state.labels.wallpaperCycle,
    'wallpaper_rotation',
    state.choices.wallpaper_rotation,
    wallpaper_cycle ? wallpaper_interval_minutes : null,
    (minutes) =>
      changeMany({
        wallpaper_cycle: minutes !== null,
        wallpaper_interval_minutes: minutes ?? wallpaper_interval_minutes,
      }),
  );
}

function choiceRow(key, label) {
  return pickerRow(key, label);
}

function wallpapers() {
  const grid = create('div', 'wallpapers');
  for (const background of state.backgrounds) {
    if (pendingRemoval.has(background.id)) continue;
    const cell = create('div', 'wallpaper-cell');
    const button = create('button', 'wallpaper');
    button.type = 'button';
    button.setAttribute('aria-pressed', String(background.id === state.settings.background));
    const image = create('img');
    image.loading = 'lazy';
    image.alt = '';
    image.width = 480;
    image.height = 270;
    image.src = `api/thumbnail/${encodeURIComponent(background.id)}`;
    button.append(image, create('span', '', background.name || strings.custom));
    button.addEventListener('click', () => change('background', background.id));
    cell.append(button);
    // The owner's own photos can be deleted, except the one showing.
    if (!background.name && background.id !== state.settings.background) {
      const remove = create('button', 'photo-delete');
      remove.type = 'button';
      remove.title = strings.deletePhoto;
      remove.setAttribute('aria-label', strings.deletePhoto);
      remove.addEventListener('click', () => {
        const id = background.id;
        pendingRemoval.add(id);
        render();
        undoable(
          state.labels.photoDeleted,
          () => deletePhoto(id),
          () => {
            pendingRemoval.delete(id);
            render();
          },
        );
      });
      cell.append(remove);
    }
    grid.append(cell);
  }
  const add = create('label', 'wallpaper add-photo');
  const input = create('input');
  input.type = 'file';
  input.accept = 'image/jpeg,image/png,image/webp';
  input.multiple = true;
  input.addEventListener('change', () => {
    const files = [...input.files];
    input.value = '';
    // One photo gets the cropper; several are centred and cropped like the cropper's start.
    if (files.length === 1) openCropper(files[0]);
    else if (files.length > 1) uploadMany(files);
  });
  const plus = create('span', 'add-plus', '+');
  add.append(input, plus, create('span', '', strings.addPhoto));
  grid.append(add);
  return grid;
}

/* ---------- System ---------- */

function runAction(action) {
  queue = queue.then(async () => {
    try {
      apply(await call('api/action', { action }));
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
    }
  });
  return queue;
}

/* ---------- Undo ---------- */

// Removing something takes effect after a few seconds; until then the toast can bring it back.
// Items waiting for removal stay out of the lists meanwhile.
const pendingRemoval = new Set();
let pendingUndo = null;

function undoable(text, commit, restore) {
  finishUndo();
  const timer = setTimeout(finishUndo, 6000);
  pendingUndo = { commit, restore, timer };
  element('undo-text').textContent = text;
  element('undo-button').textContent = state.labels.undo;
  element('undo').hidden = false;
}

function finishUndo() {
  const pending = pendingUndo;
  if (!pending) return;
  pendingUndo = null;
  clearTimeout(pending.timer);
  element('undo').hidden = true;
  pending.commit();
}

element('undo-button').addEventListener('click', () => {
  const pending = pendingUndo;
  if (!pending) return;
  pendingUndo = null;
  clearTimeout(pending.timer);
  element('undo').hidden = true;
  navigator.vibrate?.(8);
  pending.restore();
});

// Leaving the page carries out what was removed rather than forgetting it.
addEventListener('pagehide', finishUndo);
document.addEventListener('visibilitychange', () => {
  if (document.visibilityState === 'hidden') finishUndo();
});

// A local HTTP page may only support a shortcut. Use the browser's own menu,
// and never copy the pairing PIN or device key into a launch URL.
function homeScreenGuide() {
  if (navigator.standalone || matchMedia('(display-mode: standalone)').matches) return null;
  const ios =
    /iPhone|iPad|iPod/.test(navigator.userAgent) ||
    (/Macintosh/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
  if (!ios && !/Android/.test(navigator.userAgent)) return null;

  const l = state.labels;
  const card = create('aside', 'row home-guide');
  const icon = create('img');
  icon.src = '/icon-180.png';
  icon.alt = '';
  const copy = create('div');
  copy.append(
    create('h2', '', l.homeScreen),
    create('p', 'muted', ios ? l.homeScreenIos : l.homeScreenAndroid),
  );
  card.append(icon, copy);
  if (!homeGuideDismissed) {
    const done = create('button', 'pill-button strong', l.done);
    done.type = 'button';
    done.addEventListener('click', () => {
      homeGuideDismissed = true;
      try {
        localStorage.setItem('luma-home-guide', 'dismissed');
      } catch {
        // Keep it dismissed for this visit when browser storage is disabled.
      }
      render();
    });
    card.append(done);
  }
  return card;
}

let shortcutAsked = false;

function switcherSection(field, label) {
  const { labels, choices, system } = state;
  const status = system[`${field}_notice`];
  const row = choiceControl(labels[label], field, choices.switcher, system[field], (value) => {
    select.disabled = true;
    runAction(`${field}_${value}`).finally(() => {
      select.disabled = false;
    });
  });
  const select = row.querySelector('select');
  select.disabled = system.button_mapper?.busy === true || status === 'pleaseWait';
  const notice = labels[status];
  if (!notice) return group(null, row);
  const warning = create('p', 'hint', notice);
  warning.setAttribute('role', 'status');
  return group(null, row, warning);
}

function shortcutSection() {
  const { labels, choices, system } = state;
  const value = system.shortcut;
  if (tab === 'remote' && value === 'unknown' && !shortcutAsked) {
    shortcutAsked = true;
    // A failed read can be retried on the next settings poll.
    runAction('shortcut_status').finally(() => {
      shortcutAsked = false;
    });
  }
  const loading = value === 'unknown' || value === 'busy';
  const notice = {
    conflict: labels.shortcutConflict,
    blocked: labels.shortcutBlocked,
    inactive: labels.shortcutInactive,
    unavailable: labels.shortcutUnavailable,
  }[value];
  // A denied update does not tell us the previous selection. Keep Off available
  // as a real change, even when it is the first choice in the list.
  const options = choices.shortcut.some((option) => option.value === value)
    ? choices.shortcut
    : [
        { value, label: loading ? labels.pleaseWait : strings.select, disabled: true },
        ...choices.shortcut,
      ];
  const row = choiceControl(labels.remoteShortcut, 'shortcut', options, value, (button) => {
    select.disabled = true;
    runAction(`shortcut_${button}`).finally(() => {
      select.disabled = false;
    });
  });
  const select = row.querySelector('select');
  select.disabled = loading || system.button_mapper?.busy === true;
  const help = create('p', 'hint', labels.remoteShortcutHelp);
  row.id = 'remote-shortcut';
  help.id = 'shortcut-help';
  select.setAttribute('aria-describedby', help.id);
  if (!notice) return group(null, row, help);
  const warning = create('p', 'hint', notice);
  warning.id = 'shortcut-notice';
  warning.setAttribute('role', 'alert');
  select.setAttribute('aria-describedby', `${warning.id} ${help.id}`);
  return group(null, row, warning, help);
}

// Commands refer to the displayed revision. Never replay a tap against a
// newer set of rows, even when the TV is still handling the last command.
function buttonMapperSection() {
  const { labels, system } = state;
  const panel = system.button_mapper;
  if (!panel || (panel.root && panel.busy && !panel.rows.length)) {
    if (!panel && !remoteOpen && !mapperPending) {
      mapperPending = true;
      runAction('buttons_open').finally(() => {
        mapperPending = false;
      });
    }
    const loading = create('div', 'row mapper-row mapper-skeleton');
    loading.setAttribute('role', 'status');
    loading.append(create('span', 'sr-only', labels.pleaseWait));
    return group(null, loading);
  }
  const depth = panel.depth ?? 0;
  const returning = !panel.busy && depth < mapperDepth;
  if (!panel.busy) {
    mapperDepth = depth;
    mapperQueries.length = panel.appPicker ? depth + 1 : depth;
  }
  const controls = [];
  const send = (operation) => {
    if (
      !state ||
      mapperPending ||
      panel?.busy ||
      state.system.button_mapper?.revision !== panel?.revision
    )
      return;
    mapperPending = true;
    const enabled = controls.filter((control) => !control.disabled);
    for (const control of enabled) control.disabled = true;
    const command = 'buttons_' + panel.revision + '_' + operation;
    runAction(command).finally(() => {
      mapperPending = false;
      for (const control of enabled) control.disabled = false;
      if (state && tab === 'remote' && document.activeElement === document.body) {
        const adjust = /^(prev|next)_/.test(operation) ? element('mapper-' + operation) : null;
        const focus = adjust ?? element('mapper-heading') ?? element('button-mapper');
        focus?.focus();
      }
    });
  };
  function button(label, operation, style = 'pill-button') {
    const node = create('button', style, label);
    node.type = 'button';
    node.disabled = Boolean(panel.busy);
    if (operation) {
      node.id = 'mapper-' + operation;
      node.addEventListener('click', () => send(operation));
    }
    controls.push(node);
    return node;
  }
  const rows = [];
  if (!panel.root || panel.title) {
    const header = create('div', 'mapper-header');
    if (!panel.root) header.append(button(strings.back, 'back'));
    if (panel.title) {
      const heading = create('h3', '', panel.title);
      heading.tabIndex = -1;
      heading.id = 'mapper-heading';
      header.append(heading);
    }
    if (!panel.root) header.append(button(labels.close, 'close'));
    rows.push(header);
  }
  if (panel.hint) rows.push(create('p', 'hint', panel.hint));
  if (panel.root && panel.shortcut) {
    rows.push(shortcutSection());
    if (state.choices?.switcher) {
      rows.push(switcherSection('switcher', 'remoteSwitcher'));
      rows.push(switcherSection('quick', 'remoteQuick'));
      rows.push(switcherSection('advanced', 'remoteAdvanced'));
    }
  }
  if (panel.message) {
    const status = create('p', 'hint', panel.message);
    status.setAttribute('role', 'status');
    rows.push(status);
  }

  if (panel.field) {
    const field = panel.field;
    const form = create('form', 'row stacked');
    const label = create('label', 'title', field.label);
    label.htmlFor = 'mapper-field';
    // The editor never reads previous field contents into the companion.
    const input = create(field.multiline ? 'textarea' : 'input', 'text-field');
    input.id = 'mapper-field';
    input.name = 'mapper-field';
    input.autocomplete = 'off';
    input.autocapitalize = 'off';
    input.spellcheck = false;
    input.placeholder = field.placeholder;
    input.disabled = panel.busy;
    const error = create('p', 'hint mapper-error');
    error.id = 'mapper-error';
    error.setAttribute('role', 'alert');
    input.setAttribute('aria-describedby', error.id);
    input.addEventListener('input', () => {
      error.textContent = '';
      input.setAttribute('aria-invalid', 'false');
    });
    const done = create('button', 'pill-button strong', labels.done);
    done.type = 'submit';
    done.disabled = panel.busy;
    controls.push(input, done);
    form.append(label, input, error, done);
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      if (new TextEncoder().encode(input.value).length > 4096) {
        input.setAttribute('aria-invalid', 'true');
        error.textContent = labels.mapperTextTooLong;
        input.focus();
        return;
      }
      send('text_' + input.value);
    });
    rows.push(form);
  } else {
    const icons = new Map((state.library?.apps ?? []).map((app, index) => [app.id, index]));
    const lines = [];
    let search;
    if (panel.appPicker) {
      search = create('input', 'text-field');
      search.type = 'search';
      search.name = 'mapper-search';
      search.placeholder = labels.mapperSearch;
      search.setAttribute('aria-label', labels.mapperSearch);
      search.value = mapperQueries[depth] ?? '';
      rows.push(search);
    }
    panel.rows.forEach((row, index) => {
      const reset = row.reset === true;
      const pick = button(
        '',
        reset ? null : 'pick_' + index,
        row.press ? 'mapper-pick mapper-press' : 'mapper-pick',
      );
      if (row.disabled) pick.disabled = true;
      if (row.appId === 'com.ecklf.luma') {
        pick.append(create('span', 'thumb mapper-luma'));
      } else if (icons.has(row.appId)) {
        pick.append(thumb(icons.get(row.appId)));
      }
      pick.append(title(row.title));
      if (row.detail) pick.append(create('span', 'muted', row.detail));
      const line = create(
        'div',
        row.group ? 'row mapper-row mapper-group-start' : 'row mapper-row',
      );
      line.append(pick);
      if (row.adjust) {
        const previous = button('‹', 'prev_' + index);
        const next = button('›', 'next_' + index);
        previous.setAttribute('aria-label', strings.left + ' · ' + row.title);
        next.setAttribute('aria-label', strings.right + ' · ' + row.title);
        line.append(previous, next);
      }
      lines.push(line);
      rows.push(line);
      if (reset) {
        rows.push(
          resetDialog(pick, 'mapper-reset', row.title, labels.mapperResetHint, () => {
            send('reset_' + index);
          }),
        );
      }
    });
    if (search) {
      const empty = create('p', 'hint', labels.mapperNoMatches);
      empty.setAttribute('role', 'status');
      rows.push(empty);
      const filter = () => {
        mapperQueries[depth] = search.value;
        const query = search.value.trim().toLowerCase();
        // Keep the original revision and row index even when only one result remains.
        lines.forEach((line, index) => {
          line.hidden = !panel.rows[index].title.toLowerCase().includes(query);
        });
        empty.hidden = lines.some((line) => !line.hidden);
      };
      search.addEventListener('input', filter);
      search.addEventListener('keydown', (event) => {
        if (event.key === 'ArrowDown' || event.key === 'Enter') {
          event.preventDefault();
          lines
            .find((line) => !line.hidden)
            ?.querySelector('button')
            ?.focus();
        }
      });
      filter();
    }
  }
  const section = group(null, ...rows);
  section.tabIndex = -1;
  section.id = 'button-mapper';
  section.setAttribute('aria-busy', String(panel.busy));
  if (returning && panel.selected != null) {
    // Replies can arrive through either the command or the next poll.
    queueMicrotask(() => {
      if (!section.isConnected || document.activeElement !== document.body) return;
      const selected = section.querySelector('#mapper-pick_' + panel.selected);
      if (selected && !selected.closest('[hidden]')) {
        selected.focus({ preventScroll: true });
        selected.scrollIntoView({ block: 'nearest' });
      }
    });
  }
  return section;
}

// Nested launch pickers must never overwrite the parent rule filter.
const mapperQueries = [];
let mapperDepth = 0;

// Keep the current settings page inert behind one dialog across status polls.
function showMapperPrompt() {
  const dialog = element('mapper-listening');
  const panel = state.system?.button_mapper;
  if (remoteOpen || tab !== 'remote' || !panel?.listening) {
    if (dialog.open) dialog.close();
    return false;
  }
  element('mapper-listening-title').textContent = panel.title;
  element('mapper-listening-hint').textContent = panel.hint ?? '';
  if (!dialog.open) dialog.showModal();
  return true;
}

// A replay belongs to this browser, not the TV. Keep it outside the settings
// rows (replaced by polls) and the dialogs that require Full Control.
async function replayWhatsNew() {
  if (!state || element('whats-new-dialog')?.open) return;
  const l = state.labels;
  const dialog = create('dialog', 'whats-new');
  dialog.id = 'whats-new-dialog';
  dialog.lang = document.documentElement.lang;
  dialog.dir = document.documentElement.dir;
  dialog.setAttribute('aria-label', l.whatsNew);
  const header = create('div', 'pairing-info-header');
  const caption = create('span', 'muted', l.pleaseWait);
  const close = create('button', 'pill-button', '×');
  close.type = 'button';
  close.setAttribute('aria-label', l.close);
  let back = () => dialog.close();
  close.addEventListener('click', () => back());
  header.append(caption, close);
  const content = create('div', 'whats-new-slide');
  content.setAttribute('aria-live', 'polite');
  content.setAttribute('aria-atomic', 'true');
  dialog.append(header, content);
  const controller = new AbortController();
  dialog.addEventListener('close', () => {
    controller.abort();
    dialog.remove();
    if (state) element('whats-new-open')?.focus();
  });
  document.body.append(dialog);
  dialog.showModal();

  try {
    const guide = await call('api/whats-new', undefined, controller.signal);
    if (!dialog.open) return;
    if (!guide?.slides?.length) throw new Error(strings.offline);
    const { slides, version } = guide;
    function replayNote() {
      if (!guide.replayLines) return create('p', 'muted', guide.replayHint);
      const note = create('p', 'muted');
      guide.replayLines.forEach(({ before, label, after }, index) => {
        if (index) note.append('\n');
        note.append(before, create('strong', '', label), after);
      });
      return note;
    }
    const actions = create('div', 'pairing-info-actions');
    const previous = create('button', 'pill-button', l.whatsNewPrevious);
    const next = create('button', 'pill-button strong');
    previous.type = next.type = 'button';
    actions.append(previous, next);
    dialog.append(actions);
    let page = 0;
    function display(index) {
      const slide = slides[index];
      if (!slide) return;
      page = index;
      const last = page === slides.length - 1;
      caption.dir = page === 0 ? dialog.dir : 'ltr';
      caption.textContent =
        page === 0 ? `${l.whatsNew} · ${version}` : `${page + 1} / ${slides.length}`;
      close.classList.toggle('whats-new-exit', page === 0);
      close.setAttribute('aria-label', page === 0 ? l.whatsNewExit : l.close);
      close.textContent = page === 0 ? l.whatsNewExit : '×';
      if (page === 0) close.prepend(element('key-back').querySelector('svg').cloneNode(true));
      const parts = [create('h2', '', slide.title)];
      if (slide.body) parts.push(create('p', '', slide.body));
      if (slide.note) parts.push(last ? replayNote() : create('p', 'whats-new-path', slide.note));
      if (slide.credit) parts.push(create('p', 'whats-new-credit', slide.credit));
      if (slide.image) {
        const url = new URL(slide.image, location.href);
        if (url.origin === location.origin) {
          const image = create('img');
          image.alt = '';
          image.src = url.href;
          image.width = last ? 268 : 640;
          image.height = last ? 146 : 360;
          parts.push(image);
        }
      }
      content.classList.toggle('sign-off', last);
      content.replaceChildren(...parts);
      content.scrollTop = 0;
      previous.hidden = page === 0;
      next.textContent = last ? l.whatsNewFinish : l.whatsNewNext;
      if (page === 0) next.focus();
    }
    previous.addEventListener('click', () => display(page - 1));
    next.addEventListener('click', () =>
      page === slides.length - 1 ? dialog.close() : display(page + 1),
    );
    dialog.addEventListener('keydown', (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey) return;
      // Repeated Escape presses can otherwise force a non-cancelable native close.
      if (event.key === 'Escape') {
        event.preventDefault();
        if (!event.repeat) back();
        return;
      }
      if (content.hidden || (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight')) return;
      event.preventDefault();
      const forward = dialog.dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight';
      display(page + (event.key === forward ? 1 : -1));
    });
    display(0);

    // Escape and native Back request a close. Keep the slide intact while we ask;
    // an explicit Finish or loss of pairing still closes the dialog directly.
    const question = create('div', 'whats-new-slide');
    question.hidden = true;
    const hint = replayNote();
    hint.id = 'whats-new-replay-hint';
    const choices = create('div', 'pairing-info-actions');
    const cancel = create('button', 'pill-button strong', l.cancel);
    const finish = create('button', 'pill-button', l.whatsNewFinish);
    cancel.type = finish.type = 'button';
    cancel.setAttribute('aria-describedby', hint.id);
    choices.append(cancel, finish);
    question.append(create('h2', '', guide.finishTitle), hint, choices);
    dialog.append(question);
    back = () => {
      const ask = question.hidden;
      header.hidden = content.hidden = actions.hidden = ask;
      question.hidden = !ask;
      dialog.setAttribute('aria-label', ask ? guide.finishTitle : l.whatsNew);
      (ask ? cancel : next).focus();
    };
    cancel.addEventListener('click', back);
    finish.addEventListener('click', () => dialog.close());
    dialog.addEventListener('cancel', (event) => {
      event.preventDefault();
      back();
    });
  } catch (error) {
    if (!dialog.open) return;
    if (error instanceof PairingNeeded) return startPairing(error.message);
    caption.textContent = l.whatsNew;
    content.append(create('p', 'pairing-info-error', error.message));
  }
}

function systemSection() {
  const l = state.labels;
  const system = state.system;
  const replay = create('button', 'row action-row', l.whatsNew);
  replay.id = 'whats-new-open';
  replay.type = 'button';
  replay.setAttribute('aria-haspopup', 'dialog');
  replay.addEventListener('click', replayWhatsNew);
  const update = create('div', 'row stacked update-card');
  update.append(
    create('span', 'title', system.update_title),
    create('span', 'muted', system.update_detail),
  );
  const updateButton = create('button', 'pill-button strong', system.update_action);
  updateButton.type = 'button';
  updateButton.disabled = system.update_busy;
  updateButton.addEventListener('click', () => runAction('update'));
  update.append(updateButton);

  const action = (label, name, busy) => {
    const row = create('button', 'row action-row', label);
    row.type = 'button';
    row.disabled = busy;
    row.addEventListener('click', () => {
      row.disabled = true;
      runAction(name);
      message(strings.saved);
    });
    return row;
  };

  // Show as TV input: read once, like the TV's System section; changing it takes a moment.
  if (tab === 'system' && system.tv_input === 'unknown' && !tvInputAsked) {
    tvInputAsked = true;
    runAction('tv_input_status');
  }
  const tvInput = switchControl(l.tvInput, system.tv_input === 'on', () => {
    runAction('tv_input');
    message(strings.saved);
  });
  tvInput.querySelector('input').disabled = ['unknown', 'busy'].includes(system.tv_input);

  const automatic = toggleRow('show_whats_new', l.whatsNewAutomatic);
  automatic.id = 'whats-new-updates';
  return [
    group(null, update, toggleRow('update_notifications', l.updateNotifications)),
    group(null, replay, automatic),
    group(
      null,
      action(system.refreshing ? l.refreshNotice : l.refreshApps, 'refresh', system.refreshing),
      action(l.resetIconCache, 'reset_icons', false),
      choiceRow('text_rendering', l.textRendering),
      tvInput,
    ),
  ];
}

function controlCenterSection() {
  const l = state.labels;
  return [
    group(null, create('p', 'hint', l.controlCenterPrivate)),
    group(
      l.webAccess,
      toggleRow('web_access', l.webAccessToggle),
      create('p', 'hint', l.webAccessToggleHint),
      toggleRow('tv_remote', l.tvRemote),
      create(
        'p',
        'hint',
        state.settings.tv_remote
          ? ({
              confirm: l.tvRemoteConfirm,
              ready: l.tvRemoteReady,
              denied: l.tvRemoteDenied,
              unavailable: l.tvRemoteUnavailable,
            }[state.tvRemote] ?? l.tvRemoteHint)
          : l.tvRemoteHint,
      ),
    ),
    group(l.guestWifi, toggleRow('guest_wifi', l.guestWifi)),
  ];
}

let tvInputAsked = false;

// Follow system tasks and Control Center switches changed on the TV or another device.
let mapperPending = false;
const INPUT_WAIT_LIMIT = 20;
let inputWaitPolls = 0;
setInterval(() => {
  if (!state || document.visibilityState !== 'visible') return;
  const liveTab =
    tab === 'system' || tab === 'remote' || tab === 'controlCenter' || tab === 'content';
  const waitingForInputs =
    state.inputsReady === false && !state.inputs?.length && inputWaitPolls < INPUT_WAIT_LIMIT;
  if (liveTab || waitingForInputs) {
    if (mapperPending) return;
    const before = state;
    if (!liveTab) inputWaitPolls++;
    call('api/settings')
      .then((result) => {
        // A poll can finish after a mapper action or another settings request.
        if (mapperPending || state !== before) return;
        if (result.inputsReady !== false || result.inputs?.length) {
          inputWaitPolls = 0;
        }
        if (state.content && result?.content && contentIsOlder(result.content, state.content))
          return;
        // Replacing a focused native picker closes its menu mid-selection.
        if (
          ['shortcut', 'switcher', 'quick', 'advanced'].includes(document.activeElement?.name) ||
          (!liveTab && document.activeElement?.tagName === 'SELECT')
        )
          return;
        if (!liveTab) {
          // Wait until the initial input read completes (or inputs arrive) so
          // unrelated tabs and the Remote view are not rebuilt needlessly.
          if (result.inputsReady === false && !result.inputs.length) {
            if (
              remoteOpen &&
              (state.tvRemote !== result.tvRemote ||
                state.settings.tv_remote !== result.settings.tv_remote ||
                state.tvRemoteError !== result.tvRemoteError)
            ) {
              state.tvRemote = result.tvRemote;
              state.tvRemoteError = result.tvRemoteError;
              state.settings.tv_remote = result.settings.tv_remote;
              showRemote();
            }
            return;
          }
          apply(result);
          return;
        }
        const panel = state.system?.button_mapper;
        const shortcutChanged =
          panel?.root &&
          (state.system.shortcut !== result.system.shortcut ||
            state.system.switcher !== result.system.switcher ||
            state.system.quick !== result.system.quick ||
            state.system.quick_notice !== result.system.quick_notice ||
            state.system.advanced !== result.system.advanced ||
            state.system.advanced_notice !== result.system.advanced_notice ||
            state.system.switcher_notice !== result.system.switcher_notice);
        if (
          panel &&
          panel.revision === result.system?.button_mapper?.revision &&
          !panel.busy &&
          !shortcutChanged &&
          (element('mapper-reset')?.open ||
            document.activeElement?.closest?.('#button-mapper') ||
            element('mapper-field')?.value)
        )
          return;
        apply(result);
      })
      .catch((error) => {
        if (state && error instanceof PairingNeeded) startPairing(error.message);
      });
  } else if (remoteOpen) {
    call('api/tv-status')
      .then(({ enabled, status, error, runtime }) => {
        if (
          !state ||
          (state.tvRemote === status &&
            state.settings.tv_remote === enabled &&
            state.tvRemoteError === error &&
            state.runtime === runtime)
        )
          return;
        state.tvRemote = status;
        state.tvRemoteError = error;
        state.runtime = runtime;
        state.settings.tv_remote = enabled;
        showRemote();
      })
      .catch((error) => {
        if (state && error instanceof PairingNeeded) startPairing(error.message);
      });
  }
}, 3000);

/* ---------- Own photos ---------- */

function deletePhoto(id) {
  queue = queue.then(async () => {
    message(strings.saving, false, true);
    try {
      apply(await call('api/photo/delete', { id }));
      pendingRemoval.delete(id);
      message(strings.saved);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
    }
  });
}

async function uploadPhoto(blob) {
  const response = await fetch('api/photo', {
    method: 'POST',
    credentials: 'same-origin',
    headers: { 'Content-Type': 'image/jpeg', 'X-Luma-Request': '1' },
    body: blob,
  });
  const result = await response.json().catch(() => ({}));
  if (result.pair === true) throw new PairingNeeded(result.error);
  if (!response.ok) throw new Error(result.error || strings.offline);
  return result;
}

// The 1920×1080 JPEG the TV stores, cut from a photo with the cropper's math.
async function cropped(bitmap, zoom = 1, horizontal = 0.5, vertical = 0.5) {
  const output = create('canvas');
  output.width = 1920;
  output.height = 1080;
  const { x, y, w, h } = cropRect(bitmap.width, bitmap.height, zoom, horizontal, vertical);
  output.getContext('2d').drawImage(bitmap, x, y, w, h, 0, 0, 1920, 1080);
  return new Promise((resolve) => output.toBlob(resolve, 'image/jpeg', 0.94));
}

// Several photos at once, one after the other, so the TV is never asked to store two at a time.
function uploadMany(files) {
  queue = queue.then(async () => {
    let added = 0;
    for (const [index, file] of files.entries()) {
      message(
        state.labels.uploadingCount.replace('{n}', index + 1).replace('{total}', files.length),
        false,
        true,
      );
      try {
        const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
        const blob = await cropped(bitmap);
        bitmap.close?.();
        apply(await uploadPhoto(blob));
        added += 1;
      } catch (error) {
        if (error instanceof PairingNeeded) return startPairing(error.message);
        message(error.message || strings.offline, true);
        return;
      }
    }
    message(state.labels.photosAdded.replace('{count}', added));
  });
}

// Crops to the TV's 1920×1080 like the wallpaper upload, with the same crop math.
async function openCropper(file) {
  let bitmap;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' });
  } catch {
    message(strings.offline, true);
    return;
  }
  let zoom = 1;
  let horizontal = 0.5;
  let vertical = 0.5;
  const overlay = create('div', 'cropper');
  const sheet = create('div', 'cropper-sheet');
  const canvas = create('canvas', 'crop-canvas');
  canvas.width = 960;
  canvas.height = 540;
  const context = canvas.getContext('2d');
  const draw = () => {
    const { x, y, w, h } = cropRect(bitmap.width, bitmap.height, zoom, horizontal, vertical);
    context.drawImage(bitmap, x, y, w, h, 0, 0, canvas.width, canvas.height);
  };
  let drag = null;
  canvas.addEventListener('pointerdown', (event) => {
    drag = { x: event.clientX, y: event.clientY };
    canvas.setPointerCapture(event.pointerId);
  });
  canvas.addEventListener('pointermove', (event) => {
    if (!drag) return;
    const crop = cropRect(bitmap.width, bitmap.height, zoom, horizontal, vertical);
    const box = canvas.getBoundingClientRect();
    horizontal = panPosition(horizontal, event.clientX - drag.x, bitmap.width, crop.w, box.width);
    vertical = panPosition(vertical, event.clientY - drag.y, bitmap.height, crop.h, box.height);
    drag = { x: event.clientX, y: event.clientY };
    draw();
  });
  for (const end of ['pointerup', 'pointercancel'])
    canvas.addEventListener(end, () => (drag = null));
  const slider = create('input', 'zoom');
  Object.assign(slider, { type: 'range', min: '1', max: '3', step: '0.01', value: '1' });
  slider.setAttribute('aria-label', strings.cropHint);
  slider.addEventListener('input', () => {
    zoom = Number(slider.value);
    draw();
  });
  const close = () => {
    overlay.remove();
    bitmap.close?.();
  };
  const actions = create('div', 'tile-actions');
  const cancel = create('button', 'pill-button', state.labels.cancel);
  cancel.type = 'button';
  cancel.addEventListener('click', close);
  const save = create('button', 'pill-button strong', state.labels.save);
  save.type = 'button';
  save.addEventListener('click', async () => {
    save.disabled = cancel.disabled = true;
    message(strings.uploading, false, true);
    const blob = await cropped(bitmap, zoom, horizontal, vertical);
    try {
      const result = await uploadPhoto(blob);
      apply(result);
      close();
      // Show the new photo right away, like choosing it in the gallery.
      change('background', result.id);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
      save.disabled = cancel.disabled = false;
    }
  });
  actions.append(cancel, save);
  sheet.append(
    create('h2', 'crop-title', strings.cropTitle),
    canvas,
    slider,
    create('p', 'hint', strings.cropHint),
    actions,
  );
  overlay.append(sheet);
  document.body.append(overlay);
  draw();
}

/* ---------- Apps ---------- */

// Luma draws every app tile in sheets of 25 on a 1920×1080 surface; tiles are cut out with CSS,
// so they look exactly like on the TV, brand logos included.
const SHEET = {
  width: 1920,
  height: 1080,
  tile: [360, 202.5],
  origin: [24, 24],
  pitch: [376, 210],
};
const sheets = new Map();
const loadingSheets = new Set();

async function loadSheet(page, again = true) {
  if (loadingSheets.has(page)) return;
  loadingSheets.add(page);
  const known = sheets.get(page)?.frame ?? '';
  try {
    const response = await fetch(`api/apps.jpg?page=${page}&known=${known}`, { cache: 'no-store' });
    if (response.status === 200) {
      const old = sheets.get(page);
      const url = URL.createObjectURL(await response.blob());
      sheets.set(page, { url, frame: response.headers.get('X-Luma-Frame') || '' });
      if (old) URL.revokeObjectURL(old.url);
      for (const thumb of document.querySelectorAll(`[data-sheet="${page}"]`)) {
        thumb.style.backgroundImage = `url("${url}")`;
      }
    }
  } catch {
    // Tiles stay as plain cards; the next visit asks again.
  } finally {
    loadingSheets.delete(page);
  }
  // Icons decode in the background on the TV; pick up late ones.
  if (again) setTimeout(() => loadSheet(page, false), 2500);
}

function thumb(index) {
  const node = create('span', 'thumb');
  const page = Math.floor(index / state.sheet.tiles);
  const slot = index % state.sheet.tiles;
  const column = slot % state.sheet.columns;
  const row = Math.floor(slot / state.sheet.columns);
  const x = SHEET.origin[0] + column * SHEET.pitch[0];
  const y = SHEET.origin[1] + row * SHEET.pitch[1];
  node.dataset.sheet = String(page);
  node.style.backgroundSize = `${(SHEET.width / SHEET.tile[0]) * 100}% auto`;
  node.style.backgroundPosition = `${(x / (SHEET.width - SHEET.tile[0])) * 100}% ${(y / (SHEET.height - SHEET.tile[1])) * 100}%`;
  const sheet = sheets.get(page);
  if (sheet) node.style.backgroundImage = `url("${sheet.url}")`;
  else loadSheet(page);
  return node;
}

function launch(id) {
  navigator.vibrate?.(8);
  call('api/launch', { id }).catch((error) => message(error.message, true));
}

function arrange(favorites, hidden) {
  state.library.favorites = favorites;
  state.library.hidden = hidden;
  render();
  queue = queue.then(async () => {
    message(strings.saving, false, true);
    try {
      apply(await call('api/apps', { favorites, hidden }));
      message(strings.saved);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
      load();
    }
  });
}

function iconButton(icon, label, pressed, action) {
  const button = create('button', `icon-button icon-${icon}`);
  button.append(create('span', 'glyph'));
  button.type = 'button';
  button.title = label;
  button.setAttribute('aria-label', label);
  if (pressed !== undefined) button.setAttribute('aria-pressed', String(pressed));
  button.addEventListener('click', action);
  return button;
}

// Drags a favorite by its tile; a line shows where it would go, the drop saves the order.
function dragFavorite(event, id, row, dock, hold) {
  let target = null;
  const marks = () => dock.querySelectorAll('.drop-before, .drop-after');
  const unmark = () =>
    marks().forEach((other) => other.classList.remove('drop-before', 'drop-after'));
  dragAfterPress(event, row, {
    hold,
    move(dx, dy, pointer) {
      row.classList.add('dragging');
      row.style.transform = `translateY(${dy}px)`;
      const others = [...dock.querySelectorAll('.row.favorite')].filter((other) => other !== row);
      // The first row whose middle is below the finger gets the line above it.
      const below = others.find((other) => {
        const box = other.getBoundingClientRect();
        return pointer.clientY < box.top + box.height / 2;
      });
      unmark();
      target = below ?? null;
      if (below) below.classList.add('drop-before');
      else others.at(-1)?.classList.add('drop-after');
    },
    drop() {
      unmark();
      row.classList.remove('dragging');
      row.style.transform = '';
      const { favorites, hidden } = state.library;
      const next = favorites.filter((item) => item !== id);
      const before = target ? [...dock.children].indexOf(target) : -1;
      const beforeId = before >= 0 ? shownFavorites()[before] : null;
      next.splice(beforeId ? next.indexOf(beforeId) : next.length, 0, id);
      if (next.join() === favorites.join()) return render();
      navigator.vibrate?.(8);
      arrange(next, hidden);
    },
    cancel() {
      unmark();
      row.classList.remove('dragging');
      row.style.transform = '';
      render();
    },
  });
}

function shownFavorites() {
  const known = new Set(state.library.apps.map((app) => app.id));
  return state.library.favorites.filter((id) => known.has(id));
}

// Takes an app out of the favorites at once; the toast puts it back in its old place.
function unfavorite(id, name) {
  const { favorites, hidden } = state.library;
  const before = [...favorites];
  arrange(
    favorites.filter((item) => item !== id),
    hidden,
  );
  undoable(
    state.labels.favoriteRemoved.replace('{app}', name),
    () => {},
    () => arrange(before, state.library.hidden),
  );
}

function appsSection() {
  const l = state.labels;
  const { apps, favorites, hidden } = state.library;
  const index = new Map(apps.map((app, position) => [app.id, position]));
  const title = (id) => apps[index.get(id)]?.title ?? id;

  const dock = create('div', 'rows');
  const shown = favorites.filter((id) => index.has(id));
  shown.forEach((id, position) => {
    const row = create('div', 'row favorite');
    const move = (offset) => {
      const next = [...favorites];
      const from = next.indexOf(id);
      const to = from + offset;
      if (to < 0 || to >= next.length) return;
      [next[from], next[to]] = [next[to], next[from]];
      arrange(next, hidden);
    };
    const up = iconButton('up', `${title(id)} ↑`, undefined, () => move(-1));
    const down = iconButton('down', `${title(id)} ↓`, undefined, () => move(1));
    up.disabled = position === 0;
    down.disabled = position === shown.length - 1;
    const remove = iconButton('heart-filled', l.removeFavorite, true, () =>
      unfavorite(id, title(id)),
    );
    const open = iconButton('open', l.open, undefined, () => launch(id));
    const handle = thumb(index.get(id));
    // The whole row drags, not its buttons. A finger holds briefly first, so a swipe over the
    // list still scrolls; the tile itself drags at once.
    row.addEventListener('pointerdown', (event) => {
      if (event.target.closest('button')) return;
      const hold = event.pointerType === 'touch' && !event.target.closest('.thumb') ? 280 : 0;
      dragFavorite(event, id, row, dock, hold);
    });
    row.append(handle, create('span', 'title', title(id)), open, up, down, remove);
    dock.append(row);
  });
  if (!shown.length) dock.append(create('p', 'hint', l.makeFavorites));

  const grid = create('div', 'app-grid');
  for (const app of apps) {
    const favorite = favorites.includes(app.id);
    const isHidden = hidden.includes(app.id);
    const card = create('div', isHidden ? 'app-card is-hidden' : 'app-card');
    const actions = create('div', 'app-actions');
    actions.append(
      iconButton('open', l.open, undefined, () => launch(app.id)),
      iconButton(
        favorite ? 'heart-filled' : 'heart',
        favorite ? l.removeFavorite : l.addFavorite,
        favorite,
        () =>
          favorite
            ? unfavorite(app.id, app.title)
            : arrange(
                [...favorites, app.id],
                hidden.filter((id) => id !== app.id),
              ),
      ),
      iconButton(isHidden ? 'eye-off' : 'eye', isHidden ? l.showApp : l.hideApp, isHidden, () =>
        arrange(
          favorites.filter((id) => id !== app.id),
          isHidden ? hidden.filter((id) => id !== app.id) : [...hidden, app.id],
        ),
      ),
    );
    const name = create('span', 'app-name', app.title);
    if (isHidden) name.append(create('small', '', ` · ${l.hidden}`));
    card.append(thumb(index.get(app.id)), name, actions);
    grid.append(card);
  }
  return [group(l.favorites, dock), group(l.apps, grid)];
}

/* ---------- Weather location ---------- */

let places = [];
let placeQuery = '';
let placeNote = '';
// The weather widget the search is for; results show under that widget only.
let placeTarget = 'weather';

function placeLabel(place) {
  return [place.name, place.region, place.country].filter(Boolean).join(', ');
}

async function searchPlaces(query, widget = 'weather') {
  placeTarget = widget;
  placeQuery = query;
  placeNote = state.labels.searching;
  places = [];
  render();
  try {
    const result = await call('api/places', { query });
    places = result.places;
    placeNote = places.length ? '' : state.labels.noLocations;
  } catch (error) {
    if (error instanceof PairingNeeded) return startPairing(error.message);
    placeNote = error.message;
  }
  render();
}

function choosePlace(index, widget = 'weather') {
  places = [];
  placeQuery = '';
  placeNote = '';
  queue = queue.then(async () => {
    message(strings.saving, false, true);
    try {
      apply(await call('api/location', { index, widget }));
      message(strings.saved);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
      load();
    }
  });
}

// The first weather widget by default; a further one passes its entry.
function locationRows(entry = null) {
  const l = state.labels;
  const widget = entry ? entry.widget : 'weather';
  const location = entry ? entry.weather.location : state.weatherLocation;
  const own = widgetKey(placeTarget) === widgetKey(widget);
  const rows = [];
  const current = create('div', 'row inline');
  current.append(create('span', 'title', location ? placeLabel(location) : l.setWeatherLocation));
  if (location) {
    const remove = create('button', 'pill-button', l.removeWeatherLocation);
    remove.type = 'button';
    remove.addEventListener('click', () => choosePlace(null, widget));
    current.append(remove);
  }
  rows.push(current);

  const search = create('form', 'row stacked place-search');
  const field = create('input', 'text-field');
  field.type = 'search';
  field.enterKeyHint = 'search';
  field.autocomplete = 'off';
  field.placeholder = l.cityPostcode;
  field.value = own ? placeQuery : '';
  field.setAttribute('aria-label', l.cityPostcode);
  const go = create('button', 'pill-button strong', l.searchLocations);
  go.type = 'submit';
  search.append(field, go);
  search.addEventListener('submit', (event) => {
    event.preventDefault();
    field.blur();
    searchPlaces(field.value.trim(), widget);
  });
  rows.push(search);
  if (!own) return rows;
  if (placeNote) rows.push(create('p', 'hint', placeNote));
  places.forEach((place, index) => {
    const option = create('button', 'row place');
    option.type = 'button';
    option.append(
      create('span', 'title', place.name),
      create('span', 'muted', [place.region, place.country].filter(Boolean).join(', ')),
    );
    option.addEventListener('click', () => choosePlace(index, widget));
    rows.push(option);
  });
  return rows;
}

/* ---------- Shortcuts ---------- */

// The tile being edited: an existing tile's id, 'new', or none.
let editingTile = null;
let tileDraft = null;

function tileGlyph(icon) {
  const mark = create('span', 'input-mark');
  mark.style.setProperty('--icon', `url('icon/tile-${icon || state.tileIcons[0].id}.svg')`);
  return mark;
}

// An address typed without a scheme defaults to http for local automation.
function normalizeUrl(text) {
  const url = text.trim();
  return url && !url.includes('://') ? `http://${url}` : url;
}

async function tileRequest(route, body, done) {
  queue = queue.then(async () => {
    message(strings.saving, false, true);
    try {
      const result = await call(route, body);
      if (route.endsWith('send')) {
        message(done);
        return;
      }
      editingTile = null;
      tileDraft = null;
      apply(result);
      message(done);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
    }
  });
}

function tileEditor() {
  const l = state.labels;
  const form = create('form', 'row stacked tile-editor');
  const field = (label, value, attributes) => {
    const wrap = create('label', 'field');
    const input = create('input', 'text-field');
    Object.assign(input, { type: 'text', autocomplete: 'off', value }, attributes);
    wrap.append(create('span', 'muted', label), input);
    return [wrap, input];
  };
  const [titleField, title] = field(l.tileName, tileDraft.title, {
    maxLength: 40,
    placeholder: l.tileNameHint,
  });
  const [urlField, url] = field(l.tileUrl, tileDraft.url, {
    maxLength: 512,
    inputMode: 'url',
    autocapitalize: 'off',
    spellcheck: false,
    placeholder: editingTile === 'new' ? l.tileUrlHint : l.keepUrl,
  });
  title.addEventListener('input', () => (tileDraft.title = title.value));
  url.addEventListener('input', () => (tileDraft.url = url.value));

  const methods = choiceControl(
    l.requestMethod,
    'tile-method',
    ['POST', 'GET'].map((value) => ({ value, label: value })),
    tileDraft.method,
    (value) => (tileDraft.method = value),
  );
  methods.classList.add('nested');

  const icons = create('div', 'tile-icons');
  for (const icon of state.tileIcons) {
    const choice = create('button', 'tile-icon');
    choice.type = 'button';
    choice.title = icon.name;
    choice.setAttribute('aria-label', icon.name);
    choice.setAttribute(
      'aria-pressed',
      String((tileDraft.icon || state.tileIcons[0].id) === icon.id),
    );
    choice.append(tileGlyph(icon.id));
    choice.addEventListener('click', () => {
      tileDraft.icon = icon.id;
      for (const other of icons.children)
        other.setAttribute('aria-pressed', String(other === choice));
    });
    icons.append(choice);
  }

  const draft = () => ({
    id: editingTile === 'new' ? '' : editingTile,
    title: title.value.trim(),
    url: normalizeUrl(url.value),
    method: tileDraft.method,
    icon: tileDraft.icon,
  });
  const actions = create('div', 'tile-actions');
  const cancel = create('button', 'pill-button', l.cancel);
  cancel.type = 'button';
  cancel.addEventListener('click', () => {
    editingTile = null;
    tileDraft = null;
    render();
  });
  const save = create('button', 'pill-button strong', l.save);
  save.type = 'submit';
  actions.append(cancel, save);

  const extra = create('div', 'tile-actions');
  const test = create('button', 'pill-button', l.testShortcut);
  test.type = 'button';
  test.addEventListener('click', () => {
    const tile = draft();
    if (!tile.title || (!tile.id && !tile.url)) return message(l.tileIncomplete, true);
    tileRequest('api/tiles/send', tile, l.tileSent.replace('{tile}', tile.title));
  });
  extra.append(test);
  if (editingTile !== 'new') {
    const remove = create('button', 'pill-button danger', l.removeTile);
    remove.type = 'button';
    let armed = false;
    remove.addEventListener('click', () => {
      // A second press confirms, so a stray tap cannot remove a shortcut.
      if (!armed) {
        armed = true;
        remove.textContent = `${l.removeTile}?`;
        return;
      }
      tileRequest('api/tiles/remove', draft(), strings.saved);
    });
    extra.append(remove);
  }

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const tile = draft();
    if (!tile.title || (!tile.id && !tile.url)) return message(l.tileIncomplete, true);
    tileRequest('api/tiles/save', tile, strings.saved);
  });
  form.append(
    titleField,
    urlField,
    methods,
    create('span', 'muted field-label', l.icon),
    icons,
    actions,
    extra,
  );
  return form;
}

function editEndpoint(tile) {
  editingTile = tile?.id ?? 'new';
  tileDraft = {
    title: '',
    method: 'POST',
    ...tile,
    url: '',
    icon: tile?.icon || state.tileIcons[0].id,
  };
  selectedWidget = null;
  render();
  document.querySelector('.tile-editor input')?.focus();
}

/* ---------- Widget layout ---------- */

// The Home grid as on the TV: drag a widget to a free spot, or pick it and then a spot.
// The TV's placement rules decide either way.
let selectedWidget = null;
// Set while a finger or mouse carries something, so no refresh rebuilds the page under it.
let dragging = false;
// A drag ends with a click on the dragged element; that click must not also select it.
let swallowClick = false;

// Follows a press until it travels a few pixels, then hands every move and the drop to the
// callbacks. A press that stays put remains a plain click.
function dragAfterPress(event, element, { move, drop, cancel, hold = 0 }) {
  if (event.button !== 0) return;
  const start = { x: event.clientX, y: event.clientY };
  let active = false;
  // With `hold`, a finger must rest that long before anything moves; moving sooner scrolls.
  let ready = hold === 0;
  let timer = null;
  const capture = () => {
    try {
      element.setPointerCapture(event.pointerId);
    } catch {
      // The pointer is already gone; the next up or cancel ends the drag.
    }
  };
  if (ready) capture();
  else {
    timer = setTimeout(() => {
      ready = true;
      holding = true;
      navigator.vibrate?.(10);
      element.classList.add('lifted');
      capture();
    }, hold);
  }
  const onMove = (next) => {
    const distance = Math.hypot(next.clientX - start.x, next.clientY - start.y);
    if (!ready) {
      if (distance > 8) finish(next, false);
      return;
    }
    if (!active) {
      if (distance < 6) return;
      active = true;
      dragging = true;
      element.classList.add('dragging');
    }
    move(next.clientX - start.x, next.clientY - start.y, next);
  };
  const finish = (end, dropped) => {
    clearTimeout(timer);
    holding = false;
    element.classList.remove('lifted');
    element.removeEventListener('pointermove', onMove);
    element.removeEventListener('pointerup', onUp);
    element.removeEventListener('pointercancel', onCancel);
    if (!active) return;
    dragging = false;
    swallowClick = true;
    setTimeout(() => {
      swallowClick = false;
    });
    element.classList.remove('dragging');
    if (dropped) drop(end);
    else cancel();
  };
  const onUp = (end) => finish(end, true);
  const onCancel = (end) => finish(end, false);
  element.addEventListener('pointermove', onMove);
  element.addEventListener('pointerup', onUp);
  element.addEventListener('pointercancel', onCancel);
}

// Once a finger has picked something up, the page must not scroll under it.
let holding = false;
document.addEventListener(
  'touchmove',
  (event) => {
    if (holding || dragging) event.preventDefault();
  },
  { passive: false },
);

// The grid cell a dragged widget's top-left corner lands on, kept inside the grid.
function cellUnder(board, entry, left, top) {
  const box = board.getBoundingClientRect();
  const style = getComputedStyle(board);
  const pad = parseFloat(style.paddingLeft);
  const gapX = parseFloat(style.columnGap) || 0;
  const gapY = parseFloat(style.rowGap) || 0;
  const { columns, rows } = state.grid;
  const pitchX = (box.width - 2 * pad + gapX) / columns;
  const pitchY = (box.height - 2 * pad + gapY) / rows;
  const clamp = (value, max) => Math.min(Math.max(value, 0), max);
  const physicalColumn = clamp(Math.round((left - box.left - pad) / pitchX), columns - entry.width);
  return {
    column: style.direction === 'rtl' ? columns - entry.width - physicalColumn : physicalColumn,
    row: clamp(Math.round((top - box.top - pad) / pitchY), rows - entry.height),
  };
}

function dragWidget(event, entry, block, board) {
  const origin = block.getBoundingClientRect();
  const shadow = create('div', 'grid-drop');
  let target = null;
  const clear = () => {
    block.style.transform = '';
    shadow.remove();
  };
  dragAfterPress(event, block, {
    move(dx, dy) {
      block.style.transform = `translate(${dx}px, ${dy}px)`;
      target = cellUnder(board, entry, origin.left + dx, origin.top + dy);
      const same = target.column === entry.column && target.row === entry.row;
      const free = same || fits(entry.widget, target.column, target.row);
      shadow.classList.toggle('blocked', !free);
      shadow.style.gridArea = `${target.row + 1} / ${target.column + 1} / span ${entry.height} / span ${entry.width}`;
      if (!shadow.isConnected) board.append(shadow);
    },
    drop() {
      const moved = target && (target.column !== entry.column || target.row !== entry.row);
      if (moved && fits(entry.widget, target.column, target.row)) {
        navigator.vibrate?.(8);
        // Show it where it landed right away; the TV's answer confirms or corrects it.
        entry.column = target.column;
        entry.row = target.row;
        selectedWidget = null;
        render();
        changeWidgets({ action: 'move', widget: entry.widget, ...target });
      } else {
        clear();
        render();
      }
    },
    cancel() {
      clear();
      render();
    },
  });
}

// Widgets are "weather" or, for further ones of a kind, { extra_weather: 0 }.
function widgetKey(widget) {
  return JSON.stringify(widget);
}

function sameWidget(a, b) {
  return a !== null && b !== null && widgetKey(a) === widgetKey(b);
}

function widgetKind(widget) {
  return typeof widget === 'string' ? widget : Object.keys(widget)[0].replace('extra_', '');
}

// What a city or symbol tells apart, as on the TV. The next widget to add has neither.
const widgetDetail = (entry) => entry.weather?.location?.name || entry.market?.symbol;

function widgetType(entry) {
  if (entry.shortcut)
    return (
      state.tiles.find((tile) => tile.id === entry.shortcut)?.title ?? state.labels.invokeEndpoint
    );
  if (entry.lua) return entry.lua.name;
  const l = state.labels;
  return (
    {
      greeting: l.greeting,
      weather_forecast: l.weatherForecast,
      crypto: l.crypto,
      stocks: l.stocks,
    }[widgetKind(entry.widget)] ?? l.weather
  );
}

/** The TV's name for a widget on its grid: "Prague" or "BTC", or "Crypto" before it is set. */
const widgetName = (entry) => widgetDetail(entry) || widgetType(entry);

/** For lists, where a city alone would not say what it belongs to: "Crypto · BTC". */
function widgetTitle(entry) {
  const detail = widgetDetail(entry);
  return detail ? `${widgetType(entry)} · ${detail}` : widgetType(entry);
}

// A further weather widget: the same settings as the first one, kept per widget.
function weatherRows(entry) {
  const l = state.labels;
  const c = state.choices;
  const config = entry.weather;
  const name = widgetKey(entry.widget);
  const send = (field, value) => {
    entry.weather = { ...config, [field]: value };
    const { unit, style, small, show_location, show_icon, icons } = entry.weather;
    if (field === 'show_icon') render();
    changeWidgets({
      action: 'weather',
      widget: entry.widget,
      unit,
      style,
      small,
      show_location,
      show_icon,
      icons,
    });
  };
  return [
    ...locationRows(entry),
    choiceControl(l.temperature, `unit-${name}`, c.temperature_unit, config.unit, (value) =>
      send('unit', value),
    ),
    choiceControl(l.weatherStyle, `style-${name}`, c.weather_style, config.style, (value) =>
      send('style', value),
    ),
    choiceControl(l.widgetSize, `size-${name}`, c.weather_small, config.small, (value) =>
      send('small', value),
    ),
    switchControl(l.weatherShowLocation, config.show_location, (value) =>
      send('show_location', value),
    ),
    switchControl(l.weatherShowIcon, config.show_icon, (value) => send('show_icon', value)),
    ...(config.show_icon
      ? [
          choiceControl(
            l.weatherIconStyle,
            `icons-${name}`,
            c.weather_icons,
            config.icons,
            (value) => send('icons', value),
          ),
        ]
      : []),
  ];
}

function stockSearch(entry, send) {
  const l = state.labels;
  const form = create('form', 'row stacked');
  const field = create('input', 'text-field');
  field.type = 'search';
  field.name = 'stock-query';
  field.autocomplete = 'off';
  field.enterKeyHint = 'search';
  field.maxLength = 40;
  field.placeholder = 'Apple, AAPL…';
  field.setAttribute('aria-label', l.stockSearch);
  const go = create('button', 'pill-button strong', l.stockSearch);
  go.type = 'submit';
  const results = create('div', 'stock-results');
  results.setAttribute('aria-live', 'polite');
  form.append(field, go);
  let current;
  const cancel = () => {
    current?.abort();
    current = undefined;
    results.replaceChildren();
    if (cancelStockSearch === cancel) cancelStockSearch = undefined;
  };
  field.addEventListener('input', cancel);
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    cancelStockSearch?.();
    const query = field.value.trim();
    if (!query) {
      field.focus();
      return;
    }
    const request = new AbortController();
    current = request;
    cancelStockSearch = cancel;
    results.replaceChildren(create('p', 'hint', l.searching));
    try {
      const reply = await call('api/stocks', { query }, request.signal);
      if (request.signal.aborted) return;
      results.replaceChildren();
      if (!reply.results.length) results.append(create('p', 'hint', l.stockNoResults));
      for (const { symbol, name, exchange } of reply.results) {
        const option = create('button', 'row place');
        option.type = 'button';
        option.append(title([symbol, name].filter(Boolean).join(' · ')));
        if (exchange) option.append(create('span', 'muted', exchange));
        option.addEventListener('click', () => {
          cancel();
          send(symbol, entry.market.currency);
        });
        results.append(option);
      }
    } catch (error) {
      if (request.signal.aborted) return;
      if (error instanceof PairingNeeded) return startPairing(error.message);
      results.replaceChildren(create('p', 'hint', l.stockSearchFailed));
    }
  });
  return [form, results];
}

// A crypto or stocks widget: its symbol (checked by the TV) and currency.
function marketRows(entry) {
  const l = state.labels;
  const config = entry.market;
  const send = (symbol, currency) =>
    changeWidgets({ action: 'market', widget: entry.widget, symbol, currency });
  const row = create('label', 'row stacked');
  const field = create('input', 'text-field');
  field.type = 'text';
  field.maxLength = 32;
  field.autocomplete = 'off';
  field.autocapitalize = 'characters';
  field.enterKeyHint = 'done';
  field.value = config.symbol;
  field.setAttribute('aria-label', l.marketSymbol);
  field.addEventListener('change', () => {
    const symbol = field.value.trim();
    if (symbol) send(symbol, config.currency);
  });
  field.addEventListener('keydown', (event) => event.key === 'Enter' && field.blur());
  row.append(title(l.marketSymbol), field);
  if (widgetKind(entry.widget) === 'stocks') return [row, ...stockSearch(entry, send)];
  return [
    row,
    choiceControl(
      l.currency,
      `currency-${widgetKey(entry.widget)}`,
      state.choices.currency,
      config.currency,
      (value) => send(config.symbol, value),
    ),
  ];
}

// The browser never executes scripts. Preview is a bounded set of native rows
// returned by the TV with user-supplied sample JSON, not a live feed request.
let luaDraft;

function downloadLua(name, code) {
  const link = create('a');
  link.download = `${name.replace(/[^\p{L}\p{N}_-]+/gu, '-').slice(0, 64) || 'widget'}.lua`;
  link.href = URL.createObjectURL(new Blob([code], { type: 'text/plain;charset=utf-8' }));
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}

/** Copies text that is nowhere on the page. False if the browser does not allow it. */
async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    // Local HTTP often lacks navigator.clipboard, but can copy a selection.
    const field = create('textarea', 'sr-only');
    field.value = text;
    field.readOnly = true;
    document.body.append(field);
    field.select();
    const copied = document.execCommand?.('copy') === true;
    field.remove();
    return copied;
  }
}

function copiedMark(b, label) {
  b.textContent = '✓';
  setTimeout(() => {
    b.textContent = state?.labels[label] ?? '';
  }, 1800);
}

function luaSkill(button) {
  const box = create('div', 'lua-field');
  const command = create('input', 'text-field');
  command.readOnly = true;
  command.dir = 'ltr';
  command.setAttribute('aria-label', 'luma-widget · Agent Skill');
  command.value = 'npx skills add ecklf/lg-luma --skill luma-widget';
  command.addEventListener('click', () => command.select());
  const copy = button(state.labels.luaCopy, async (b) => {
    command.focus();
    command.select();
    try {
      await navigator.clipboard.writeText(command.value);
    } catch {
      // Local HTTP often lacks navigator.clipboard. Leave the text selected
      // for manual copying when the older browser command is unavailable.
      if (!document.execCommand?.('copy')) return;
    }
    copiedMark(b, 'luaCopy');
  });
  const actions = create('div', 'tile-actions');
  actions.append(command, copy);
  box.append(create('span', 'hint', 'luma-widget · Agent Skill'), actions);
  return box;
}

let luaGradient = 0;

function luaCurve(values, days) {
  const svg = (tag, attrs) => {
    const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, String(value));
    return node;
  };
  const chart = create('div', 'lua-curve');
  // The line stretches to fit. Markers live in the outer viewport so they stay circular.
  const graph = svg('svg', { 'aria-hidden': true, fill: 'currentColor' });
  const width = days ?? Math.max(1, values.length - 1);
  const x = (i) => i + (days || values.length === 1 ? 0.5 : 0);
  const y = values.map((v) => (Number.isFinite(v) ? 100 - 100 * v : null));
  const plot = svg('svg', { viewBox: `0 0 ${width} 100`, preserveAspectRatio: 'none' });
  const id = `lua-gradient-${++luaGradient}`;
  const gradient = svg('linearGradient', { id, x2: 0, y2: 100, gradientUnits: 'userSpaceOnUse' });
  gradient.append(
    svg('stop', { offset: 0, 'stop-color': 'currentColor', 'stop-opacity': 0.48 }),
    svg('stop', { offset: 1, 'stop-color': 'currentColor', 'stop-opacity': 0.03 }),
  );
  plot.append(gradient);
  graph.append(plot);
  chart.append(graph);

  // Each contiguous run gets its own monotone Hermite spline. With unit spacing,
  // the Bézier handles sit one third of the endpoint tangent away from each knot.
  const last = y.findLastIndex(Number.isFinite);
  for (let i = 0; i < y.length; i++) {
    const start = i;
    if (y[i] !== null) {
      while (Number.isFinite(y[i + 1])) i++;
    }
    if (i > start) {
      const tangent = (j) => {
        if (j === start) return y[j + 1] - y[j];
        if (j === i) return y[j] - y[j - 1];
        const left = y[j] - y[j - 1];
        const right = y[j + 1] - y[j];
        return left * right > 0 ? (2 * left * right) / (left + right) : 0;
      };
      const handle = (j, offset) => `${x(j) + offset} ${y[j] + offset * tangent(j)}`;
      let d = `M ${x(start)} ${y[start]}`;
      for (let j = start; j < i; j++) {
        d += ` C ${handle(j, 1 / 3)} ${handle(j + 1, -1 / 3)} ${x(j + 1)} ${y[j + 1]}`;
      }
      plot.append(
        svg('path', { d: `${d} V 100 H ${x(start)} Z`, fill: `url(#${id})` }),
        svg('path', {
          d,
          fill: 'none',
          stroke: 'currentColor',
          'vector-effect': 'non-scaling-stroke',
        }),
      );
    }
    if (i === last || i === start) {
      const missing = y[i] === null;
      graph.append(
        svg('circle', {
          cx: `${(x(i) / width) * 100}%`,
          cy: `${y[i] ?? 100}%`,
          r: missing ? 2 : 3,
          class: missing ? 'lua-history-missing' : i === last ? 'lua-curve-end' : 'lua-curve-point',
        }),
      );
    }
  }
  return chart;
}

function luaHistory({ title, current, unit, color, months, price, style }, tint) {
  const { year, month, days, total: monthTotal } = months.at(-1);
  // Day zero of the next month gives the last day of this 1-based month.
  const end = new Date(Date.UTC(year, month, 0));
  const count = end.getUTCDate();
  const values = days.slice(0, count);
  const readings = values.filter(Number.isFinite);
  const peak = Math.max(0, ...readings);
  const step = Math.max(10 ** Math.floor(Math.log10(peak)), 0.02);
  const ceiling = peak === 0 ? 1 : Math.ceil(peak / step) * step;
  const locale = strings.lang || 'en';
  const explicit = Number.isFinite(monthTotal) && monthTotal >= 0 && monthTotal <= 1e9;
  const hasTotal = explicit || readings.length > 0;
  const total = explicit ? monthTotal : readings.reduce((sum, value) => sum + value, 0);
  const amount = total.toLocaleString(locale, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  const prefix = !explicit && readings.length < values.length ? '≥ ' : '';
  const summary = hasTotal ? `${prefix}${amount}` : '—';

  const history = create('div', 'lua-history');
  const header = create('div', 'lua-history-header');
  const totals = create('div', 'lua-history-total');
  totals.append(create('strong', '', `${summary} ${unit}`));
  if (price && hasTotal) {
    const value = (total * price.rate).toLocaleString(locale, {
      style: 'currency',
      currency: price.currency,
    });
    totals.append(create('span', '', `${prefix}${value}`));
  }
  header.append(create('span', '', title), totals);

  const plot = create('div', 'lua-history-plot');
  plot.setAttribute('role', 'img');
  plot.setAttribute('aria-label', values.map((v, i) => `${i + 1}: ${v ?? '—'}`).join(', '));
  const fractions = values.map((v) => (v === null ? null : v / ceiling));
  const chart = style === 'curve' ? luaCurve(fractions, count) : create('div', 'lua-history-days');
  tint(chart, color);
  if (style !== 'curve') {
    for (let i = 0; i < count; i++) {
      const value = fractions[i];
      const bar = create('span');
      // Missing readings have dots, reported zeroes have ticks. Future slots stay empty.
      if (value === null) bar.className = 'lua-history-missing';
      else if (value === 0) bar.className = 'lua-history-zero';
      else if (value > 0) {
        bar.className = 'lua-history-bar';
        bar.style.height = `${value * 100}%`;
      }
      chart.append(bar);
    }
  }
  const scale = create('div', 'lua-history-scale');
  for (const value of [ceiling, ceiling / 2, 0]) {
    scale.append(create('span', '', value.toLocaleString(locale, { maximumFractionDigits: 2 })));
  }
  const dates = create('div', 'lua-history-dates');
  dates.style.gridTemplateColumns = `repeat(${count}, minmax(0, 1fr))`;
  for (let day = 1; day <= count; day++) {
    if (day !== 1 && day !== count && (day % 5 !== 0 || count - day <= 2)) continue;
    const tick = create('span', '', String(day));
    tick.style.gridColumn = String(day);
    dates.append(tick);
  }
  plot.append(chart, scale, dates);
  const date = end.toLocaleDateString(locale, { month: 'long', year: 'numeric', timeZone: 'UTC' });
  const footer = create('div', 'lua-history-month');
  const controls = create('div', 'lua-history-controls');
  const prev = create('span', months.length > 1 ? '' : 'lua-history-dim', '‹');
  const next = create('span', 'lua-history-dim', '›');
  prev.setAttribute('aria-hidden', 'true');
  next.setAttribute('aria-hidden', 'true');
  controls.append(prev, create('span', '', date), next);
  const power = create('strong', '', current);
  if (current !== '–' && state?.labels?.historyNow)
    power.append(create('small', '', state.labels.historyNow));
  footer.append(power, controls);
  history.append(header, plot, footer);
  return history;
}

function luaPreview(result) {
  const tint = (element, color) => {
    if (color?.startsWith('#')) element.style.color = color;
    else if (color) element.className += ` lua-${color}`;
  };
  const weather = {
    sun: '☀️',
    moon: '🌙',
    'partly-cloudy': '⛅',
    'partly-cloudy-night': '☁️',
    cloud: '☁️',
    rain: '🌧️',
    drizzle: '🌦️',
    snow: '🌨️',
    storm: '⛈️',
    fog: '🌫️',
  };
  const namedColors = {
    white: '#f5f5f5',
    secondary: '#f5f5f5',
    success: '#32d583',
    danger: '#f97066',
  };
  const card = create('div', 'lua-preview');
  const { name, width, height } = result.manifest;
  card.append(create('small', 'hint', `${name} · ${width} × ${height}`));
  const appendRow = (parent, row) => {
    if (row.layout) {
      const { kind, columns, widths, gap, items } = row.layout;
      const group = create('div', `lua-layout lua-${kind}`);
      const shares = widths ?? Array(columns).fill(1);
      group.style.gridTemplateColumns = shares.map((w) => `minmax(0,${w}fr)`).join(' ');
      group.style.gap = `${gap}px`;
      for (const item of items) appendRow(group, item);
      parent.append(group);
    } else if (row.divider) {
      const divider = create('hr', 'lua-divider');
      tint(divider, row.divider);
      parent.append(divider);
    } else if ('progress' in row) {
      const progress = create('progress');
      progress.value = row.progress;
      tint(progress, row.color);
      progress.style.accentColor = 'currentColor';
      parent.append(progress);
    } else if (row.button) {
      // A preview describes the TV action; it never invokes the owner's binding.
      const { label, icon, state: now, value, color, detail, action } = row.button;
      const line = create('div', now ? `lua-button lua-button-${now}` : 'lua-button');
      if (color) line.style.setProperty('--on', namedColors[color] ?? color);
      if (icon) {
        const circle = create('span', 'lua-button-icon');
        circle.setAttribute('role', 'img');
        circle.setAttribute('aria-label', icon);
        line.append(circle);
      }
      line.append(create('strong', '', label));
      const states = { on: 'stateOn', off: 'stateOff', unknown: 'stateUnknown' };
      const shown = value ?? state.labels[states[now]];
      if (shown) line.append(create('span', '', shown));
      if (detail) line.append(create('span', 'hint', detail));
      // The name of a binding, or that the script itself says what to send.
      if (action) line.append(create('code', '', action.startsWith(':') ? 'OK' : action));
      parent.append(line);
    } else if (row.image) {
      parent.append(create('div', 'lua-item-image', row.image));
    } else if (row.row) {
      const line = create('div', row.row.equal ? 'lua-columns' : 'lua-line');
      const { left, right, gap } = row.row;
      if (left) line.style.paddingInlineStart = `${left}px`;
      if (right) line.style.paddingInlineEnd = `${right}px`;
      if (gap != null) line.style.gap = `${gap}px`;
      for (const item of row.row.items) {
        if (item.band) {
          const band = create('span', item.band.highlight ? 'lua-band lua-highlight' : 'lua-band');
          tint(band, item.color);
          const { upper, lower, point } = item.band;
          const top = create('span', 'lua-upper');
          const bottom = create('span', 'lua-lower');
          top.style.height = `${upper * 100}%`;
          bottom.style.height = `${lower * 100}%`;
          band.append(top, bottom);
          if (point !== null) {
            const dot = create('span', 'lua-dot');
            dot.style.bottom = `${point * 100}%`;
            band.append(dot);
          }
          line.append(band);
          continue;
        }
        const label = item.kind === 'spacer' ? '' : item.value;
        const value = create(
          'span',
          `lua-item-${item.kind}`,
          item.kind === 'weather' ? weather[label] : label,
        );
        if (item.kind === 'weather') {
          value.setAttribute('role', 'img');
          value.setAttribute('aria-label', label);
        }
        tint(value, item.color);
        value.style.fontSize = `${Math.min(40, item.size)}px`;
        value.style.fontWeight = String(item.weight);
        value.style.opacity = String(item.opacity);
        line.append(value);
      }
      parent.append(line);
    } else if (row.history) {
      parent.append(luaHistory(row.history, tint));
    } else if (row.curve) {
      const values = row.curve.slice(0, 32);
      const chart = luaCurve(values);
      tint(chart, row.color);
      chart.setAttribute('role', 'img');
      chart.setAttribute('aria-label', values.join(', '));
      parent.append(chart);
    } else if (row.bars || row.sparkline) {
      const bars = create('div', 'lua-bars');
      tint(bars, row.color);
      for (const value of row.bars ?? row.sparkline) {
        const bar = create('span');
        bar.style.height = `${Math.max(2, value * 100)}%`;
        if (row.sparkline) bar.className = 'lua-point';
        bars.append(bar);
      }
      parent.append(bars);
    } else {
      parent.append(
        create(
          'div',
          row.headline ? 'lua-number' : row.caption ? 'hint' : '',
          row.headline ?? row.caption ?? row.text,
        ),
      );
    }
  };
  for (const row of result.rows) appendRow(card, row);
  return card;
}

function luaSettings(draft, holder, raw) {
  const { source, manifest } = draft;
  holder.replaceChildren();
  if (!manifest) return;
  const sizes = manifest.sizes ?? [];
  if (sizes.length > 1) {
    const selected = sizes.findIndex(([w, h]) => source.size?.[0] === w && source.size?.[1] === h);
    holder.append(
      choiceControl(
        state.labels.widgetSize,
        'lua-size',
        sizes.map(([w, h], i) => ({ label: `${w} × ${h}`, value: i })),
        Math.max(0, selected),
        (i) => {
          source.size = sizes[i];
        },
      ),
    );
  }
  let settings;
  try {
    settings = JSON.parse(source.settings || '{}');
  } catch {
    return;
  }
  if (!settings || typeof settings !== 'object' || Array.isArray(settings)) return;
  for (const field of manifest.settings ?? []) {
    const { key, label, type } = field;
    const value = Object.hasOwn(settings, key) ? settings[key] : field.default;
    const change = (next) => {
      settings[key] = next;
      source.settings = JSON.stringify(settings);
      raw.value = JSON.stringify(settings, null, 2);
    };
    if (type === 'boolean') holder.append(switchControl(label, value, change));
    else if (type === 'select')
      holder.append(
        choiceControl(
          label,
          `lua-${key}`,
          field.options.map((option) => ({ label: option, value: option })),
          value,
          change,
        ),
      );
    else {
      const input = create('input', type === 'color' ? 'swatch' : 'text-field');
      input.type = type;
      if (type === 'number') {
        input.min = String(field.min);
        input.max = String(field.max);
        input.step = 'any';
      }
      input.value = value;
      const row = fieldControl(label, input);
      let shown;
      if (type === 'color') {
        // The code beside the swatch, so a color can be compared with another widget's.
        const pair = create('span', 'color-control');
        shown = create('code', '', value.toUpperCase());
        pair.append(shown, input);
        row.append(pair);
        row.className = 'row inline'; // Narrow enough for one line on a phone.
      }
      input.addEventListener('input', () => {
        if (shown) shown.textContent = input.value.toUpperCase();
        change(type === 'number' ? input.valueAsNumber : input.value);
      });
      holder.append(row);
    }
  }
}

function luaBindings(key, text) {
  const entries = JSON.parse(text);
  const record = (value) => value && typeof value === 'object' && !Array.isArray(value);
  if (!record(entries) || !Object.values(entries).every(record))
    throw new Error(`${key} · JSON · {…}`);
  return entries;
}

// Readings for this month so far. The chart has nothing to draw for any other date.
function solarSample() {
  const now = new Date();
  const [year, month] = [now.getFullYear(), now.getMonth() + 1];
  const stationDataItems = Array.from({ length: now.getDate() }, (_, i) => ({
    year,
    month,
    day: i + 1,
    generationValue: [1.4, 3.2, 0.6, 2.7, 2.1][i % 5],
  }));
  const power = { generationPower: 482, lastUpdateTime: 0 };
  return JSON.stringify({ feeds: { power, days: { stationDataItems } } });
}

/** Lays JSON out when the field is left and says so when it is none. Saves it compactly. */
function jsonField(wrap, input, owner, key) {
  const error = create('small', 'field-error', state.labels.jsonInvalid);
  error.setAttribute('role', 'alert');
  const fit = () => {
    input.rows = Math.min(14, Math.max(2, input.value.split('\n').length));
  };
  const check = (format) => {
    let valid = true;
    try {
      const value = input.value.trim() ? JSON.parse(input.value) : undefined;
      if (format && value !== undefined) {
        input.value = JSON.stringify(value, null, 2);
        owner[key] = JSON.stringify(value);
      }
    } catch {
      valid = false;
    }
    // While typing, only take a complaint back. Unfinished JSON is always wrong.
    if (valid || format) {
      error.hidden = valid;
      input.setAttribute('aria-invalid', String(!valid));
    }
    fit();
  };
  input.addEventListener('change', () => check(true));
  wrap.append(error);
  check(true);
  return check;
}

function luaEditor() {
  const l = state.labels;
  const box = create('div', 'row stacked lua-editor');
  const button = (label, run, variant = '') => {
    const b = create('button', `pill-button ${variant}`, label);
    b.type = 'button';
    b.addEventListener('click', async () => {
      b.disabled = true;
      try {
        await run(b);
      } catch (error) {
        if (error instanceof PairingNeeded) startPairing(error.message);
        else message(error.message, true);
      } finally {
        b.disabled = false;
      }
    });
    return b;
  };
  const actions = create('div', 'tile-actions');
  const importFile = (target, accept) => {
    const file = create('input');
    file.type = 'file';
    file.accept = '.lua,.txt';
    file.hidden = true;
    file.addEventListener('change', async () => {
      const selected = file.files[0];
      file.value = '';
      if (!selected) return;
      if (selected.size > 32768) return message('Lua > 32 KiB', true);
      try {
        const code = await selected.text();
        if (state && file.isConnected) await accept(code);
      } catch (error) {
        if (error instanceof PairingNeeded) startPairing(error.message);
        else message(error.message, true);
      }
    });
    target.append(
      file,
      button(`${l.luaImport} .lua`, () => file.click()),
    );
  };
  if (!luaDraft) {
    const installed = state.widgets.filter((entry) => entry.lua);
    const open = async (revision, code, copy = null) => {
      const examples = await call('api/lua', { action: 'examples' });
      const saved = revision ? await call('api/lua', { action: 'read', revision }) : null;
      const source = saved?.source ?? {
        code: code ?? examples.clock,
        settings: '{}',
        url: '',
        lan: false,
      };
      if (!state) return;
      const sample = copy === 'weather_forecast' ? JSON.stringify(examples.timelineSample) : '';
      luaDraft = { revision, examples, source, sample, copy, manifest: saved?.manifest };
      render();
    };
    for (const { lua } of installed) actions.append(button(lua.name, () => open(lua.revision)));
    actions.append(button(l.addWidget, () => open(null)));
    importFile(actions, (code) => open(null, code));
    box.append(actions);
    const choices = state.widgets.filter(
      (entry) =>
        !entry.shortcut &&
        (entry.lua ||
          entry.present ||
          entry.weather ||
          entry.market ||
          entry.widget === 'greeting' ||
          entry.widget === 'weather_forecast'),
    );
    const addPicker = (entries, label, customize) => {
      if (!entries.length) return;
      const picker = create('select');
      picker.setAttribute('aria-label', label);
      picker.append(create('option', '', label));
      for (const entry of entries)
        picker.append(create('option', '', widgetTitle(entry) + (entry.lua ? ' · Lua' : '')));
      picker.addEventListener('change', async () => {
        const entry = entries[picker.selectedIndex - 1];
        if (!entry) return;
        picker.disabled = true;
        try {
          const target = entry.lua ? { revision: entry.lua.revision } : { widget: entry.widget };
          const { code } = await call('api/lua', { action: 'export', ...target });
          if (customize) await open(null, code, entry.widget);
          else downloadLua(widgetType(entry), code);
        } catch (error) {
          if (error instanceof PairingNeeded) startPairing(error.message);
          else message(error.message, true);
        } finally {
          picker.disabled = false;
          picker.selectedIndex = 0;
        }
      });
      const control = create('span', 'select-control');
      control.append(picker);
      box.append(control);
    };
    addPicker(choices, `${l.luaExport} .lua`, false);
    addPicker(
      choices.filter((entry) => !entry.lua),
      l.luaCustomize,
      true,
    );
    box.append(luaSkill(button));
    return box;
  }
  const draft = luaDraft;
  const { source, examples, revision } = draft;
  // The script names its own requests. The TV holds their server and token.
  const isConnected = () => !!draft.manifest?.connection;
  const externalFields = [];
  const externalRows = [];
  const connectionFields = ['actions', 'sample'];
  const jsonFields = ['settings', 'feeds', 'images', 'actions', 'sample'];
  const field = (label, owner, key, rows, onInput) => {
    const wrap = create('label', 'lua-field', label);
    const input = create(rows ? 'textarea' : 'input', 'text-field');
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.dir = 'ltr';
    if (rows) input.rows = rows;
    input.value = owner[key];
    wrap.append(input);
    const check = jsonFields.includes(key) ? jsonField(wrap, input, owner, key) : null;
    input.addEventListener('input', () => {
      owner[key] = input.value;
      check?.(false);
      onInput?.();
    });
    externalRows.push(wrap);
    if (key !== 'code' && key !== 'settings')
      externalFields.push([wrap, connectionFields.includes(key)]);
    box.append(wrap);
    return input;
  };
  const hint = create('p', 'hint', l.luaHint);
  box.append(hint);
  const templates = create('div', 'tile-actions');
  const replaceCode = (code, sample = draft.sample) => {
    source.code = code;
    delete source.size;
    // Keep ordinary feed configuration, but never transfer owner permissions to new code.
    delete source.inventory;
    delete source.mirror;
    delete source.actions;
    draft.actions = '';
    delete source.feeds;
    if (draft.feeds.trim()) {
      try {
        const feeds = luaBindings('feeds', draft.feeds);
        for (const feed of Object.values(feeds)) delete feed.auth;
        draft.feeds = JSON.stringify(feeds, null, 2);
      } catch {
        draft.feeds = '';
      }
    }
    draft.manifest = undefined;
    draft.sample = sample;
    if (luaDraft === draft) render();
  };
  importFile(templates, replaceCode);
  if (!revision && !draft.copy) {
    for (const [key, label, sample] of [
      ['clock', l.clock, ''],
      [
        'outlook',
        `${l.weather} · 1×1 / 2×1 / 2×2`,
        JSON.stringify({
          location: 'Prague',
          formatted: '14°C',
          forecast: {
            daily: [0, 1, 2].map((i) => ({
              time: `2026-04-0${i + 1}`,
              temperature_2m_min: 5 + i,
              temperature_2m_max: 14 + i,
              precipitation_sum: i * 0.5,
            })),
          },
        }),
      ],
      [
        'forecast',
        'Open-Meteo',
        JSON.stringify({
          daily: {
            time: ['2026-04-01', '2026-04-02', '2026-04-03'],
            temperature_2m_min: [5, 6, 7],
            temperature_2m_max: [12, 15, 16],
          },
        }),
      ],
      [
        'watchlist',
        l.stocks,
        JSON.stringify({ quotes: [{ symbol: 'ACME', price: 42, history: [0.2, 0.5, 0.3, 0.8] }] }),
      ],
      ['lights', 'lights.lua', JSON.stringify(examples.lightsSample)],
      ['media', 'media.lua', JSON.stringify(examples.mediaSample)],
      ['visitors', 'visitors.lua', JSON.stringify(examples.visitorsSample)],
      ['homeAssistant', 'home-assistant.lua', JSON.stringify(examples.homeAssistantSample)],
      ['solarman', 'solarman.lua', solarSample()],
    ]) {
      if (examples[key]) templates.append(button(label, () => replaceCode(examples[key], sample)));
    }
  }
  box.append(templates);
  const icons = create('details');
  icons.append(
    create('summary', '', 'ui.icon'),
    create('p', 'hint', examples.icons?.join(', ') ?? ''),
  );
  const help = create('details');
  help.append(
    create('summary', '', 'Lua SDK · AI'),
    luaSkill(button),
    button(l.luaCopyPrompt, async (b) => {
      if (await copyText(examples.sdk)) copiedMark(b, 'luaCopyPrompt');
      else message(strings.offline, true);
    }),
    icons,
  );
  box.append(help);
  const codeInput = field('Lua 5.4', source, 'code', 12, () => {
    // Pasting new code can change which inventory the script would receive.
    if (draft.manifest) {
      delete source.inventory;
      draft.manifest = undefined;
      showSettings();
    }
  });
  const controls = create('div', 'lua-settings');
  box.append(controls);
  const raw = field(`${l.settings} · JSON`, source, 'settings', 2, () => showSettings());
  const rawRow = externalRows.at(-1);
  const showSettings = () => {
    luaSettings(draft, controls, raw);
    // Fields cover everything the script declares. The JSON would only repeat them.
    const declared = draft.manifest?.settings?.map((setting) => setting.key) ?? [];
    let keys = [''];
    try {
      keys = Object.keys(JSON.parse(source.settings || '{}'));
    } catch {
      // Show it, so it can be corrected.
    }
    rawRow.hidden = declared.length > 0 && keys.every((key) => declared.includes(key));
    syncEndpoint();
  };
  const inspect = async () => {
    const code = source.code;
    try {
      const manifest = await call('api/lua', { action: 'inspect', code });
      if (luaDraft !== draft || code !== source.code) return;
      draft.manifest = manifest;
      if (
        source.size &&
        !manifest.sizes?.some(([w, h]) => source.size[0] === w && source.size[1] === h)
      )
        delete source.size;
      showSettings();
    } catch (error) {
      if (error instanceof PairingNeeded) startPairing(error.message);
    }
  };
  let inspection;
  codeInput.addEventListener('change', () => (inspection = inspect()));
  const url = field('JSON · GET', source, 'url', 0, () => {
    if (!source.url.trim()) {
      source.url = '';
      source.lan = false;
      delete source.mirror;
    }
    syncEndpoint();
  });
  url.placeholder = 'https://…';
  const option = (key, label) => {
    const row = create('label', 'lua-option');
    const input = create('input');
    input.type = 'checkbox';
    input.name = key;
    input.addEventListener('change', () => {
      if (input.checked || key === 'lan') source[key] = input.checked;
      else delete source[key];
      syncEndpoint();
    });
    const caption = create('span', '', label);
    row.append(input, caption);
    box.append(row);
    return { row, input, caption };
  };
  const lan = option('lan', 'LAN · HTTP(S) · IPv4');
  const mirror = option('mirror', `${l.weather} · mirror`);
  mirror.row.append(create('small', 'hint', l.luaMirrorHint));
  const inventory = option('inventory');
  const syncEndpoint = () => {
    const provider = draft.manifest?.provider;
    const connected = isConnected();
    hint.textContent = connected ? l.luaConnectionHint : l.luaHint;
    for (const [row, keep] of externalFields) row.hidden = connected && !keep;
    mirror.row.hidden = connected || (provider !== 'weather' && !source.mirror);
    inventory.row.hidden = provider !== 'apps' && provider !== 'inputs';
    if (!inventory.row.hidden) inventory.caption.textContent = `${l[provider]} · inventory`;
    url.disabled = !!source.inventory;
    lan.input.checked = source.lan;
    lan.input.disabled = !!source.mirror || !!source.inventory;
    mirror.input.checked = !!source.mirror;
    mirror.input.disabled = !source.url || source.lan;
    inventory.input.checked = !!source.inventory;
    inventory.input.disabled = !!source.url || source.lan;
  };
  const maps = [
    ['ctx.feeds · JSON · GET', 'feeds', '{"calendar":{"url":"https://…","refresh":300}}'],
    ['ui.image · JSON · GET', 'images', '{"poster":{"url":"https://…","refresh":3600}}'],
    [
      'actions · JSON',
      'actions',
      '{"turnOn":{"url":"http://192.168.1.10/on","lan":true,"method":"POST"},"open":{"app":"com.example.app"}}',
    ],
  ];
  const refreshHint = 'ctx.feeds / ui.image · refresh: 60–86400 s';
  const refresh = create('small', 'hint', refreshHint);
  box.append(refresh);
  externalFields.push([lan.row, false], [refresh, false]);
  for (const [label, key, placeholder] of maps) {
    draft[key] ??= source[key] ? JSON.stringify(source[key], null, 2) : '';
    field(label, draft, key, key === 'actions' ? 4 : 2).placeholder = placeholder;
  }
  const sample = field(l.luaSample, draft, 'sample', 3);
  sample.placeholder = '{"feeds":{"calendar":{"name_day":"…"}}}';
  showSettings();
  if (!draft.manifest && /sizes|settings|provider|connection/.test(source.code))
    inspection = inspect();

  const configuredSource = async () => {
    // A click can blur the code field and start provider inspection immediately before submit.
    const code = source.code;
    if (inspection) await inspection;
    if (luaDraft !== draft || source.code !== code) return;
    const connected = isConnected();
    const configured = { ...source };
    // Never forward bindings left in the draft by another template.
    if (connected) {
      for (const key of ['mirror', 'inventory', 'feeds', 'images']) delete configured[key];
      Object.assign(configured, { url: '', lan: false });
    }
    if (configured.mirror && !/^https:\/\/[^?#\s]+$/i.test(source.url))
      throw new Error(l.luaMirrorHint);
    for (const [, key] of maps) {
      if (connected && !connectionFields.includes(key)) continue;
      if (!draft[key].trim()) {
        delete configured[key];
        continue;
      }
      const entries = luaBindings(key, draft[key]);
      for (const { auth, refresh } of Object.values(entries)) {
        // Only a host-side credential alias belongs in a named feed binding. The owner's
        // grant decides whether it may reach a LAN address; the TV checks both.
        if (auth !== undefined) {
          const alias = /^[A-Za-z][A-Za-z0-9_]{0,31}$/;
          if (key !== 'feeds' || typeof auth !== 'string' || !alias.test(auth))
            throw new Error(`ctx.feeds · auth: ${alias.source}`);
        }
        if (
          refresh !== undefined &&
          (key === 'actions' || !Number.isInteger(refresh) || refresh < 60 || refresh > 86400)
        )
          throw new Error(refreshHint);
      }
      configured[key] = entries;
    }
    return configured;
  };
  const result = create('div');
  result.setAttribute('aria-live', 'polite');
  const close = () => {
    luaDraft = undefined;
    render();
  };
  const update = async (command) => {
    const known = new Set(state.widgets.map((entry) => entry.lua?.revision));
    const reply = await call('api/lua', command);
    if (!state || luaDraft !== draft) return;
    state.widgets = reply.widgets;
    selectedWidget = null;
    close();
    message(strings.saved);
    schedulePreview();
    // A widget with a connection shows nothing before it has one.
    const saved = reply.widgets.find((entry) => entry.lua && !known.has(entry.lua.revision));
    if (command.action === 'save' && draft.manifest?.connection && saved)
      await configureWidget(saved);
  };
  actions.append(
    button(strings.preview, async () => {
      try {
        const configured = await configuredSource();
        if (!configured) return;
        const reply = await call('api/lua', {
          action: 'preview',
          source: configured,
          sample: draft.sample,
        });
        if (luaDraft !== draft || source.code !== configured.code) return;
        draft.manifest = reply.manifest;
        showSettings();
        result.replaceChildren(luaPreview(reply));
      } catch (error) {
        if (error instanceof PairingNeeded) throw error;
        result.replaceChildren(create('pre', 'tv-remote-error', error.message));
      }
    }),
    button(l.cancel, close),
  );
  if (revision) {
    for (const [action, label] of [
      ['reset', `${l.reset} · ctx.state`],
      ['delete', l.delete],
    ]) {
      let armed = false;
      actions.append(
        button(
          label,
          (b) => {
            if (armed) return update({ action, revision });
            armed = true;
            b.textContent = `${label}?`;
          },
          'danger',
        ),
      );
    }
  }
  actions.append(
    button(
      l.save,
      async () => {
        const configured = await configuredSource();
        if (configured) await update({ action: 'save', source: configured, previous: revision });
      },
      'strong',
    ),
  );
  box.append(result, actions);
  return box;
}

/* ---------- One installed widget: its size, settings and connection ---------- */

let configuring;

async function configureWidget(entry) {
  const { revision } = entry.lua;
  const saved = await call('api/lua', { action: 'read', revision });
  if (!state) return;
  configuring = { widget: entry.widget, revision, ...saved, typed: {}, link: null };
  selectedWidget = null;
  render();
  if (saved.manifest.connection) changeConnection({ action: 'read' });
  reveal('widget-settings');
}

/** Scrolls to a group of the page and starts at its first control. */
function reveal(id) {
  const target = element(id);
  target?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  target?.querySelector('input,select,button')?.focus({ preventScroll: true });
}

/** Where a built-in widget has its settings further down the page. */
function settingsGroup(entry) {
  const kind = widgetKind(entry.widget);
  if (kind === 'greeting') return 'settings-greeting';
  if (entry.widget === 'weather' || kind === 'weather_forecast') return 'settings-weather';
  return `settings-${widgetKey(entry.widget)}`;
}

/** Every request names the widget by revision. The reply never contains what was typed. */
async function changeConnection(command) {
  const view = configuring;
  if (!view) return;
  try {
    const link = await call('api/connection', { ...command, revision: view.revision });
    if (!state || configuring !== view) return;
    const connected = link.status === 'ready' && view.link && view.link.status !== 'ready';
    if (link.status === 'ready') view.typed = {};
    view.link = link;
    if (connected) message(state.labels.connected);
    // The TV signs in on its own. Ask until it knows how that went.
    if (link.busy)
      setTimeout(() => configuring === view && changeConnection({ action: 'read' }), 1000);
  } catch (error) {
    if (error instanceof PairingNeeded) return startPairing(error.message);
    if (configuring === view) message(error.message, true);
  }
  if (configuring === view) view.card?.replaceChildren(...connectionRows(view));
}

function connectionRows(view) {
  const l = state.labels;
  const { link } = view;
  const press = (label, command, variant = '') => {
    const b = create('button', `pill-button ${variant}`, label);
    b.type = 'button';
    b.addEventListener('click', async () => {
      b.disabled = true;
      await changeConnection(command);
    });
    return b;
  };
  const text = (value, className = 'connection-note') => create('p', className, value);
  if (!link) return [text('…')];
  if (link.status === 'ready') {
    const row = create('div', 'row inline');
    const name = create('span', 'connection-state');
    name.append(title(l.connected), create('small', '', link.server));
    row.append(name, press(l.disconnect, { action: 'disconnect' }, 'danger'));
    return [row];
  }
  if (link.busy) return [text(link.note)];
  if (link.choices.length) {
    const list = create('div', 'connection-choices');
    link.choices.forEach((choice, index) =>
      list.append(press(choice, { action: 'choose', index })),
    );
    list.append(press(l.cancel, { action: 'cancel' }));
    return [text(link.note), list];
  }
  const form = create('form', 'rows connection-form');
  for (const { key, label, type } of link.fields) {
    const input = create('input', 'text-field');
    input.type = type;
    input.name = key;
    input.autocomplete = 'off';
    input.autocapitalize = 'none';
    input.spellcheck = false;
    input.dir = 'ltr';
    input.value = view.typed[key] ?? '';
    // An address the TV already knows can stay as it is.
    if (key === 'server') input.placeholder = link.server;
    input.addEventListener('input', () => (view.typed[key] = input.value));
    form.append(fieldControl(label, input));
  }
  if (link.error) {
    const error = text(link.error, 'field-error');
    error.setAttribute('role', 'alert');
    form.append(error);
  }
  const actions = create('div', 'tile-actions');
  const submit = create('button', 'pill-button strong', link.submit);
  submit.type = 'submit';
  actions.append(submit);
  // A script that changed keeps its login until someone decides on the TV or here.
  if (link.status === 'changed')
    actions.append(press(l.disconnect, { action: 'disconnect' }, 'danger'));
  form.append(actions);
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    submit.disabled = true;
    await changeConnection({ action: 'connect', fields: { ...view.typed } });
  });
  return [text(link.note), form];
}

function widgetSettings() {
  const view = configuring;
  const l = state.labels;
  const { source, manifest } = view;
  const holder = create('div', 'lua-settings');
  luaSettings(view, holder, {});
  const press = (label, run, variant = '') => {
    const b = create('button', `pill-button ${variant}`, label);
    b.type = 'button';
    b.addEventListener('click', async () => {
      b.disabled = true;
      try {
        await run();
      } catch (error) {
        if (error instanceof PairingNeeded) startPairing(error.message);
        else message(error.message, true);
      } finally {
        b.disabled = false;
      }
    });
    return b;
  };
  const actions = create('div', 'tile-actions wrap');
  if (holder.children.length)
    actions.append(
      press(
        l.save,
        async () => {
          const command = { action: 'save', source, previous: view.revision };
          const { widgets } = await call('api/lua', command);
          if (!state || configuring !== view) return;
          state.widgets = widgets;
          // Saving gives the widget a new revision. Its connection stays.
          const entry = widgets.find((item) => sameWidget(item.widget, view.widget));
          if (entry?.lua) view.revision = entry.lua.revision;
          message(strings.saved);
          schedulePreview();
        },
        'strong',
      ),
    );
  actions.append(
    press(l.luaEditScript, async () => {
      const examples = await call('api/lua', { action: 'examples' });
      if (!state) return;
      const { revision } = view;
      luaDraft = { revision, examples, source, sample: '', copy: null, manifest };
      configuring = undefined;
      render();
      reveal('widget-script');
    }),
    press(l.done, () => {
      configuring = undefined;
      render();
    }),
  );
  if (!manifest.connection) return [named('widget-settings', manifest.name, holder, actions)];
  // The connection comes first: without one the widget has nothing to show.
  view.card = create('div', 'rows');
  view.card.append(...connectionRows(view));
  const heading = `${manifest.name} · ${l.luaConnection}`;
  if (!holder.children.length) return [named('widget-settings', heading, view.card, actions)];
  return [
    named('widget-settings', heading, view.card),
    group(`${manifest.name} · ${l.settings}`, holder, actions),
  ];
}

// Below the grid: the forecast shares Weather's city, temperature unit and icons.
function forecastSize() {
  const entry = state.widgets.find((item) => item.widget === 'weather_forecast');
  if (!entry) return [];
  const label = `${state.labels.weatherForecast} · ${state.labels.widgetSize}`;
  return [
    choiceControl(
      label,
      'weather_forecast_small',
      state.choices.weather_forecast_small,
      entry.width === 2,
      (small) => changeWidgets({ action: 'weather_forecast', small }),
    ),
  ];
}

function widgetCards() {
  return state.widgets
    .filter((entry) => entry.present || entry.used)
    .filter((entry) => (entry.weather && entry.number > 1) || entry.market)
    .map((entry) => {
      const rows = entry.weather ? weatherRows(entry) : marketRows(entry);
      const card = group(widgetTitle(entry), ...rows);
      card.id = settingsGroup(entry);
      return card;
    });
}

function changeWidgets(change) {
  queue = queue.then(async () => {
    message(strings.saving, false, true);
    try {
      apply(await call('api/widgets', change));
      message(strings.saved);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
    }
  });
}

function fits(widget, column, row) {
  const item = state.widgets.find((entry) => sameWidget(entry.widget, widget));
  if (column + item.width > state.grid.columns || row + item.height > state.grid.rows) return false;
  return state.widgets
    .filter((other) => !sameWidget(other.widget, widget) && other.present)
    .every(
      (other) =>
        column >= other.column + other.width ||
        other.column >= column + item.width ||
        row >= other.row + other.height ||
        other.row >= row + item.height,
    );
}

function widgetGrid() {
  const l = state.labels;
  const { columns, rows } = state.grid;
  const wrap = create('div', 'row stacked widget-editor');
  const board = create('div', 'widget-grid');
  board.style.gridTemplateColumns = `repeat(${columns}, 1fr)`;
  board.style.gridTemplateRows = `repeat(${rows}, 1fr)`;
  const selected = state.widgets.find((entry) => sameWidget(entry.widget, selectedWidget));
  for (let cell = 0; cell < columns * rows; cell++) {
    const column = cell % columns;
    const row = Math.floor(cell / columns);
    const spot = create('button', 'grid-cell');
    spot.type = 'button';
    spot.style.gridArea = `${row + 1} / ${column + 1}`;
    const allowed = selected && fits(selected.widget, column, row);
    spot.disabled = !selected || !allowed;
    spot.classList.toggle('allowed', Boolean(allowed));
    spot.setAttribute('aria-label', `${l.widgetPosition} ${column + 1}, ${row + 1}`);
    spot.addEventListener('click', () => {
      const widget = selected.widget;
      selectedWidget = null;
      changeWidgets({ action: selected.present ? 'move' : 'add', widget, column, row });
    });
    board.append(spot);
  }
  for (const entry of state.widgets.filter((item) => item.present)) {
    const block = create('button', 'grid-widget', widgetName(entry));
    block.type = 'button';
    block.style.gridArea = `${entry.row + 1} / ${entry.column + 1} / span ${entry.height} / span ${entry.width}`;
    block.setAttribute('aria-pressed', String(sameWidget(entry.widget, selectedWidget)));
    block.addEventListener('pointerdown', (event) => dragWidget(event, entry, block, board));
    block.addEventListener('click', () => {
      if (swallowClick) return;
      selectedWidget = sameWidget(selectedWidget, entry.widget) ? null : entry.widget;
      render();
    });
    board.append(block);
  }
  const actions = create('div', 'tile-actions widget-actions');
  const tile = selected?.shortcut && state.tiles.find((item) => item.id === selected.shortcut);
  if (selected?.present && (tile || !selected.shortcut)) {
    const configure = create('button', 'pill-button strong', l.configure);
    configure.type = 'button';
    configure.addEventListener('click', async () => {
      if (tile) return editEndpoint(tile);
      if (!selected.lua) return reveal(settingsGroup(selected));
      configure.disabled = true;
      try {
        await configureWidget(selected);
      } catch (error) {
        if (error instanceof PairingNeeded) return startPairing(error.message);
        message(error.message, true);
        configure.disabled = false;
      }
    });
    actions.append(configure);
  }
  if (selected?.present) {
    const remove = create('button', 'pill-button danger', l.removeWidget);
    remove.type = 'button';
    remove.addEventListener('click', () => {
      selectedWidget = null;
      changeWidgets({ action: 'remove', widget: selected.widget });
    });
    actions.append(remove);
  }
  const available = state.widgets.filter((entry) => !entry.present);
  const canCreateEndpoint = state.tiles && state.tiles.length < state.tileLimit;
  if (available.length || canCreateEndpoint) {
    const adding = selected && !selected.present;
    const choices = [
      { label: adding ? l.cancel : l.add, value: null, disabled: !adding },
      ...available.map((entry) => ({
        label: entry.shortcut ? `${l.invokeEndpoint} · ${widgetType(entry)}` : widgetTitle(entry),
        value: entry.widget,
      })),
      ...(canCreateEndpoint ? [{ label: l.invokeEndpoint, value: 'new_endpoint' }] : []),
    ];
    const picker = selectControl(
      l.addWidget,
      'add-widget',
      choices,
      adding ? selected.widget : null,
      (widget) => {
        if (widget === 'new_endpoint') return editEndpoint();
        selectedWidget = widget;
        render();
        const editor = element('sections');
        const target =
          editor.querySelector('.grid-cell.allowed') ?? editor.querySelector('[name="add-widget"]');
        target?.focus();
      },
    );
    actions.append(picker);
  }
  const reset = create('button', 'pill-button', l.reset);
  reset.type = 'button';
  const dialog = resetDialog(reset, 'widget-reset', l.resetWidgets, l.resetWidgetsHint, () => {
    selectedWidget = null;
    changeWidgets({ action: 'reset' });
  });
  actions.append(reset);
  wrap.append(board, create('p', 'hint', selected ? l.widgetPlace : l.widgetPick), actions, dialog);
  return wrap;
}

/* ---------- Inputs ---------- */

function changeInput(input, changes) {
  const next = { ...input, ...changes };
  Object.assign(input, changes);
  if ('icon' in changes || 'mode' in changes) render();
  queue = queue.then(async () => {
    message(strings.saving, false, true);
    try {
      apply(
        await call('api/inputs', {
          id: next.id,
          name: next.name,
          mode: next.mode,
          icon: next.icon,
        }),
      );
      message(strings.saved);
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
      load();
    }
  });
}

function inputCard(input) {
  const l = state.labels;
  const card = create('div', 'row stacked input-card');
  const head = create('div', 'input-head');
  const mark = create('span', 'input-mark');
  mark.style.setProperty('--icon', `url('icon/input-${input.icon || input.auto_icon}.svg')`);
  head.append(mark, create('span', 'title', input.name || input.port));
  if (input.name) head.append(create('span', 'muted port', input.port));

  const name = create('input', 'text-field');
  name.type = 'text';
  name.maxLength = 40;
  name.autocomplete = 'off';
  name.enterKeyHint = 'done';
  name.placeholder = input.port;
  name.value = input.name;
  name.setAttribute('aria-label', l.inputName);
  name.addEventListener('change', () => changeInput(input, { name: name.value.trim() }));
  name.addEventListener('keydown', (event) => event.key === 'Enter' && name.blur());

  const modes = choiceControl(
    l.inputVisibility,
    `mode-${input.id}`,
    state.choices.input_mode,
    input.mode,
    (value) => changeInput(input, { mode: value }),
  );
  modes.classList.add('nested');
  const hint = create(
    'p',
    'hint inline-hint',
    state.choices.input_mode.find((choice) => choice.value === input.mode)?.hint ?? '',
  );

  const picker = choiceControl(
    l.inputIcon,
    `icon-${input.id}`,
    state.choices.input_icon,
    input.icon,
    (value) => changeInput(input, { icon: value }),
  );
  picker.classList.add('nested');

  card.append(head, name, modes, hint, picker);
  return card;
}

/* ---------- Content ---------- */

let contentPending = 0;

function contentStatusLabel(content) {
  const l = state.labels;
  return (
    {
      connected: l.connected,
      session_expired: l.jellyfinSessionExpired,
      not_connected: l.jellyfinNotConnected,
    }[content.status] ?? l.jellyfinNotConnected
  );
}

function contentRequest(path, body) {
  return call(`api/content/jellyfin/${path}`, body);
}

function contentIsOlder(candidate, current) {
  return (
    candidate.epoch === current.epoch &&
    typeof candidate.revision === 'number' &&
    typeof current.revision === 'number' &&
    candidate.revision < current.revision
  );
}

function contentMutation(path, bodyOrBuilder, signedOut = false) {
  const focusedKey = document.activeElement?.getAttribute?.('data-content-control');
  contentPending += 1;
  if (state) {
    for (const control of document.querySelectorAll('[data-content-control]')) {
      control.disabled = true;
    }
  }
  queue = queue.then(async () => {
    try {
      if (!state) return;
      const body = typeof bodyOrBuilder === 'function' ? bodyOrBuilder() : bodyOrBuilder;
      message(strings.saving, false, true);
      try {
        const result = await contentRequest(path, body);
        apply(result);
        message(signedOut ? state.labels.jellyfinSignedOut : strings.saved);
      } catch (error) {
        if (error instanceof PairingNeeded) return startPairing(error.message);
        if (error.status === 409 && error.result?.content) {
          if (!state.content || !contentIsOlder(error.result.content, state.content)) {
            apply(error.result);
          }
          message(state.labels.jellyfinStale, true);
          return;
        }
        message(error.message, true);
        load();
      }
    } finally {
      contentPending -= 1;
      if (state) {
        render();
        if (!contentPending && focusedKey) {
          const control = [...document.querySelectorAll('[data-content-control]')].find(
            (node) => node.getAttribute?.('data-content-control') === focusedKey,
          );
          control?.focus();
        }
      }
    }
  });
}

function changeJellyfinPlayback(appId) {
  if (!state.content) return;
  contentMutation('playback', () => ({
    appId,
    epoch: state.content.epoch,
    revision: state.content.revision,
  }));
}

function changeJellyfinHomeRows(rows) {
  if (!state.content) return;
  contentMutation('home-rows', () => ({
    ...state.content.homeRows,
    ...rows,
    epoch: state.content.epoch,
    revision: state.content.revision,
  }));
}

function signOutJellyfin() {
  if (!state.content) return;
  contentMutation('signout', {}, true);
}

function contentSection() {
  const l = state.labels;
  const content = state.content;
  if (!content) return [];
  const busy = contentPending > 0;
  const guard = (control, key) => {
    if (key && ['INPUT', 'SELECT', 'BUTTON'].includes(control.tagName)) {
      control.setAttribute('data-content-control', key);
    }
    if (busy) control.disabled = true;
    for (const child of control.children ?? []) guard(child, key);
    return control;
  };
  const connected = content.status === 'connected';
  const status = create('div', 'row inline');
  status.append(title(l.jellyfin), create('span', 'value', contentStatusLabel(content)));
  const details = [];
  if (connected) {
    if (content.serverName) {
      details.push(
        create('p', 'hint', l.jellyfinServerLine.replace('{server}', content.serverName ?? '')),
      );
    }
    if (content.accountName) {
      details.push(
        create('p', 'hint', l.jellyfinAccountLine.replace('{account}', content.accountName)),
      );
    }
  } else {
    details.push(
      create(
        'p',
        'hint content-guide',
        content.status === 'session_expired' ? l.signInOnTv : l.connectOnTv,
      ),
      create('p', 'hint', l.jellyfinConnectHint),
      create('p', 'hint', l.jellyfinTvOnly),
    );
  }
  const groups = [group(l.content, status, ...details)];
  if (!connected) return groups;

  const playback = [];
  if (content.playbackMissing)
    playback.push(
      create(
        'p',
        'hint',
        content.playbackApps?.length ? l.jellyfinChooseAnother : l.jellyfinNotInstalled,
      ),
    );
  if (content.playbackApps?.length) {
    const choices = content.playbackApps.map((app) => ({
      value: app.id,
      label: app.label,
    }));
    const installed = content.playbackApps.find((app) => app.id === content.playbackApp);
    const current = installed?.id ?? (content.playbackMissing ? '' : choices[0].value);
    if (content.playbackMissing) {
      choices.unshift({ value: '', label: l.jellyfinChooseApp, disabled: true });
    }
    playback.push(
      guard(
        choiceControl(l.jellyfinPlaybackApp, 'jellyfin-playback', choices, current, (value) =>
          changeJellyfinPlayback(value),
        ),
        'playback',
      ),
    );
    const currentApp = content.playbackApps.find((app) => app.id === current);
    if (currentApp) {
      const capability =
        currentApp.capabilityLabel ||
        (currentApp.handoff === 'item' ? l.contentDirectPlay : l.contentAppOnly);
      const chip = create(
        'span',
        `capability-chip ${currentApp.handoff === 'item' ? 'direct' : 'app-only'}`,
        capability,
      );
      const capabilityRow = create('div', 'capability-row');
      capabilityRow.append(chip);
      playback.push(capabilityRow);
    }
  } else {
    playback.push(create('p', 'hint', l.jellyfinNoCompatibleApp));
  }
  groups.push(group(l.jellyfinPlaybackApp, ...playback));

  groups.push(
    group(
      l.jellyfinHomeRows,
      guard(
        switchControl(l.jellyfinContinueWatching, content.homeRows.continueWatching, (value) =>
          changeJellyfinHomeRows({ continueWatching: value }),
        ),
        'continue-watching',
      ),
      guard(
        switchControl(l.jellyfinNextUp, content.homeRows.nextUp, (value) =>
          changeJellyfinHomeRows({ nextUp: value }),
        ),
        'next-up',
      ),
      guard(
        switchControl(l.jellyfinRecentlyAdded, content.homeRows.recentlyAdded, (value) =>
          changeJellyfinHomeRows({ recentlyAdded: value }),
        ),
        'recently-added',
      ),
    ),
  );

  const signOut = create('button', 'pill-button danger', l.jellyfinSignOut);
  signOut.type = 'button';
  signOut.setAttribute('data-content-control', 'signout');
  signOut.disabled = busy;
  signOut.addEventListener('click', () => {
    if (contentPending > 0 || !confirm(l.jellyfinSignOutConfirm)) return;
    signOutJellyfin();
  });
  groups.push(group(null, create('p', 'hint', l.jellyfinTvOnly), signOut));
  return groups;
}

function group(heading, ...rows) {
  const section = create('section', 'group');
  if (heading) section.append(create('h2', '', heading));
  const list = create('div', 'rows');
  list.append(...rows);
  section.append(list);
  return section;
}

/** A group other parts of the page can jump to. */
function named(id, heading, ...rows) {
  const section = group(heading, ...rows);
  section.id = id;
  return section;
}

// Build only the current tab. Fetching every app sheet and wallpaper up front
// can crowd out the guide and other visible assets on the TV's bounded server.
function sections() {
  const l = state.labels;
  return {
    general: () => [
      group(l.clock, choiceRow('hour_24', l.clockFormat), choiceRow('show_seconds', l.timeFormat)),
      group(null, choiceRow('language', l.language), toggleRow('ui_sounds', l.uiSounds)),
      group(
        l.appDrawer,
        choiceRow('app_drawer_style', l.drawerStyle),
        choiceRow('app_sorting', l.appSorting),
        toggleRow('show_drawer_app_names', l.showAppNames),
        toggleRow('smooth_drawer_fade', l.smoothDrawerFade),
      ),
      group(
        l.appSwitcher,
        choiceRow('switcher_style', l.switcherAnimation),
        toggleRow('switcher_clock', l.switcherClock),
      ),
      group(null, toggleRow('reduced_motion', l.reducedMotion)),
    ],
    controlCenter: controlCenterSection,
    apps: appsSection,
    ...(state.inputs.length
      ? { inputs: () => state.inputs.map(inputCard).map((card) => group(null, card)) }
      : {}),
    content: contentSection,
    background: () => [group(null, wallpapers()), group(null, gradientRow(), rotationRow())],
    widgets: () => [
      group(l.widgetPosition, widgetGrid()),
      ...(editingTile ? [group(l.invokeEndpoint, tileEditor())] : []),
      ...(configuring ? widgetSettings() : []),
      named('widget-script', l.luaWidgets, luaEditor()),
      named(
        'settings-greeting',
        l.greeting,
        textRow('greeting_name', l.greetingName),
        toggleRow('show_date', l.date),
        choiceRow('date_format', l.dateFormat),
      ),
      named(
        'settings-weather',
        l.weather,
        ...locationRows(),
        choiceRow('temperature_unit', l.temperature),
        choiceRow('weather_style', l.weatherStyle),
        choiceRow('weather_small', l.widgetSize),
        ...forecastSize(),
        toggleRow('weather_show_location', l.weatherShowLocation),
        toggleRow('weather_show_icon', l.weatherShowIcon),
        ...(state.settings.weather_show_icon
          ? [choiceRow('weather_icons', l.weatherIconStyle)]
          : []),
      ),
      ...widgetCards(),
    ],
    remote: () => [buttonMapperSection()],
    system: systemSection,
  };
}

// Desktop sidebar and mobile select share one category and the same persistence.
function selectCategory(key, focusSidebar = false) {
  if (!state || !Object.hasOwn(sections(), key)) return;
  tab = key;
  try {
    localStorage.setItem('luma-tab', key);
  } catch {
    // Category persistence is optional in private windows.
  }
  render();
  if (focusSidebar) element('tabs').querySelector('[aria-current="page"]')?.focus();
}

element('category-select').addEventListener('change', (event) =>
  selectCategory(event.target.value),
);

function renderCategories(all) {
  const l = state.labels;
  const tabs = element('tabs');
  tabs.setAttribute('aria-label', l.settings);
  element('category-label').textContent = l.settings;
  const categories = Object.keys(all);
  tabs.replaceChildren(
    ...categories.map((key) => {
      const button = create('button', '', l[key]);
      button.type = 'button';
      button.setAttribute('aria-current', key === tab ? 'page' : 'false');
      button.addEventListener('click', () => selectCategory(key, true));
      return button;
    }),
  );
  element('category-select').replaceChildren(
    ...categories.map((key) => {
      const option = create('option', '', l[key]);
      option.value = key;
      option.selected = key === tab;
      return option;
    }),
  );
}

function render() {
  cancelStockSearch?.();
  if (showMapperPrompt()) return;
  const all = sections();
  if (!Object.hasOwn(all, tab)) tab = 'general';
  renderCategories(all);
  const rows = all[tab]();
  if (!homeGuideDismissed || tab === 'system') {
    const guide = homeScreenGuide();
    if (guide && homeGuideDismissed) rows.push(guide);
    else if (guide) rows.splice(tab === 'system' ? 2 : 0, 0, guide);
  }
  const replayFocused = document.activeElement?.id === 'whats-new-open';
  element('sections').replaceChildren(...rows);
  if (replayFocused) element('whats-new-open')?.focus({ preventScroll: true });
  element('device').textContent = strings.pairedAs.replace('{device}', state.device);
  element('forget').textContent = strings.unpair;
  element('pairing-info-open').setAttribute('aria-label', state.labels.webAccess);
  element('pairing-info-open').title = state.labels.webAccess;
  element('pairing-info-title').textContent = state.labels.webAccess;
  element('pairing-info-hint').textContent = state.labels.webAccessToggleHint;
  element('pairing-info-close').textContent = state.labels.done;
  showRemote();
  document.documentElement.lang = strings.lang || 'en';
  document.documentElement.dir = strings.lang === 'he' ? 'rtl' : 'ltr';
}

function show(view) {
  element('view-toggle').hidden = view !== 'app';
  element('pairing-info-open').hidden = view !== 'app';
  if (view !== 'app') {
    if (element('pairing-info').open) element('pairing-info').close();
    const replay = element('whats-new-dialog');
    if (replay?.open) replay.close();
    closeRemoteDialogs();
    closeInputs();
  }
  element('pair').hidden = view !== 'pair';
  element('app').hidden = view !== 'app';
}

function apply(result) {
  const previousRevision = state?.system?.button_mapper?.revision;
  const firstInputs = !state?.inputs?.length && result.inputs?.length;
  state = result;
  strings = result.strings;
  const focused = document.activeElement;
  // Rebuilding while someone types would drop their cursor.
  if (
    focused?.classList.contains('text-field') &&
    (!['mapper-field', 'mapper-search'].includes(focused.name) ||
      previousRevision === result.system?.button_mapper?.revision)
  ) {
    // The first successful listing stops polling, even if the field never changes.
    if (firstInputs) {
      renderCategories(sections());
      showInputs();
    }
    return;
  }
  // Nor may it pull the piece out from under a finger mid-drag; the drop renders.
  if (dragging) return;
  render();
  show('app');
}

function change(key, value) {
  changeMany({ [key]: value });
}

function changeMany(values) {
  const key = Object.keys(values)[0];
  const next = { ...state.settings, ...values };
  state.settings = next;
  if (key === 'background' || key === 'weather_show_icon') render();
  // Changes go out one at a time, in order, so the TV ends on the last one.
  queue = queue.then(async () => {
    if (!state) return;
    message(strings.saving, false, true);
    try {
      const explicit = [
        'tv_remote',
        'web_access',
        'guest_wifi',
        'hour_24',
        'show_whats_new',
        'update_notifications',
        'switcher_style',
        'switcher_clock',
      ].includes(key);
      const route = explicit ? `api/settings?change=${key}` : 'api/settings';
      const result = await call(route, next);
      if (key === 'web_access' && !result.settings.web_access) {
        startPairing();
        element('pair-form').hidden = true;
        element('pair-title').textContent = result.labels.webAccessToggle;
        element('pair-intro').textContent = result.labels.webAccessDisabled;
        message('');
        return;
      }
      apply(result);
      message(key === 'text_rendering' ? strings.restart : strings.saved);
      schedulePreview();
    } catch (error) {
      if (error instanceof PairingNeeded) return startPairing(error.message);
      message(error.message, true);
      load();
    }
  });
}

/* ---------- Pairing ---------- */

function startPairing(note = '') {
  luaDraft = undefined;
  configuring = undefined;
  cancelStockSearch?.();
  const mapperField = element('mapper-field');
  if (mapperField) mapperField.value = '';
  state = undefined;
  powerArmed = false;
  tvReading = null;
  sleepLeft = null;
  clearTimeout(volumeTimer);
  element('tv-text-field').value = '';
  previewChoice = undefined;
  previewEnabled = wideRemote.matches;
  stopPreview();
  element('pair-title').textContent = strings.pairTitle;
  element('pair-intro').textContent = strings.pairIntro;
  element('pair-button').textContent = strings.pair;
  element('pair-form').hidden = false;
  show('pair');
  if (note) message(note, true);
  element('pin').focus();
}

async function pair(pin) {
  element('pair-button').disabled = true;
  message(strings.pairing, false, true);
  try {
    await call('api/pair', { pin, name: deviceName() });
    message('');
    await load();
  } catch (error) {
    startPairing(error.message);
  } finally {
    element('pair-button').disabled = false;
  }
}

async function load() {
  try {
    apply(await call('api/settings'));
    refreshPreview();
  } catch (error) {
    if (error instanceof PairingNeeded) {
      startPairing();
      return;
    }
    message(error.message, true);
  }
}

element('reconnect').addEventListener('click', async () => {
  const button = element('reconnect');
  if (button.disabled) return;
  button.disabled = true;
  try {
    await load();
  } finally {
    button.disabled = false;
  }
});

element('pair-form').addEventListener('submit', (event) => {
  event.preventDefault();
  pair(element('pin').value);
});

element('pairing-info-open').addEventListener('click', () => {
  if (!state) return;
  element('pairing-info-error').hidden = true;
  element('pairing-info').showModal();
});

element('pairing-info-close').addEventListener('click', () => element('pairing-info').close());

element('forget').addEventListener('click', async () => {
  const button = element('forget');
  if (button.disabled) return;
  button.disabled = true;
  element('pairing-info-error').hidden = true;
  try {
    await call('api/forget', {});
    startPairing();
    message(strings.unpaired);
  } catch (error) {
    element('pairing-info-error').textContent = error.message;
    element('pairing-info-error').hidden = false;
    message(error.message, true);
  } finally {
    button.disabled = false;
  }
});

// Settings changed with the remote show up when the page comes back into view.
document.addEventListener('visibilitychange', () => {
  if (document.visibilityState === 'visible' && state) load();
  else if (!nativePip?.active) stopPreview();
});
window.addEventListener('pagehide', stopPreview);
window.addEventListener('pagehide', () => cancelStockSearch?.());

async function start() {
  try {
    strings = await call('api/strings');
  } catch (error) {
    message(error.message, true);
  }
  const pin = new URLSearchParams(location.hash.slice(1)).get('pin');
  // Keep the PIN out of bookmarks and history: the saved address is the plain page.
  if (location.hash) history.replaceState(null, '', location.pathname);
  if (!pin) return load();
  element('pin').value = pin;
  // An already paired device just opens its settings.
  try {
    apply(await call('api/settings'));
    refreshPreview();
  } catch (error) {
    if (error instanceof PairingNeeded) pair(pin);
    else message(error.message, true);
  }
}

start();
