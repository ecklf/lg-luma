import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import http from 'node:http';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import sharp from 'sharp';

// Native offscreen visual-regression capture. Deterministic loopback Jellyfin
// fixture + colorful synthetic 16:9 artwork, no real TV or external network.

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, '.build');
const assets = path.join(out, 'assets');
const baselines = path.join(root, 'tests/visual-baselines');
const actualFailures = path.join(out, 'visual-actual');
const diffDir = path.join(out, 'visual-diffs');
const binary = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/luma');
const FIXED_TIME = '2026-10-21T20:41:00+02:00';

const cli = process.argv.slice(2);
const skipBuild = cli.includes('--skip-build');
const update = cli.includes('--update') || process.env.UPDATE_VISUALS === '1';
const onlyArg = cli.find((argument) => argument.startsWith('--only='))?.slice('--only='.length);

// Per-pixel tolerance and aggregate limits tolerate tiny software-GL/AA drift
// while catching layout, color, artwork and overlay regressions.
const PIXEL_TOLERANCE = 12;
const STRONG_TOLERANCE = 48;
const MAX_CHANGED_RATIO = 0.004;
const MAX_STRONG_RATIO = 0.0005;
const MAX_MEAN_ABS_DIFF = 0.6;

const pausedSeconds = (started) => Math.round((performance.now() - started) / 10) / 100;

function runSync(command, args, timeout = 300000) {
  console.log(`Visual: ${command} ${args.join(' ')}`);
  const result = spawnSync(command, args, {
    cwd: root,
    stdio: 'inherit',
    timeout,
    env: process.env,
  });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${command} ${args.join(' ')} failed`);
}

async function ensureAssets() {
  const required = ['font-metrics.json', 'vector-artwork.json', 'wallpapers/midnight.jpg'];
  try {
    await Promise.all(required.map((file) => fs.access(path.join(assets, file))));
  } catch {
    console.log('Visual: missing .build/assets, generating with pnpm assets');
    runSync('pnpm', ['assets']);
  }
}

// --- Deterministic synthetic 16:9 artwork for real Jellyfin artwork decode/cache ---

function hashString(value) {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index++) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

const artworkCache = new Map();

async function artworkPng(itemId, kind) {
  const key = `${itemId}:${kind}`;
  if (artworkCache.has(key)) return artworkCache.get(key);
  const [width, height] =
    kind === 'Primary' ? [240, 360] : kind === 'Backdrop' ? [960, 540] : [240, 135];
  const hash = hashString(key);
  const hue = hash % 360;
  const hue2 = (hue + 65 + ((hash >>> 7) % 90)) % 360;
  const hue3 = (hue + 185 + ((hash >>> 15) % 70)) % 360;
  const cx = 20 + ((hash >>> 5) % 60);
  const cy = 18 + ((hash >>> 11) % 50);
  const radius = 18 + ((hash >>> 19) % 22);
  const wave = 62 + ((hash >>> 23) % 16);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">
  <defs>
    <linearGradient id="sky" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="hsl(${hue}, 74%, 48%)"/>
      <stop offset="1" stop-color="hsl(${hue2}, 68%, 28%)"/>
    </linearGradient>
    <radialGradient id="glow" cx="${cx}%" cy="${cy}%" r="58%">
      <stop offset="0" stop-color="hsl(${hue3}, 90%, 72%)" stop-opacity=".95"/>
      <stop offset="1" stop-color="hsl(${hue3}, 90%, 60%)" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect width="${width}" height="${height}" fill="url(#sky)"/>
  <rect width="${width}" height="${height}" fill="url(#glow)"/>
  <circle cx="${(width * cx) / 100}" cy="${(height * cy) / 100}" r="${(Math.min(width, height) * radius) / 100}" fill="hsl(${hue3}, 86%, 63%)" fill-opacity=".88"/>
  <circle cx="${(width * (100 - cy)) / 100}" cy="${(height * (100 - cx)) / 100}" r="${(Math.min(width, height) * (radius * 0.55)) / 100}" fill="hsl(${hue2}, 78%, 72%)" fill-opacity=".6"/>
  <path d="M0 ${(height * wave) / 100} Q ${width * 0.25} ${(height * (wave - 13)) / 100} ${width * 0.5} ${(height * wave) / 100} T ${width} ${(height * (wave - 4)) / 100} V ${height} H 0 Z" fill="hsl(${(hue + 210) % 360}, 64%, 19%)" fill-opacity=".86"/>
  <path d="M0 ${(height * (wave + 10)) / 100} Q ${width * 0.3} ${(height * (wave + 2)) / 100} ${width * 0.55} ${(height * (wave + 11)) / 100} T ${width} ${(height * (wave + 7)) / 100} V ${height} H 0 Z" fill="hsl(${hue}, 66%, 14%)" fill-opacity=".7"/>
  <rect x="${width * 0.08}" y="${height * 0.1}" width="${width * 0.3}" height="${height * 0.08}" rx="${height * 0.04}" fill="hsl(${hue3}, 92%, 86%)" fill-opacity=".72"/>
  <rect x="${width * 0.62}" y="${height * 0.14}" width="${width * 0.26}" height="${height * 0.055}" rx="${height * 0.027}" fill="hsl(${(hue + 310) % 360}, 84%, 76%)" fill-opacity=".62"/>
</svg>`;
  const image = await sharp(Buffer.from(svg)).jpeg({ quality: 86 }).toBuffer();
  artworkCache.set(key, image);
  return image;
}

// --- Minimal in-process loopback Jellyfin fixture (never contacts LAN/external) ---

const TICKS_PER_MINUTE = 60 * 10_000_000;
const RUNTIME_TICKS = 26 * TICKS_PER_MINUTE;

function episode(id, series, season, number, name, overview, positionTicks = 0) {
  return {
    Id: id,
    Name: name,
    Type: 'Episode',
    SeriesName: series,
    SeriesId: `series-${series.toLowerCase().replaceAll(/[^a-z0-9]+/g, '-')}`,
    ParentIndexNumber: season,
    IndexNumber: number,
    RunTimeTicks: RUNTIME_TICKS,
    Overview: overview,
    ProductionYear: 2024,
    OfficialRating: 'TV-14',
    Genres: ['Drama', 'Mystery'],
    ImageTags: { Primary: 'primary', Backdrop: 'backdrop', Thumb: 'thumb' },
    BackdropImageTags: ['backdrop'],
    UserData: { PlaybackPositionTicks: positionTicks },
  };
}

function movie(id, name, overview) {
  return {
    Id: id,
    Name: name,
    Type: 'Movie',
    RunTimeTicks: 102 * TICKS_PER_MINUTE,
    Overview: overview,
    ProductionYear: 2025,
    OfficialRating: 'PG-13',
    Genres: ['Adventure', 'Science Fiction'],
    ImageTags: { Primary: 'primary', Backdrop: 'backdrop', Thumb: 'thumb' },
    BackdropImageTags: ['backdrop'],
    UserData: { PlaybackPositionTicks: 0 },
  };
}

const resumeItems = [
  episode(
    'jellyfin-episode-1',
    'Signal Garden',
    2,
    7,
    'The Storm',
    'A cautious gardener follows a midnight transmission into the old observatory.',
    Math.round(0.52 * RUNTIME_TICKS),
  ),
  episode(
    'jellyfin-episode-2',
    'Copper Coast',
    1,
    3,
    'Low Tide',
    'A salvage crew finds a brass compass that points somewhere it should not.',
    Math.round(0.31 * RUNTIME_TICKS),
  ),
  episode(
    'jellyfin-episode-3',
    'Night Archive',
    3,
    1,
    'Index Zero',
    'The archive answers a question nobody remembers asking.',
    Math.round(0.74 * RUNTIME_TICKS),
  ),
  episode(
    'jellyfin-episode-4',
    'Orbit Kitchen',
    1,
    8,
    'Last Service',
    'Dinner service continues while the station drifts past the terminator.',
    Math.round(0.18 * RUNTIME_TICKS),
  ),
];

const nextUpItems = [
  episode(
    'jellyfin-next-1',
    'Signal Garden',
    2,
    8,
    'Next Signal',
    'The next episode arrives while the observatory lights flicker back on.',
  ),
  episode(
    'jellyfin-next-2',
    'Copper Coast',
    1,
    4,
    'Breakwater',
    'The crew charts a route home before the storm closes the harbor.',
  ),
];

const recentItems = [
  movie(
    'jellyfin-recent-1',
    'Glass Harbor',
    'A lighthouse keeper maps a harbor that only appears after rain.',
  ),
  movie(
    'jellyfin-recent-2',
    'Paper Moons',
    'Two astronomers trade letters across a slow-moving eclipse.',
  ),
];

let libraryHits = { resume: 0, nextUp: 0, recent: 0, images: 0, thumb: 0, backdrop: 0 };
const unexpectedRequests = new Set();

function resetLibraryHits() {
  libraryHits = { resume: 0, nextUp: 0, recent: 0, images: 0, thumb: 0, backdrop: 0 };
  unexpectedRequests.clear();
}

function createJellyfinServer() {
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, 'http://127.0.0.1');
    const sendJson = (value, status = 200) => {
      response.writeHead(status, { 'Content-Type': 'application/json' });
      response.end(JSON.stringify(value));
    };
    const page = (items) => {
      const start = Number(url.searchParams.get('StartIndex') ?? 0);
      const limit = Number(url.searchParams.get('Limit') ?? 12);
      sendJson({ Items: items.slice(start, start + limit), TotalRecordCount: items.length });
    };
    if (request.method === 'GET' && url.pathname === '/System/Info/Public') {
      return sendJson({
        ProductName: 'Jellyfin Server',
        Id: 'visual-srv',
        ServerName: 'Visual Jellyfin',
        Version: '10.9.0',
      });
    }
    if (request.method === 'GET' && url.pathname === '/QuickConnect/Enabled') {
      return sendJson(true);
    }
    if (request.method === 'GET' && url.pathname === '/Users/Me') {
      return sendJson({ Id: 'visual-account', Name: 'Visual Account', ServerId: 'visual-srv' });
    }
    if (
      request.method === 'GET' &&
      (/^\/Users\/[^/]+\/Items\/Resume$/.test(url.pathname) ||
        url.pathname === '/Users/Me/Items/Resume')
    ) {
      libraryHits.resume += 1;
      return page(resumeItems);
    }
    if (request.method === 'GET' && url.pathname === '/Shows/NextUp') {
      libraryHits.nextUp += 1;
      return page(nextUpItems);
    }
    if (request.method === 'GET' && url.pathname === '/Items') {
      libraryHits.recent += 1;
      return page(recentItems);
    }
    const imageMatch = url.pathname.match(
      /^\/Items\/([^/]+)\/Images\/(Thumb|Backdrop|Primary)(?:\/|$)/,
    );
    if (request.method === 'GET' && imageMatch) {
      libraryHits.images += 1;
      if (imageMatch[2] === 'Thumb') libraryHits.thumb += 1;
      if (imageMatch[2] === 'Backdrop') libraryHits.backdrop += 1;
      let itemId;
      try {
        itemId = decodeURIComponent(imageMatch[1]);
      } catch {
        itemId = imageMatch[1];
      }
      artworkPng(itemId, imageMatch[2])
        .then((body) => {
          response.writeHead(200, { 'Content-Type': 'image/jpeg' });
          response.end(body);
        })
        .catch((error) => {
          response.writeHead(500, { 'Content-Type': 'text/plain' });
          response.end(String(error));
        });
      return;
    }
    unexpectedRequests.add(`${request.method} ${url.pathname}`);
    sendJson({}, 404);
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const origin = `http://127.0.0.1:${server.address().port}`;
      resolve({ server, origin });
    });
  });
}

// --- Native capture scenarios ---

const CONNECTED_PREFERENCES = {
  language: 'en',
  background: 'midnight',
  show_weather: false,
  reduced_motion: true,
  show_greeting: true,
  show_date: true,
  jellyfin_server_url: 'http://jellyfin.local',
  jellyfin_server_name: 'Visual Jellyfin',
  jellyfin_account_id: 'visual-account',
  jellyfin_account_name: 'Visual Account',
  jellyfin_signed_out: false,
};

const TWO_PLAYBACK_APPS = 'org.litefin.app,com.ocenfin.app';
const EIGHT_PLAYBACK_APPS = [
  'org.litefin.app',
  'com.breezyfin.app',
  'org.jellyfin.webos',
  'nl.timsas.jellyfin.multiuser',
  'org.moonfin.webos',
  'com.sostk.nativejelly',
  'com.ocenfin.app',
  'app.pelagica.pelagica',
].join(',');

const CHILD_ENV_OVERRIDES = [
  'LUMA_GLASS',
  'LUMA_GLES',
  'LUMA_MSAA',
  'LUMA_FONT_SIZE_SNAP',
  'LUMA_PARTIAL',
  'LUMA_EMBOLDEN',
  'LUMA_GLASS_PRECOMPUTED',
  'LUMA_PAINT_SHADERS',
  'LUMA_VAO',
  'LUMA_INDEXED',
  'LUMA_SHADOW_TEXTURES',
  'LUMA_IDLE_PREPARE',
];

const scenarios = [
  {
    name: 'home-content-peek',
    script: 'home,await-jellyfin',
    frames: 360,
    preferences: { ...CONNECTED_PREFERENCES, app_drawer_style: 'tvos' },
    assert({ state, hits, render }) {
      assert.equal(render.capture.glass_backdrop_sampling, true);
      assert.equal(state.page, 'Home');
      assert.equal(state.modal, false);
      assert.deepEqual(state.focus, { App: 'netflix' });
      assert.equal(state.preferences.app_drawer_style, 'tvos');
      assert.equal(state.content_library_active, true);
      assert.deepEqual(state.content_row_loading, [false, false, false]);
      assert.deepEqual(state.content_row_errors, [null, null, null]);
      assert.ok(state.content_row_counts[0] >= 4, 'Continue Watching row is ready');
      assert.ok(state.content_row_counts[1] >= 2, 'Next Up row is ready');
      assert.ok(state.content_row_counts[2] >= 2, 'Recently Added row is ready');
      assert.equal(state.content_detail, null);
      assert.ok(state.ui_text.some((line) => line.startsWith('Good evening')));
      assert.ok(state.ui_text.includes('WEDNESDAY, OCTOBER 21'));
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
      assert.ok(hits.thumb > 0, 'Home peek should request 16:9 Thumb artwork');
    },
    async checkScreenshot(screenshot) {
      const peek = await regionMetrics(screenshot, 0, 1036, 1920, 44);
      assert.ok(peek.lumaStdDev > 25, 'tvOS Home must show the content-row thumbnail peek');
      assert.ok(peek.chroma > 15, 'content peek must show colorful thumbnail artwork');
      for (const left of [120, 480, 840, 1200]) {
        const card = await regionMetrics(screenshot, left, 1056, 160, 20);
        assert.ok(card.chroma > 20, `content peek thumbnail at x=${left} must be loaded`);
        assert.ok(card.lumaStdDev > 6, `content peek thumbnail at x=${left} must be decoded`);
      }
    },
  },
  {
    name: 'drawer-rows',
    script: 'home,await-jellyfin,down',
    frames: 650,
    preferences: { ...CONNECTED_PREFERENCES, app_drawer_style: 'tvos' },
    assert({ state, hits, render }) {
      assert.equal(render.capture.glass_backdrop_sampling, true);
      assert.equal(state.page, 'Apps');
      assert.equal(state.modal, false);
      assert.deepEqual(state.focus, { HomeRowItem: [0, 'jellyfin-episode-1'] });
      assert.equal(state.preferences.app_drawer_style, 'tvos');
      assert.equal(state.content_library_active, true);
      assert.deepEqual(state.content_row_loading, [false, false, false]);
      assert.ok(state.content_row_counts[0] >= 4);
      assert.ok(state.content_row_counts[1] >= 2);
      assert.ok(state.content_row_counts[2] >= 2);
      assert.ok(state.ui_text.includes('Jellyfin · Continue Watching'));
      assert.ok(state.ui_text.includes('Next Up'));
      assert.ok(state.ui_text.includes('Recently Added'));
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
      assert.ok(hits.thumb > 0, 'Drawer rows should request 16:9 Thumb artwork');
    },
    async checkScreenshot(screenshot) {
      for (const left of [130, 490, 850, 1210]) {
        const card = await regionMetrics(screenshot, left, 430, 180, 100);
        assert.ok(card.chroma > 35, `Continue Watching thumbnail at x=${left} must be loaded`);
        assert.ok(card.lumaStdDev > 8, `Continue Watching thumbnail at x=${left} must be decoded`);
      }
      for (const left of [130, 490]) {
        const card = await regionMetrics(screenshot, left, 780, 180, 100);
        assert.ok(card.chroma > 35, `Next Up thumbnail at x=${left} must be loaded`);
        assert.ok(card.lumaStdDev > 8, `Next Up thumbnail at x=${left} must be decoded`);
      }
      const preview = await regionMetrics(screenshot, 1450, 350, 350, 150);
      assert.ok(preview.chroma > 28, 'focused Jellyfin row backdrop preview must be loaded');
    },
  },
  {
    name: 'drawer-apps-grid',
    script: 'home,await-jellyfin,down,down,down,down',
    frames: 650,
    preferences: { ...CONNECTED_PREFERENCES, app_drawer_style: 'tvos' },
    assert({ state, hits, render }) {
      assert.equal(render.capture.glass_backdrop_sampling, true);
      assert.equal(state.page, 'Apps');
      assert.equal(state.modal, false);
      assert.deepEqual(state.focus, { App: 'com.theadelab.amclient-lg' });
      assert.equal(state.apps[0], 'com.theadelab.amclient-lg');
      assert.equal(state.preferences.app_drawer_style, 'tvos');
      assert.equal(state.content_library_active, true);
      assert.deepEqual(state.content_row_loading, [false, false, false]);
      assert.ok(state.content_row_counts[0] >= 4);
      assert.ok(state.content_row_counts[1] >= 2);
      assert.ok(state.content_row_counts[2] >= 2);
      assert.ok(state.scroll > 0, 'drawer must scroll past the Jellyfin rows');
      assert.ok(state.apps_grid_top > 1300, 'app grid must sit below the Jellyfin rows');
      const gridY = state.apps_grid_top - state.scroll;
      assert.ok(gridY > 850 && gridY < 1000, `focused app row must be visible (y=${gridY})`);
      assert.ok(state.ui_text.includes('Jellyfin · Continue Watching'));
      assert.ok(state.ui_text.includes('Next Up'));
      assert.ok(state.ui_text.includes('Recently Added'));
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
      assert.ok(hits.thumb > 0, 'Drawer rows should request 16:9 Thumb artwork');
    },
    async checkScreenshot(screenshot) {
      for (const left of [130, 490]) {
        const card = await regionMetrics(screenshot, left, 615, 180, 140);
        assert.ok(
          card.chroma > 35,
          `Recently Added thumbnail at x=${left} must stay above the grid`,
        );
        assert.ok(card.lumaStdDev > 12, `Recently Added thumbnail at x=${left} must be decoded`);
      }
      const appCards = [
        { left: 104, chroma: 20, stdDev: 30 },
        { left: 400, chroma: 0, stdDev: 50 },
        { left: 696, chroma: 18, stdDev: 20 },
        { left: 992, chroma: 15, stdDev: 50 },
        { left: 1288, chroma: 8, stdDev: 25 },
        { left: 1584, chroma: 25, stdDev: 20 },
      ];
      for (const { left, chroma, stdDev } of appCards) {
        const card = await regionMetrics(screenshot, left, 920, 230, 110);
        assert.ok(card.lumaStdDev > stdDev, `app-grid logo at x=${left} must be rendered`);
        if (chroma) {
          assert.ok(card.chroma > chroma, `app-grid surface at x=${left} must show artwork`);
        }
      }
    },
  },
  {
    name: 'details-open-with',
    script: 'home,await-jellyfin,down,enter',
    frames: 650,
    preferences: { ...CONNECTED_PREFERENCES },
    env: { LUMA_TEST_INSTALLED_APPS: TWO_PLAYBACK_APPS },
    assert({ state, hits, render }) {
      assert.equal(
        render.capture.glass_backdrop_sampling,
        true,
        'details backdrop glass must be ready',
      );
      assert.equal(state.modal, true);
      assert.deepEqual(state.content_detail, { row: 0, item_id: 'jellyfin-episode-1' });
      assert.deepEqual(state.focus, { ContentApp: 'org.litefin.app' });
      assert.equal(state.preferences.jellyfin_playback_app, '');
      assert.deepEqual(state.inventory.map((app) => app.id).sort(), [
        'com.ocenfin.app',
        'org.litefin.app',
      ]);
      for (const label of [
        'Open with',
        'Litefin',
        'OcenFin',
        'Direct play',
        'App only',
        'Opens selected item',
        'Opens app only (no item handoff)',
        'Close',
      ]) {
        assert.ok(state.ui_text.includes(label), `details should show ${label}`);
      }
      assert.ok(!state.ui_text.includes('Open app only?'));
      assert.ok(!state.ui_text.includes('Cancel'));
      assert.ok(!state.ui_text.includes('Preferred'));
      assert.equal(state.ui_text.filter((label) => label === 'Direct play').length, 1);
      assert.equal(state.ui_text.filter((label) => label === 'App only').length, 1);
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
      assert.ok(hits.backdrop > 0, 'Details should request the item backdrop');
    },
    async checkScreenshot(screenshot) {
      const backdrop = await regionMetrics(screenshot, 250, 120, 600, 360);
      assert.ok(backdrop.chroma > 18, 'details backdrop artwork must be loaded');
      assert.ok(backdrop.lumaStdDev > 12, 'details backdrop must not be the fallback gradient');
      const focused = await regionMetrics(screenshot, 1300, 340, 300, 8);
      assert.ok(focused.mean > 200, 'first focused chooser row must be light');
      const unfocused = await regionMetrics(screenshot, 1300, 430, 300, 8);
      assert.ok(unfocused.mean < 70, 'second unfocused chooser row must be dark');
    },
  },
  {
    name: 'details-focused-row',
    script: 'home,await-jellyfin,down,enter,down',
    frames: 650,
    preferences: { ...CONNECTED_PREFERENCES },
    env: { LUMA_TEST_INSTALLED_APPS: TWO_PLAYBACK_APPS },
    assert({ state, hits, render }) {
      assert.equal(
        render.capture.glass_backdrop_sampling,
        true,
        'details backdrop glass must be ready',
      );
      assert.equal(state.modal, true);
      assert.deepEqual(state.content_detail, { row: 0, item_id: 'jellyfin-episode-1' });
      assert.deepEqual(state.focus, { ContentApp: 'com.ocenfin.app' });
      assert.equal(state.preferences.jellyfin_playback_app, '');
      for (const label of [
        'Open with',
        'Litefin',
        'OcenFin',
        'Direct play',
        'App only',
        'Opens app only (no item handoff)',
        'Close',
      ]) {
        assert.ok(state.ui_text.includes(label), `details should show ${label}`);
      }
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
    },
    async checkScreenshot(screenshot) {
      const backdrop = await regionMetrics(screenshot, 250, 120, 600, 360);
      assert.ok(backdrop.chroma > 18, 'details backdrop artwork must be loaded');
      assert.ok(backdrop.lumaStdDev > 12, 'details backdrop must not be the fallback gradient');
      const unfocused = await regionMetrics(screenshot, 1300, 340, 300, 8);
      assert.ok(unfocused.mean < 70, 'first unfocused chooser row must be dark');
      const focused = await regionMetrics(screenshot, 1300, 430, 300, 8);
      assert.ok(focused.mean > 200, 'focused chooser row must be light');
      const content = await regionMetrics(screenshot, 1340, 420, 360, 26);
      assert.ok(content.darkRatio > 0.02, 'focused row must keep dark ink readable');
    },
  },
  {
    name: 'details-max-apps',
    script: 'home,await-jellyfin,down,enter',
    frames: 650,
    preferences: { ...CONNECTED_PREFERENCES },
    env: { LUMA_TEST_INSTALLED_APPS: EIGHT_PLAYBACK_APPS },
    assert({ state, hits, render }) {
      assert.equal(
        render.capture.glass_backdrop_sampling,
        true,
        'details backdrop glass must be ready',
      );
      assert.equal(state.modal, true);
      assert.deepEqual(state.content_detail, { row: 0, item_id: 'jellyfin-episode-1' });
      assert.deepEqual(state.focus, { ContentApp: 'org.litefin.app' });
      assert.equal(state.preferences.jellyfin_playback_app, '');
      assert.deepEqual(
        state.inventory.map((app) => app.id),
        EIGHT_PLAYBACK_APPS.split(','),
      );
      for (const label of [
        'Open with',
        'Litefin',
        'Breezyfin',
        'Jellyfin for webOS',
        'Jellyfin-Multiuser',
        'Moonfin',
        'Native Jelly',
        'OcenFin',
        'Pelagica',
        'Close',
      ]) {
        assert.ok(state.ui_text.includes(label), `eight-app chooser should show ${label}`);
      }
      assert.equal(state.ui_text.filter((label) => label === 'Direct play').length, 1);
      assert.equal(state.ui_text.filter((label) => label === 'App only').length, 7);
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
    },
    async checkScreenshot(screenshot) {
      const backdrop = await regionMetrics(screenshot, 250, 120, 600, 360);
      assert.ok(backdrop.chroma > 18, 'details backdrop artwork must be loaded');
      assert.ok(backdrop.lumaStdDev > 12, 'details backdrop must not be the fallback gradient');
      const lastRow = await regionMetrics(screenshot, 1300, 970, 300, 8);
      assert.ok(lastRow.mean < 80, 'eighth chooser row must fit inside the panel');
    },
  },
  {
    name: 'settings-content',
    script: 'settings,down,down,down,down,enter',
    frames: 220,
    preferences: { ...CONNECTED_PREFERENCES },
    env: { LUMA_TEST_INSTALLED_APPS: TWO_PLAYBACK_APPS },
    assert({ state, render }) {
      assert.equal(render.capture.glass_backdrop_sampling, true);
      assert.equal(state.page, 'Settings');
      assert.equal(state.focus, 'ContentJellyfin');
      assert.equal(state.jellyfin_status, 'Connected');
      for (const label of ['Content', 'Jellyfin', 'Connected']) {
        assert.ok(state.ui_text.includes(label), `Content settings should show ${label}`);
      }
      assert.ok(state.ui_text.some((line) => line.includes('Visual Jellyfin')));
      assert.ok(state.ui_text.some((line) => line.includes('Visual Account')));
    },
    async checkScreenshot(screenshot) {
      const row = await regionMetrics(screenshot, 620, 150, 1050, 140);
      assert.ok(row.lumaStdDev > 12, 'focused Content Jellyfin row must be visible');
    },
  },
  {
    name: 'settings-jellyfin',
    script: 'settings,down,down,down,down,enter,enter',
    frames: 220,
    preferences: { ...CONNECTED_PREFERENCES },
    env: { LUMA_TEST_INSTALLED_APPS: TWO_PLAYBACK_APPS },
    assert({ state, render }) {
      assert.equal(render.capture.glass_backdrop_sampling, true);
      assert.equal(state.page, 'Settings');
      assert.equal(state.subpage, 'Jellyfin');
      assert.equal(state.focus, 'JellyfinPlayback');
      assert.equal(state.jellyfin_status, 'Connected');
      assert.deepEqual(state.inventory.map((app) => app.id).sort(), [
        'com.ocenfin.app',
        'org.litefin.app',
      ]);
      for (const label of [
        'Jellyfin',
        'Connected',
        'Playback app',
        'Litefin',
        'Direct play',
        'Opens selected item',
        'Home rows',
        'Continue Watching',
        'Next Up',
        'Recently Added',
        'Sign out',
        'Change server',
      ]) {
        assert.ok(state.ui_text.includes(label), `Jellyfin settings should show ${label}`);
      }
      assert.ok(state.ui_text.some((line) => line.includes('Visual Jellyfin')));
      assert.ok(state.ui_text.some((line) => line.includes('Visual Account')));
    },
    async checkScreenshot(screenshot) {
      const playback = await regionMetrics(screenshot, 620, 285, 1050, 130);
      assert.ok(playback.lumaStdDev > 12, 'focused Playback app row must be visible');
      const rows = await regionMetrics(screenshot, 620, 395, 1050, 360);
      assert.ok(rows.lumaStdDev > 10, 'Home-row controls must be visible');
    },
  },
  {
    name: 'home-minimal-no-peek',
    script: 'home,await-jellyfin',
    frames: 150,
    preferences: { ...CONNECTED_PREFERENCES, app_drawer_style: 'minimal' },
    assert({ state, hits, render }) {
      assert.equal(render.capture.glass_backdrop_sampling, true);
      assert.equal(state.page, 'Home');
      assert.equal(state.modal, false);
      assert.deepEqual(state.focus, { App: 'netflix' });
      assert.equal(state.preferences.app_drawer_style, 'minimal');
      assert.equal(state.content_library_active, true);
      assert.deepEqual(state.content_row_loading, [false, false, false]);
      assert.ok(state.content_row_counts[0] >= 4, 'Minimal Home still loads rows');
      assert.equal(state.content_detail, null);
      assert.ok(hits.resume > 0 && hits.nextUp > 0 && hits.recent > 0);
    },
    async checkScreenshot(screenshot) {
      const bottom = await regionMetrics(screenshot, 0, 1036, 1920, 44);
      assert.ok(bottom.lumaStdDev < 18, 'Minimal Home bottom gap must have no peek strip');
      assert.ok(bottom.chroma < 15, 'Minimal Home bottom gap must stay wallpaper, not thumbnails');
    },
  },
];

async function regionMetrics(file, left, top, width, height) {
  const { data, info } = await sharp(file)
    .extract({ left, top, width, height })
    .removeAlpha()
    .raw()
    .toBuffer({ resolveWithObject: true });
  let sum = 0;
  let sumSquares = 0;
  let chroma = 0;
  let dark = 0;
  const pixels = info.width * info.height;
  for (let offset = 0; offset < data.length; offset += 3) {
    const r = data[offset];
    const g = data[offset + 1];
    const b = data[offset + 2];
    const lum = (r + g + b) / 3;
    sum += lum;
    sumSquares += lum * lum;
    chroma += Math.max(r, g, b) - Math.min(r, g, b);
    if (lum < 90) dark += 1;
  }
  const mean = sum / pixels;
  const variance = Math.max(0, sumSquares / pixels - mean * mean);
  return {
    mean,
    chroma: chroma / pixels,
    lumaStdDev: Math.sqrt(variance),
    darkRatio: dark / pixels,
  };
}

function assertRender(name, state, render) {
  assert.equal(state.error, null, `${name}: shell error`);
  assert.equal(render.capture.missing_images, 0, `${name}: missing images`);
  assert.equal(render.capture.missing_glyphs, 0, `${name}: missing glyphs`);
  assert.equal(render.capture.glyph_failures, 0, `${name}: glyph failures`);
  assert.equal(render.last_presented.glyph_failures, 0, `${name}: presented glyph failures`);
  assert.equal(render.capture.font_antialiasing, 'vector grayscale coverage');
  assert.equal(render.capture.font_size_snapping, true);
  assert.deepEqual(render.capture.target, { width: 1920, height: 1080 });
}

async function assertScreenshot(name, screenshot) {
  const metadata = await sharp(screenshot).metadata();
  assert.equal(metadata.width, 1920, `${name}: screenshot width`);
  assert.equal(metadata.height, 1080, `${name}: screenshot height`);
  const stats = await sharp(screenshot).stats();
  if (stats.channels.length === 4) {
    assert.equal(stats.channels[3].min, 255, `${name}: framebuffer alpha must stay opaque`);
  }
  assert.ok(
    stats.channels.slice(0, 3).some((channel) => channel.stdev > 8),
    `${name}: screenshot must contain rendered UI`,
  );
}

async function runBinary(args, env) {
  return new Promise((resolve, reject) => {
    const child = spawn(binary, args, {
      cwd: root,
      stdio: ['ignore', 'ignore', 'pipe'],
      env,
    });
    let stderr = '';
    child.stderr.on('data', (chunk) => (stderr += chunk));
    const timer = setTimeout(() => {
      child.kill('SIGKILL');
      reject(new Error(`visual capture timed out\n${stderr}`));
    }, 120000);
    child.on('error', (error) => {
      clearTimeout(timer);
      reject(error);
    });
    child.on('exit', (code) => {
      clearTimeout(timer);
      if (code === 0) resolve();
      else reject(new Error(`luma exited ${code}\n${stderr}`));
    });
  });
}

async function captureScenario(scenario, temporary, jellyfinOrigin, frames) {
  const directory = path.join(temporary, scenario.name);
  await fs.rm(directory, { recursive: true, force: true });
  await fs.mkdir(directory, { recursive: true, mode: 0o700 });
  const preferencesPath = path.join(directory, 'preferences.json');
  await fs.writeFile(preferencesPath, JSON.stringify(scenario.preferences, null, 2));
  const credentialsDirectory = path.join(directory, 'credentials');
  await fs.mkdir(credentialsDirectory, { recursive: true, mode: 0o700 });
  const credentialsPath = path.join(credentialsDirectory, 'jellyfin.json');
  await fs.writeFile(
    credentialsPath,
    JSON.stringify({
      server_url: CONNECTED_PREFERENCES.jellyfin_server_url,
      account_id: CONNECTED_PREFERENCES.jellyfin_account_id,
      access_token: 'visual-restored-token',
      device_id: 'visual-device',
    }),
    { mode: 0o600 },
  );
  await fs.chmod(credentialsPath, 0o600);

  const screenshot = path.join(directory, `${scenario.name}.png`);
  const dump = path.join(directory, `${scenario.name}.state.json`);
  const diagnostics = path.join(directory, `${scenario.name}-render.json`);
  const childEnv = {
    ...process.env,
    ...scenario.env,
    SDL_VIDEODRIVER: 'offscreen',
    LIBGL_ALWAYS_SOFTWARE: '1',
    LUMA_TEST_INSTALLED_APPS: scenario.env?.LUMA_TEST_INSTALLED_APPS ?? '',
  };
  for (const key of CHILD_ENV_OVERRIDES) delete childEnv[key];
  resetLibraryHits();
  const started = performance.now();
  await runBinary(
    [
      '--assets',
      assets,
      '--preferences',
      preferencesPath,
      '--script',
      scenario.script,
      '--frames',
      String(frames),
      '--time',
      FIXED_TIME,
      '--jellyfin-test-server',
      jellyfinOrigin,
      '--screenshot',
      screenshot,
      '--dump-state',
      dump,
      '--diagnostics',
      diagnostics,
    ],
    childEnv,
  );
  const ms = Math.round(performance.now() - started);
  return {
    screenshot,
    dump,
    diagnostics,
    ms,
    hits: { ...libraryHits },
    unexpected: [...unexpectedRequests],
    state: JSON.parse(await fs.readFile(dump, 'utf8')),
    render: JSON.parse(await fs.readFile(diagnostics, 'utf8')),
  };
}

async function compareWithBaseline(actualPath, baselinePath) {
  const [actualMeta, baselineMeta] = await Promise.all([
    sharp(actualPath).metadata(),
    sharp(baselinePath).metadata(),
  ]);
  if (actualMeta.width !== baselineMeta.width || actualMeta.height !== baselineMeta.height) {
    throw new Error(
      `dimension mismatch: actual ${actualMeta.width}x${actualMeta.height}, baseline ${baselineMeta.width}x${baselineMeta.height}`,
    );
  }
  const [actual, baseline] = await Promise.all([
    sharp(actualPath).removeAlpha().raw().toBuffer(),
    sharp(baselinePath).removeAlpha().raw().toBuffer(),
  ]);
  const width = actualMeta.width;
  const height = actualMeta.height;
  const pixels = width * height;
  assert.equal(actual.length, pixels * 3);
  assert.equal(baseline.length, pixels * 3);
  let changedPixels = 0;
  let strongPixels = 0;
  let maxDiff = 0;
  let totalAbsDiff = 0;
  const diff = Buffer.alloc(pixels * 3);
  for (let index = 0; index < pixels; index++) {
    const offset = index * 3;
    const dr = Math.abs(actual[offset] - baseline[offset]);
    const dg = Math.abs(actual[offset + 1] - baseline[offset + 1]);
    const db = Math.abs(actual[offset + 2] - baseline[offset + 2]);
    const pixelDiff = Math.max(dr, dg, db);
    totalAbsDiff += dr + dg + db;
    if (pixelDiff > maxDiff) maxDiff = pixelDiff;
    if (pixelDiff > PIXEL_TOLERANCE) changedPixels += 1;
    if (pixelDiff > STRONG_TOLERANCE) strongPixels += 1;
    if (pixelDiff > PIXEL_TOLERANCE) {
      diff[offset] = 255;
      diff[offset + 1] = 48;
      diff[offset + 2] = 160;
    } else {
      const luma = Math.round(
        (((actual[offset] + actual[offset + 1] + actual[offset + 2]) / 3) * 0.2) | 0,
      );
      diff[offset] = luma;
      diff[offset + 1] = luma;
      diff[offset + 2] = luma;
    }
  }
  const metrics = {
    changedPixels,
    changedRatio: changedPixels / pixels,
    strongPixels,
    strongRatio: strongPixels / pixels,
    meanAbsDiff: totalAbsDiff / (pixels * 3),
    maxDiff,
  };
  const reasons = [];
  if (metrics.changedRatio > MAX_CHANGED_RATIO) {
    reasons.push(
      `changed pixels ${metrics.changedPixels} (${(metrics.changedRatio * 100).toFixed(3)}% > ${(MAX_CHANGED_RATIO * 100).toFixed(3)}%)`,
    );
  }
  if (metrics.strongRatio > MAX_STRONG_RATIO) {
    reasons.push(
      `strong pixels ${metrics.strongPixels} (${(metrics.strongRatio * 100).toFixed(3)}% > ${(MAX_STRONG_RATIO * 100).toFixed(3)}%)`,
    );
  }
  if (metrics.meanAbsDiff > MAX_MEAN_ABS_DIFF) {
    reasons.push(
      `mean abs diff ${metrics.meanAbsDiff.toFixed(3)} > ${MAX_MEAN_ABS_DIFF.toFixed(3)}`,
    );
  }
  return {
    ok: reasons.length === 0,
    reasons,
    metrics,
    diffPng:
      reasons.length === 0
        ? null
        : await sharp(diff, { raw: { width, height, channels: 3 } })
            .png()
            .toBuffer(),
  };
}

function metricSummary(metrics) {
  return `changed=${metrics.changedPixels} (${(metrics.changedRatio * 100).toFixed(3)}%), strong=${metrics.strongPixels} (${(metrics.strongRatio * 100).toFixed(3)}%), mean=${metrics.meanAbsDiff.toFixed(3)}, max=${metrics.maxDiff}`;
}

async function preserveFailure(name, capture, extraFiles = {}) {
  await fs.mkdir(actualFailures, { recursive: true });
  if (capture?.screenshot) {
    await fs.copyFile(capture.screenshot, path.join(actualFailures, `${name}.png`));
  }
  for (const [suffix, file] of Object.entries(extraFiles)) {
    if (file) await fs.copyFile(file, path.join(actualFailures, `${name}-${suffix}.json`));
  }
}

async function clearFailureArtifacts(name) {
  for (const file of [`${name}.png`, `${name}-state.json`, `${name}-render.json`]) {
    await fs.rm(path.join(actualFailures, file), { force: true });
  }
  await fs.rm(path.join(diffDir, `${name}.png`), { force: true });
}

async function main() {
  const started = performance.now();
  const knownNames = scenarios.map((scenario) => scenario.name);
  let selectedNames = knownNames;
  if (onlyArg !== undefined) {
    const requested = onlyArg.split(',').map((name) => name.trim());
    if (requested.some((name) => name === '')) {
      throw new Error('Empty --only entry; choose scenario names separated by commas');
    }
    for (const name of requested) {
      if (!knownNames.includes(name)) {
        throw new Error(`Unknown visual scenario "${name}"; choose: ${knownNames.join(', ')}`);
      }
    }
    selectedNames = requested;
  }
  const selected = scenarios.filter((scenario) => selectedNames.includes(scenario.name));
  await fs.mkdir(out, { recursive: true });
  if (!skipBuild) {
    const buildStarted = performance.now();
    runSync('cargo', ['build', '--locked', '--package', 'luma', '--features', 'test-inventory']);
    console.log(`Visual: build complete in ${pausedSeconds(buildStarted)} s`);
  } else {
    try {
      await fs.access(binary);
    } catch {
      throw new Error(`Missing ${binary}. Run without --skip-build first.`);
    }
  }
  await ensureAssets();
  if (update) await fs.mkdir(baselines, { recursive: true });
  const artworkIds = new Set(
    [...resumeItems, ...nextUpItems, ...recentItems].flatMap((item) =>
      [item.Id, item.SeriesId].filter(Boolean),
    ),
  );
  await Promise.all(
    [...artworkIds].flatMap((id) =>
      ['Thumb', 'Backdrop', 'Primary'].map((kind) => artworkPng(id, kind)),
    ),
  );

  const { server, origin } = await createJellyfinServer();
  const temporary = await fs.mkdtemp(path.join(out, 'visual-'));
  const failures = [];
  let passed = 0;
  try {
    for (const scenario of selected) {
      const scenarioStarted = performance.now();
      let capture;
      try {
        for (let attempt = 1; attempt <= 2; attempt++) {
          const frames = scenario.frames * attempt;
          try {
            capture = await captureScenario(scenario, temporary, origin, frames);
            assertRender(scenario.name, capture.state, capture.render);
            await assertScreenshot(scenario.name, capture.screenshot);
            scenario.assert(capture);
            if (scenario.checkScreenshot) await scenario.checkScreenshot(capture.screenshot);
            assert.deepEqual(
              capture.unexpected,
              [],
              `${scenario.name}: unexpected fixture requests`,
            );
            break;
          } catch (error) {
            if (attempt === 2) throw error;
            capture = undefined;
            console.log(
              `Visual: retrying ${scenario.name} with ${scenario.frames * 2} frames after unsettled capture (${error.message.split('\n')[0]})`,
            );
          }
        }
        const baselinePath = path.join(baselines, `${scenario.name}.png`);
        const size = (await fs.stat(capture.screenshot)).size;
        if (update) {
          await fs.mkdir(baselines, { recursive: true });
          await fs.copyFile(capture.screenshot, baselinePath);
          await clearFailureArtifacts(scenario.name);
          console.log(
            `updated ${scenario.name} (${capture.ms} ms, 1920x1080, ${size} bytes) -> tests/visual-baselines/${scenario.name}.png`,
          );
        } else {
          try {
            await fs.access(baselinePath);
          } catch {
            throw new Error(
              `missing baseline tests/visual-baselines/${scenario.name}.png; run node tests/visual.mjs --update`,
            );
          }
          const comparison = await compareWithBaseline(capture.screenshot, baselinePath);
          const elapsed = Math.round(performance.now() - scenarioStarted);
          if (!comparison.ok) {
            await fs.mkdir(diffDir, { recursive: true });
            const diffPath = path.join(diffDir, `${scenario.name}.png`);
            await fs.writeFile(diffPath, comparison.diffPng);
            await preserveFailure(scenario.name, capture, {
              state: capture.dump,
              render: capture.diagnostics,
            });
            throw new Error(
              `pixel mismatch: ${comparison.reasons.join('; ')} [${metricSummary(comparison.metrics)}] diff=${path.relative(root, diffPath)} actual=${path.relative(root, path.join(actualFailures, `${scenario.name}.png`))}`,
            );
          }
          await clearFailureArtifacts(scenario.name);
          console.log(
            `ok ${scenario.name} (${capture.ms} ms, ${elapsed} ms total, 1920x1080, ${size} bytes) ${metricSummary(comparison.metrics)}`,
          );
        }
        passed += 1;
      } catch (error) {
        if (capture) {
          await preserveFailure(scenario.name, capture, {
            state: capture.dump,
            render: capture.diagnostics,
          });
        }
        const elapsed = Math.round(performance.now() - scenarioStarted);
        const message = `FAIL ${scenario.name} (${elapsed} ms): ${error.message}`;
        console.error(message);
        failures.push(message);
      }
    }
  } finally {
    server.closeAllConnections?.();
    await new Promise((resolve) => server.close(resolve));
    if (failures.length > 0) {
      console.log(`Visual: kept temporary captures at ${path.relative(root, temporary)}`);
    } else {
      await fs.rm(temporary, { recursive: true, force: true });
    }
  }
  const totalMs = Math.round(performance.now() - started);
  console.log(
    `Visual regression: ${passed}/${selected.length} passed in ${totalMs} ms${update ? ' (baselines updated)' : ''}`,
  );
  if (failures.length > 0) {
    throw new Error(`Visual regression failures:\n${failures.join('\n')}`);
  }
}

await main();
