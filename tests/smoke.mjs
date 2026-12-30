import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import http from 'node:http';
import sharp from 'sharp';

// Tiny valid fixture images keep real worker artwork decode/cache exercised.
const posterPng = await sharp({
  create: { width: 36, height: 64, channels: 3, background: { r: 34, g: 64, b: 102 } },
})
  .png()
  .toBuffer();
const backdropPng = await sharp({
  create: { width: 96, height: 54, channels: 3, background: { r: 80, g: 52, b: 36 } },
})
  .png()
  .toBuffer();
const thumbPng = await sharp({
  create: { width: 80, height: 45, channels: 3, background: { r: 42, g: 92, b: 70 } },
})
  .png()
  .toBuffer();

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, '.build');
await fs.mkdir(out, { recursive: true });
const cli = process.argv.slice(2);
const skipBuild = cli.includes('--skip-build') || process.env.LUMA_SMOKE_SKIP_BUILD === '1';
const timings = cli.includes('--timings') || process.env.LUMA_SMOKE_TIMINGS === '1';
const onlyArg = cli.find((arg) => arg.startsWith('--only='))?.slice('--only='.length);
const onlySource = onlyArg !== undefined ? onlyArg : process.env.LUMA_SMOKE_ONLY;
const knownGroups = ['ui', 'discover', 'jellyfin', 'all'];
const parseSmokeGroups = (raw) => {
  if (raw.trim() === '') {
    throw new Error(`Empty smoke group selection; choose: ${knownGroups.join(', ')}`);
  }
  const parts = raw.split(',').map((group) => group.trim());
  if (parts.some((group) => group === '')) {
    throw new Error(
      `Smoke group selection contains an empty entry; choose: ${knownGroups.join(', ')}`,
    );
  }
  for (const group of parts) {
    if (!knownGroups.includes(group)) {
      throw new Error(`Unknown smoke group "${group}"; choose: ${knownGroups.join(', ')}`);
    }
  }
  return parts;
};
const smokeGroups = new Set(onlySource === undefined ? ['all'] : parseSmokeGroups(onlySource));
const selected = (group) => smokeGroups.has('all') || smokeGroups.has(group);
const scenarioTimings = [];
const run = (command, args, environment = {}) => {
  const result = spawnSync(command, args, {
    cwd: root,
    stdio: 'inherit',
    timeout: 120000,
    env: { ...process.env, ...environment },
  });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${command} failed`);
};
if (!skipBuild)
  run('cargo', ['build', '--locked', '--package', 'luma', '--features', 'review-discovery']);
const binary = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/luma');
const temporary = await fs.mkdtemp(path.join(out, 'smoke-'));
let jellyfinServer = null;
try {
  const preferences = path.join(temporary, 'preferences.json');
  const connectedJellyfin = {
    jellyfin_server_url: 'http://jellyfin.local',
    jellyfin_server_name: 'Smoke Jellyfin',
    jellyfin_account_id: 'smoke-account',
    jellyfin_account_name: 'Smoke account',
    jellyfin_signed_out: false,
  };
  const connectedPrefs = JSON.stringify(connectedJellyfin);
  const credentials = path.join(temporary, 'credentials', 'jellyfin.json');
  // A real restored session needs the worker's 0600 credential file, not just prefs.
  const writeConnectedCredentials = async () => {
    await fs.mkdir(path.dirname(credentials), { recursive: true, mode: 0o700 });
    await fs.rm(credentials, { force: true });
    await fs.writeFile(
      credentials,
      JSON.stringify({
        server_url: connectedJellyfin.jellyfin_server_url,
        account_id: connectedJellyfin.jellyfin_account_id,
        access_token: 'smoke-restored-token',
        device_id: 'smoke-device',
      }),
      { mode: 0o600 },
    );
    await fs.chmod(credentials, 0o600);
  };
  let jellyfinConnectionApproved = true;
  const jellyfinLibraryHits = { resume: 0, next_up: 0, recent: 0, artwork: 0, thumb: 0 };
  let jellyfinNextUpFailures = 0;
  jellyfinServer = http.createServer((request, response) => {
    const url = new URL(request.url, 'http://127.0.0.1');
    const json = (value, status = 200) => {
      response.writeHead(status, { 'Content-Type': 'application/json' });
      response.end(JSON.stringify(value));
    };
    if (request.method === 'GET' && url.pathname === '/System/Info/Public') {
      return json({
        ProductName: 'Jellyfin Server',
        Id: 'smoke-srv',
        ServerName: 'Smoke Loopback',
        Version: '10.9.0',
      });
    }
    if (request.method === 'GET' && url.pathname === '/QuickConnect/Enabled') {
      return json(true);
    }
    if (request.method === 'POST' && url.pathname === '/QuickConnect/Initiate') {
      return json({ Secret: 'smoke-secret', Code: '246810', Authenticated: false });
    }
    if (request.method === 'GET' && url.pathname === '/QuickConnect/Connect') {
      return json({
        Secret: 'smoke-secret',
        Code: '246810',
        Authenticated: jellyfinConnectionApproved,
      });
    }
    if (request.method === 'POST' && url.pathname === '/Users/AuthenticateWithQuickConnect') {
      return json({
        User: { Id: 'smoke-account-loop', Name: 'Smoke Loop' },
        AccessToken: 'smoke-token',
        ServerId: 'smoke-srv',
      });
    }
    if (request.method === 'POST' && url.pathname === '/Users/AuthenticateByName') {
      let body = '';
      request.on('data', (chunk) => (body += chunk));
      request.on('end', () => {
        let parsed = {};
        try {
          parsed = JSON.parse(body);
        } catch {}
        if (parsed.Username !== 'alice' || parsed.Pw !== 'secret') {
          return json({}, 401);
        }
        json({
          User: { Id: 'smoke-account-pass', Name: 'Smoke Password' },
          AccessToken: 'smoke-pass-token',
          ServerId: 'smoke-srv',
        });
      });
      return;
    }
    if (request.method === 'POST' && url.pathname === '/Sessions/Logout') {
      response.writeHead(204, { 'Content-Type': 'application/json' });
      return response.end();
    }
    if (request.method === 'GET' && url.pathname === '/Users/Me') {
      const auth = String(request.headers.authorization ?? '');
      const [id, name] = auth.includes('smoke-restored-token')
        ? ['smoke-account', 'Smoke account']
        : auth.includes('smoke-pass-token')
          ? ['smoke-account-pass', 'Smoke Password']
          : ['smoke-account-loop', 'Smoke Loop'];
      return json({ Id: id, Name: name, ServerId: 'smoke-srv' });
    }
    const start = Number(url.searchParams.get('StartIndex') ?? 0);
    const limit = Number(url.searchParams.get('Limit') ?? 12);
    const page = (items) =>
      json({ Items: items.slice(start, start + limit), TotalRecordCount: items.length });
    const episode = (id, season, number, name = 'Episode') => ({
      Id: id,
      Name: name,
      Type: 'Episode',
      SeriesName: 'The Bear',
      ParentIndexNumber: season,
      IndexNumber: number,
      RunTimeTicks: 15_600_000_000,
      Overview: 'A resume episode fixture from the loopback Jellyfin server.',
      ProductionYear: 2023,
      OfficialRating: 'TV-MA',
      Genres: ['Drama'],
      ImageTags: { Primary: 'primary', Backdrop: 'backdrop', Thumb: 'thumb' },
      UserData: { PlaybackPositionTicks: 9_672_000_000 },
    });
    const movie = {
      Id: 'jellyfin-movie',
      Name: 'The Matrix',
      Type: 'Movie',
      RunTimeTicks: 81_600_000_000,
      Overview: 'A hacker learns the truth about reality.',
      ProductionYear: 1999,
      OfficialRating: 'R',
      Genres: ['Science Fiction', 'Action'],
      ImageTags: { Primary: 'primary', Backdrop: 'backdrop', Thumb: 'thumb' },
      UserData: { PlaybackPositionTicks: 0 },
    };
    const seasonEpisode = (id, season, number, name = 'Episode') => ({
      ...episode(id, season, number, name),
      SeriesId: 'series-bear',
      SeasonId: `season-bear-${season}`,
    });
    if (request.method === 'GET' && /^\/Users\/[^/]+\/Items\/Resume$/.test(url.pathname)) {
      jellyfinLibraryHits.resume += 1;
      return page([
        episode('jellyfin-episode', 2, 7, 'The Bear'),
        episode('jellyfin-episode-2', 2, 6, 'The Bear'),
        episode('jellyfin-episode-3', 2, 5, 'The Bear'),
        episode('jellyfin-episode-4', 2, 4, 'The Bear'),
      ]);
    }
    if (request.method === 'GET' && url.pathname === '/Users/Me/Items/Resume') {
      jellyfinLibraryHits.resume += 1;
      return page([
        episode('jellyfin-episode', 2, 7, 'The Bear'),
        episode('jellyfin-episode-2', 2, 6, 'The Bear'),
        episode('jellyfin-episode-3', 2, 5, 'The Bear'),
        episode('jellyfin-episode-4', 2, 4, 'The Bear'),
      ]);
    }
    if (request.method === 'GET' && url.pathname === '/Shows/NextUp') {
      jellyfinLibraryHits.next_up += 1;
      if (jellyfinNextUpFailures > 0) {
        jellyfinNextUpFailures -= 1;
        return json({}, 503);
      }
      return page([episode('jellyfin-next-bear', 2, 8, 'Episode 8')]);
    }
    if (request.method === 'GET' && url.pathname === '/Items') {
      jellyfinLibraryHits.recent += 1;
      return page([
        seasonEpisode('jellyfin-season-ep-2', 1, 2, 'The Bear'),
        seasonEpisode('jellyfin-season-ep-1', 1, 1, 'The Bear'),
        movie,
      ]);
    }
    if (request.method === 'GET' && /^\/Items\/[^/]+\/Images\//.test(url.pathname)) {
      jellyfinLibraryHits.artwork += 1;
      const body = url.pathname.includes('/Thumb/')
        ? thumbPng
        : url.pathname.includes('/Backdrop/')
          ? backdropPng
          : posterPng;
      if (url.pathname.includes('/Thumb/')) jellyfinLibraryHits.thumb += 1;
      response.writeHead(200, { 'Content-Type': 'image/png' });
      return response.end(body);
    }
    json({}, 404);
  });
  await new Promise((resolve) => jellyfinServer.listen(0, '127.0.0.1', resolve));
  const jellyfinOrigin = `http://127.0.0.1:${jellyfinServer.address().port}`;
  await fs.writeFile(preferences, '{}');
  const fixedTime = ['--time', '2026-10-21T20:41:00+02:00'];
  const runAsync = (args, environment = {}) =>
    new Promise((resolve, reject) => {
      const child = spawn(binary, args, {
        cwd: root,
        stdio: ['ignore', 'ignore', 'pipe'],
        env: { ...process.env, ...environment },
      });
      let stderr = '';
      child.stderr.on('data', (chunk) => (stderr += chunk));
      const timer = setTimeout(() => {
        child.kill('SIGKILL');
        reject(new Error(`luma timed out\n${stderr}`));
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
  const scenario = async (name, script, extra = [], frames = 90, environment = {}) => {
    const started = performance.now();
    const screenshot = path.join(out, `${name}.png`);
    const dump = path.join(temporary, `${name}.json`);
    const diagnostics = path.join(out, `${name}-render.json`);
    await runAsync(
      [
        '--preferences',
        preferences,
        '--script',
        script,
        '--frames',
        String(frames),
        '--screenshot',
        screenshot,
        '--dump-state',
        dump,
        '--diagnostics',
        diagnostics,
        // Greeting assertions must not depend on the runner's clock or timezone.
        ...(extra.includes('--time') ? [] : fixedTime),
        // Every connected fixture must restore through the loopback seam, never LAN DNS.
        ...(extra.includes('--jellyfin-test-server')
          ? []
          : ['--jellyfin-test-server', jellyfinOrigin]),
        ...extra,
      ],
      environment,
    );
    const state = JSON.parse(await fs.readFile(dump, 'utf8'));
    const render = JSON.parse(await fs.readFile(diagnostics, 'utf8'));
    assert.equal(
      render.capture.glyph_failures,
      0,
      'Visible vector text must remain valid across cache reuse',
    );
    assert.equal(render.last_presented.glyph_failures, 0);
    assert.equal(render.capture.font_antialiasing, 'vector grayscale coverage');
    assert.equal(render.capture.missing_glyphs, 0);
    assert.equal(render.capture.missing_images, 0);
    state.render = render;
    assert.equal(state.error, null);
    const stats = await sharp(screenshot).stats();
    assert.equal(
      stats.channels[3].min,
      255,
      'UI compositing must preserve opaque framebuffer alpha',
    );
    assert.ok(
      stats.channels.slice(0, 3).some((channel) => channel.stdev > 10),
      'Framebuffer must contain rendered UI',
    );
    scenarioTimings.push({ name, ms: Math.round(performance.now() - started) });
    return state;
  };
  if (selected('ui')) {
    // An existing installation with no guide receipt is upgrading. Only Finish
    // should write the receipt; use the same file across launches.
    const guide = ['--test-whats-new'];
    const systemPage = 'settings,down,down,down,down,down,down,down,down,right';
    const whatsNewRow = `${systemPage},down`;
    const textRenderingRow = `${whatsNewRow},down,down`;
    const intro = await scenario('whats-new', 'wait', guide, 24);
    assert.equal(intro.modal, true);
    assert.ok(intro.ui_text.includes('Revised App Switcher'));
    assert.ok(intro.ui_text.some((line) => line.includes('feedback in GitHub issues')));
    assert.ok(intro.ui_text.includes('Settings › General › App Switcher'));
    assert.ok(intro.ui_text.includes('Exit'));
    const quickSettings = await scenario('whats-new-quick', 'right', guide, 32);
    assert.ok(quickSettings.ui_text.includes('Quick Settings'));
    assert.ok(quickSettings.ui_text.includes('Inspired by webOS Quick Menu.'));
    const advancedSettings = await scenario('whats-new-advanced', 'right,enter', guide, 36);
    assert.ok(advancedSettings.ui_text.includes('Advanced settings'));
    assert.ok(
      advancedSettings.ui_text.some((line) => line.includes('“Screen off” to open Advanced')),
    );
    const forecastGuide = await scenario('whats-new-forecast', 'right,enter,right', guide, 42);
    assert.ok(forecastGuide.ui_text.includes('Weather Forecast'));
    assert.ok(
      forecastGuide.ui_text.some((line) =>
        line.includes('Compact (2 × 2): 12 hours, 3 days\nWide (4 × 2): 24 hours, 6 days'),
      ),
    );
    assert.ok(forecastGuide.ui_text.includes('Settings › Widgets › Add widget › Weather Forecast'));
    const exitPrompt = await scenario('whats-new-exit', 'left,enter', guide, 32);
    assert.equal(exitPrompt.focus, 'CloseDialog');
    assert.ok(exitPrompt.ui_text.includes('Finish What’s New?'));
    const signOff = await scenario('whats-new-thanks', 'right,enter,right,enter', guide, 48);
    assert.equal(signOff.focus, 'WhatsNewFinish');
    assert.ok(signOff.ui_text.includes('Thanks for using Luma.'));
    assert.ok(signOff.ui_text.includes('Finish'));
    assert.ok(!signOff.ui_text.includes('OK'));
    const checkReplayHint = ({ ui_text }) => {
      const first = ui_text.findIndex((s) => s.startsWith('You can revisit'));
      assert.notEqual(first, -1);
      assert.deepEqual(ui_text.slice(first, first + 6), [
        'You can revisit this guide in ',
        'Settings › System › What’s new',
        '.',
        'To stop seeing guides, turn off “',
        'Show What’s new updates',
        '”.',
      ]);
    };
    checkReplayHint(signOff);
    const finishPrompt = await scenario('whats-new-confirm', 'right,back', guide, 32);
    assert.equal(finishPrompt.focus, 'CloseDialog');
    assert.ok(finishPrompt.ui_text.includes('Cancel'));
    checkReplayHint(finishPrompt);
    const resumed = await scenario('whats-new-resumed', 'right,back,enter', guide, 32);
    assert.deepEqual(resumed.focus, { WhatsNewNext: 2 });
    assert.equal(JSON.parse(await fs.readFile(preferences, 'utf8')).whats_new, undefined);
    const guideFinished = await scenario(
      'whats-new-finished',
      'right,enter,right,enter,enter',
      guide,
      54,
    );
    assert.equal(guideFinished.modal, false);
    assert.equal(guideFinished.preferences.whats_new.edition, 2);
    assert.equal(
      guideFinished.preferences.whats_new.confirmed_version,
      JSON.parse(await fs.readFile(path.join(root, 'package.json'), 'utf8')).version,
    );
    assert.equal((await scenario('whats-new-dismissed', 'wait', guide, 24)).modal, false);
    await fs.writeFile(preferences, '{}');
    const earlyFinish = await scenario('whats-new-early', 'right,back,right,enter', guide, 42);
    assert.equal(earlyFinish.modal, false);
    assert.deepEqual(earlyFinish.preferences.whats_new, guideFinished.preferences.whats_new);
    await fs.rm(preferences);
    const freshGuide = await scenario('whats-new-fresh', 'wait', guide, 24);
    assert.equal(freshGuide.modal, false);
    assert.equal(freshGuide.preferences.whats_new.confirmed_version, undefined);
    assert.equal((await scenario('whats-new-fresh-again', 'wait', guide, 24)).modal, false);
    await fs.writeFile(preferences, '{}');
    // Simulate an opt-out before the upgrade, without confirming this edition.
    const optOut = await scenario('whats-new-off', `${whatsNewRow},down,enter`, [], 52);
    assert.equal(optOut.preferences.show_whats_new, false);
    assert.equal((await scenario('whats-new-skipped', 'wait', guide, 24)).modal, false);
    const replay = await scenario('whats-new-replay', `${whatsNewRow},enter`, guide, 52);
    assert.equal(replay.modal, true);
    assert.ok(replay.ui_text.includes('Revised App Switcher'));
    const replayReturn = await scenario(
      'whats-new-return',
      `${whatsNewRow},enter,right,right,right,right,enter`,
      guide,
      60,
    );
    assert.equal(replayReturn.page, 'Settings');
    assert.equal(replayReturn.focus, 'WhatsNew');
    assert.equal(replayReturn.modal, false);
    assert.equal(replayReturn.preferences.show_whats_new, false);
    await fs.writeFile(preferences, '{}');
    const manageApps = 'settings,down,down,enter';
    const backgroundsPage = 'settings,down,down,down,down,down,enter';
    const widgetsPage = 'settings,down,down,down,down,down,down,enter';
    const remoteButton = 'settings,down,down,down,down,down,down,down,right';
    const home = await scenario('home', 'home', ['--time', '2026-10-21T20:41:00+02:00']);
    assert.deepEqual(home.focus, { App: 'netflix' });
    assert.ok(!home.ui_text.includes('Favorites'));
    assert.ok(!home.ui_text.includes('See all apps'));
    assert.ok(home.ui_text.some((value) => value.startsWith('Good evening')));
    assert.ok(home.render.capture.glass_surfaces >= 3);
    assert.equal(home.render.capture.font_size_snapping, true);
    const fractionalHome = await scenario('home-fractional-fonts', 'home', [], 90, {
      LUMA_FONT_SIZE_SNAP: '0',
    });
    assert.equal(fractionalHome.render.capture.font_size_snapping, false);
    assert.equal(fractionalHome.render.last_presented.font_size_snapping, false);
    assert.deepEqual(fractionalHome.ui_text, home.ui_text);
    assert.notDeepEqual(
      await fs.readFile(path.join(out, 'home.png')),
      await fs.readFile(path.join(out, 'home-fractional-fonts.png')),
      'Whole-pixel sizing must affect the rendered framebuffer',
    );
    assert.equal(home.render.capture.glass_backdrop_sampling, true);
    const fallback = await scenario('glass-fallback', 'home', [], 90, { LUMA_GLASS: '0' });
    assert.equal(fallback.render.capture.glass_backdrop_sampling, false);
    const gles = await scenario('glass-gles', 'home', [], 90, { LUMA_GLES: '1' });
    assert.match(gles.render.graphics.version, /OpenGL ES/);
    assert.equal(gles.render.capture.glass_backdrop_sampling, true);
    // #350: preserve bright glass and verify actual dark glyphs, not just scene colors.
    await fs.writeFile(preferences, JSON.stringify({ language: 'it' }));
    for (const [name, script, label, environment] of [
      ['settings-focus', 'settings', { left: 108, top: 188, width: 330, height: 25 }, {}],
      [
        'settings-focus-gles',
        'settings',
        { left: 108, top: 188, width: 330, height: 25 },
        { LUMA_GLES: '1' },
      ],
      [
        'settings-row-focus-fallback',
        'settings,right',
        { left: 780, top: 186, width: 300, height: 32 },
        { LUMA_GLASS: '0' },
      ],
      [
        'corner-focus-gles',
        'home,up,right,right,enter',
        { left: 1770, top: 142, width: 56, height: 56 },
        { LUMA_GLES: '1' },
      ],
      [
        'corner-focus-analytic-gles',
        'home,up,right,right,enter',
        { left: 1770, top: 142, width: 56, height: 56 },
        { LUMA_GLES: '1', LUMA_MSAA: '0' },
      ],
      [
        'corner-device-focus-fallback',
        'home,up,right,right,enter,left',
        { left: 1690, top: 150, width: 40, height: 40 },
        { LUMA_GLASS: '0' },
      ],
      [
        'wallpaper-action-focus-gles',
        `${backgroundsPage},enter`,
        { left: 1148, top: 292, width: 350, height: 28 },
        { LUMA_GLES: '1' },
      ],
    ]) {
      const focused = await scenario(name, script, [], 90, environment);
      if (name.startsWith('corner-')) {
        assert.equal(focused.modal, true);
        assert.ok(!focused.ui_text.includes('Launcher'));
        assert.ok(!focused.ui_text.includes('Impostazioni'));
      } else {
        assert.ok(focused.ui_text.includes('Generale'));
      }
      const { data } = await sharp(path.join(out, `${name}.png`))
        .extract(label)
        .removeAlpha()
        .raw()
        .toBuffer({ resolveWithObject: true });
      let dark = 0;
      let light = 0;
      for (let offset = 0; offset < data.length; offset += 3) {
        const channels = data.subarray(offset, offset + 3);
        if (channels.every((value) => value < 100)) dark++;
        if (channels.every((value) => value > 180)) light++;
      }
      assert.ok(
        light > (label.width * label.height) / 2,
        `${name}: glass highlight must stay bright`,
      );
      assert.ok(dark > 100, `${name}: focused label must have visible dark glyph interiors`);
    }
    await fs.writeFile(preferences, '{}');
    const drawer = await scenario('drawer', 'home,down');
    assert.equal(drawer.page, 'Apps');
    const drawerClosed = await scenario('drawer-closed', 'home,right,down,back');
    assert.equal(drawerClosed.page, 'Home');
    assert.deepEqual(drawerClosed.focus, { App: 'netflix' });
    const drawerUp = await scenario('drawer-up-to-favorites', 'home,down,right,right,right,up');
    assert.equal(drawerUp.page, 'Home');
    assert.deepEqual(drawerUp.focus, { App: home.apps[3] });
    assert.equal(drawerUp.modal, false);
    const drawerToInputs = await scenario('drawer-to-inputs', 'home,down,up,up');
    assert.equal(drawerToInputs.page, 'Home');
    assert.deepEqual(drawerToInputs.focus, { Input: 'com.webos.app.hdmi1' });
    const drawerToClock = await scenario('drawer-to-clock', 'home,down,up,right,right,right,up');
    assert.equal(drawerToClock.page, 'Home');
    assert.equal(drawerToClock.focus, 'SettingsMenu');
    const inputMenu = await scenario('input-pills', 'home,up');
    assert.equal(inputMenu.modal, false);
    assert.ok(inputMenu.ui_text.includes('HDMI 1'));
    assert.ok(!inputMenu.ui_text.some((value) => value.includes('Connected')));
    const clockMenu = await scenario('clock-menu', 'home,up,right,right,enter');
    assert.equal(clockMenu.focus, 'LumaSettings');
    assert.equal(clockMenu.modal, true);
    assert.ok(!clockMenu.ui_text.includes('Launcher'));
    assert.ok(!clockMenu.ui_text.includes('Settings'));
    for (const [name, environment] of [
      ['control-center-gles', { LUMA_GLES: '1' }],
      ['control-center-fallback', { LUMA_GLASS: '0' }],
    ]) {
      const center = await scenario(name, 'home,up,right,right,enter,left', [], 90, environment);
      assert.equal(center.modal, true);
      assert.equal(center.focus, 'TvSettings');
      const mark = await sharp(path.join(out, `${name}.png`))
        .extract({ left: 1770, top: 142, width: 56, height: 56 })
        .removeAlpha()
        .raw()
        .toBuffer();
      let white = 0;
      for (let i = 0; i < mark.length; i += 3) {
        if (mark[i] >= 240 && mark[i + 1] >= 240 && mark[i + 2] >= 240) white++;
      }
      assert.ok(white > 100, `${name}: unfocused Luma mark must be white`);
      assert.equal(center.render.capture.glass_backdrop_sampling, name.endsWith('gles'));
      assert.ok(!center.ui_text.includes('Launcher'));
      assert.ok(!center.ui_text.includes('Settings'));
    }
    const originalPreferences = await fs.readFile(preferences, 'utf8');
    for (const [index, name, fill] of [
      [2, 'light', '#ffffff'],
      [3, 'dark', '#080808'],
      [4, 'busy', 'url(#grid)'],
    ]) {
      const id = `custom-${String(index).repeat(32)}`;
      const directory = path.join(temporary, 'wallpapers', id);
      await fs.mkdir(directory, { recursive: true });
      const svg = Buffer.from(
        `<svg xmlns="http://www.w3.org/2000/svg" width="1920" height="1080"><defs><pattern id="grid" width="40" height="40" patternUnits="userSpaceOnUse"><rect width="40" height="40" fill="#d8b58c"/><path d="M0 0h20v20H0zM20 20h20v20H20z" fill="#173e4c"/></pattern></defs><rect width="1920" height="1080" fill="${fill}"/></svg>`,
      );
      await sharp(svg).jpeg().toFile(path.join(directory, 'wallpaper.jpg'));
      await sharp(svg).resize(480, 270).jpeg().toFile(path.join(directory, 'thumbnail.jpg'));
      await fs.writeFile(path.join(directory, 'metadata.json'), JSON.stringify({ id }));
      await fs.writeFile(
        preferences,
        JSON.stringify({ ...JSON.parse(originalPreferences), background: id }),
      );
      const center = await scenario(`glass-${name}`, 'home,up,right,right,enter');
      assert.equal(center.preferences.background, id);
      assert.equal(center.render.capture.glass_backdrop_sampling, true);
      if (name === 'light') {
        // Sample an empty interior area of the unselected TV control. On white,
        // adaptive absorption must still leave room for readable white icons.
        const { data } = await sharp(path.join(out, 'glass-light.png'))
          .resize(1920, 1080)
          .extract({ left: 1682, top: 166, width: 6, height: 6 })
          .removeAlpha()
          .raw()
          .toBuffer({ resolveWithObject: true });
        assert.ok(Math.max(...data) < 150, 'Bright glass must adapt for white foregrounds');
      }
      await fs.rm(directory, { recursive: true });
    }
    await fs.writeFile(preferences, originalPreferences);
    const homeBack = await scenario('home-back', 'home,back,back');
    assert.equal(homeBack.modal, false);
    assert.equal(homeBack.page, 'Home');
    assert.deepEqual(homeBack.focus, { App: 'netflix' });
    const switcher = async (name, env) => {
      const file = path.join(temporary, `switcher-${name}.png`);
      run(binary, ['--preferences', preferences, ...fixedTime], {
        LUMA_SWITCHER: '1',
        PROBE_SCREENSHOT: file,
        ...env,
      });
      const image = sharp(file);
      const area = (left, top, width, height) =>
        image.clone().extract({ left, top, width, height }).raw().toBuffer();
      const quick = env.PROBE_QUICK || env.PROBE_INPUTS || env.LUMA_SWITCHER === 'quick';
      const advanced = env.PROBE_ADVANCED || env.LUMA_SWITCHER === 'advanced';
      if (advanced || quick) {
        assert.ok((await area(318, 929, 1, 1))[3] > 200, 'Panel reaches the common bottom edge');
        assert.ok((await area(318, 935, 1, 1))[3] < 160, 'Only the shadow extends below the panel');
      }
      if (advanced || name === 'quick-expand') {
        assert.equal((await area(1300, 460, 1, 1))[3], 0, 'Keep the playing picture visible');
        assert.ok(!hasInk(await area(95, 110, 920, 48)), 'No persistent title or signal header');
        assert.ok(!hasInk(await area(140, 948, 820, 54)), 'No floating adjustment hint');
        if (name === 'advanced-clock') {
          const track = await area(946, 277, 1, 1);
          assert.ok(track[1] > track[0] + 80, 'One OK switches the clock on in place');
        }
        assert.ok(hasInk(await area(142, 411, 194, 37)), 'Gaming category text');
        if (name === 'advanced-slider') {
          assert.ok(
            hasInk(await area(745, 555, 195, 34)),
            'Slider still has an explicit confirm button',
          );
          return;
        }
        assert.ok(hasInk(await area(425, 191, 244, 32)), 'First setting label');
        assert.ok(hasInk(await area(824, 191, 148, 32)), 'First setting value');
        return;
      }
      if (quick) {
        for (const [x, y] of [
          [1200, 940],
          [1200, 310],
          [1730, 930],
          [420, 1050],
        ]) {
          assert.equal(
            (await area(x, y, 1, 1))[3],
            0,
            'Hide shelf and clock behind Quick Settings',
          );
        }
        const picker = await area(82, 242, 470, 128);
        assert.ok(hasInk(await area(145, 316, 195, 45)), 'Input list above controls');
        assert.ok(hasInk(await area(142, 403, 190, 38)), 'Brightness below inputs');
        assert.ok(hasInk(await area(251, 858, 132, 40)), 'Missing bottom Advanced action');
        assert.ok(!hasInk(await area(125, 949, 380, 44)), 'No persistent notice');
        assert.equal(hasInk(await area(610, 372, 300, 446)), Boolean(env.PROBE_CHOICES));
        return { picker, controls: await area(82, 388, 470, 524) };
      }
      // Outside the cards, the transparent picture should fade gradually to the bottom.
      const fade = await area(12, 770, 1, 310);
      const alpha = (y) => fade[(y - 770) * 4 + 3];
      assert.equal(alpha(770), 0);
      assert.ok(alpha(830) > 0 && alpha(830) < alpha(900) && alpha(900) < alpha(1070));
      assert.ok(!hasInk(await area(42, 902, 174, 100)), 'No Settings shortcut on the shelf');
      const cards = await area(268, 860, 1342, 180);
      assert.ok(
        cards.some((v, i) => i % 4 === 0 && v > 200),
        `${name}: missing app cards`,
      );
      // The last demo card ends before x=1720 even at full shelf width.
      const clock = await area(1720, 900, 126, 52);
      const date = await area(1720, 953, 126, 46);
      return { cards, clock, date };
    };
    const hasInk = (line) => line.some((v, i) => i % 4 === 0 && v > 140);
    await switcher('advanced-picture', { PROBE_ADVANCED: '0', PROBE_FOCUS: '1' });
    await switcher('advanced-gaming', { PROBE_ADVANCED: '3', PROBE_FOCUS: '6' });
    await switcher('advanced-info', { PROBE_ADVANCED: '9', PROBE_HDR: 'dolbyvision' });
    await switcher('advanced-clock', { PROBE_ADVANCED: '8', PROBE_FOCUS: '1', PROBE_CHOICES: '1' });
    await switcher('advanced-slider', {
      PROBE_ADVANCED: '3',
      PROBE_FOCUS: '4',
      PROBE_CHOICES: '1',
    });
    await switcher('quick', { PROBE_QUICK: '1' });
    await switcher('quick-direct', { LUMA_SWITCHER: 'quick' });
    await switcher('advanced-direct', { LUMA_SWITCHER: 'advanced' });
    await switcher('quick-expand', { PROBE_QUICK: '1', PROBE_FOCUS: '5' });
    await switcher('picture', { PROBE_QUICK: '1', PROBE_FOCUS: '1', PROBE_CHOICES: '1' });
    await switcher('apps-first', { PROBE_FOCUS: '0' });
    const recents = await switcher('apps', { PROBE_FOCUS: '2' });
    assert.ok(!hasInk(recents.clock) && !hasInk(recents.date));
    const switcherPage = 'settings,right,down,down,down,down,enter';
    const animation = await scenario('switcher-animation', `${switcherPage},enter,down,down,enter`);
    assert.equal(animation.subpage, 'AppSwitcher');
    assert.equal(animation.focus, 'SwitcherStyle');
    assert.equal(animation.preferences.switcher_style, 'cover_flow');
    assert.equal(animation.preferences.switcher_clock, false);
    assert.ok(animation.ui_text.includes('Cover Flow'));
    // A new switcher process must use the saved choice, not just the settings label.
    const coverFlow = await switcher('cover-flow', { PROBE_FOCUS: '2' });
    assert.ok(!recents.cards.equals(coverFlow.cards));
    const clockSetting = await scenario('switcher-clock', `${switcherPage},down,enter`);
    assert.equal(clockSetting.preferences.switcher_clock, true);
    const withClock = await switcher('apps-clock', { PROBE_FOCUS: '2' });
    await switcher('apps-first-clock', { PROBE_FOCUS: '0' });
    assert.ok(hasInk(withClock.clock) && hasInk(withClock.date));
    assert.deepEqual(coverFlow.cards, withClock.cards, 'The clock must not shift a short app row');
    const list = { PROBE_INPUTS: '1', PROBE_APP_FOCUS: '2' };
    const first = await switcher('inputs-first', { ...list, PROBE_FOCUS: '0' });
    const second = await switcher('inputs', { ...list, PROBE_FOCUS: '1' });
    await fs.writeFile(preferences, originalPreferences);
    assert.ok(!first.picker.equals(second.picker), 'Selection moves inside the input list');
    assert.deepEqual(first.controls, second.controls, 'Browsing inputs must not move the controls');
    // Count the solid centers of both 12px dots, allowing for antialiased edges.
    const green = second.picker.filter(
      (v, i, pixels) => i % 4 === 0 && v === 96 && pixels[i + 1] === 230 && pixels[i + 2] === 160,
    );
    assert.ok(green.length >= 150, 'Connected input dots should remain easy to see');
    const appOptions = await scenario('app-options', `${manageApps},enter`);
    assert.deepEqual(appOptions.focus, 'OpenApp');
    assert.ok(appOptions.ui_text.includes('Delete app'));
    const deleteFocused = await scenario(
      'delete-focused',
      `${manageApps},enter,down,down,down,down`,
    );
    assert.deepEqual(deleteFocused.focus, { Option: 2 });
    const deleteConfirm = await scenario(
      'delete-confirm',
      `${manageApps},enter,down,down,down,down,enter`,
    );
    assert.deepEqual(deleteConfirm.focus, 'CancelDelete');
    assert.ok(deleteConfirm.ui_text.some((value) => value.includes('uninstall “Netflix”')));
    const deleteCancel = await scenario(
      'delete-cancel',
      `${manageApps},enter,down,down,down,down,enter,enter`,
    );
    assert.deepEqual(deleteCancel.focus, { Option: 2 });
    assert.ok(deleteCancel.apps.includes('netflix'));
    const hidden = await scenario('apps', `${manageApps},enter,down,down,down,enter`);
    assert.ok(hidden.preferences.hidden.includes('netflix'));
    assert.deepEqual(hidden.focus, { App: 'netflix' });
    // Hidden apps stay discoverable in Settings → Apps.
    const restored = await scenario('restored', `${manageApps},enter,down,down,enter`);
    assert.deepEqual(restored.preferences.hidden, []);
    const allApps = await scenario('unfiltered-drawer', 'apps');
    assert.equal(allApps.page, 'Apps');
    assert.ok(!allApps.ui_text.includes('Find an app'));
    assert.ok(!allApps.ui_text.includes('Streaming'));
    for (const id of [
      'coupangplay',
      'com.frograms.watchaplay.webos',
      'pooq',
      'com.cmb.rainbowtv',
      'com.lgtvod.kr.app',
    ]) {
      assert.ok(allApps.apps.includes(id));
    }
    const settings = await scenario('settings', `${backgroundsPage},down,enter,enter`);
    assert.equal(settings.preferences.background, 'midnight');
    // From Open, step past Remove from favorites to Move before reordering.
    const saved = await scenario('saved', 'home,hold,down,down,enter,right,back');
    assert.equal(saved.preferences.background, 'midnight');
    assert.deepEqual(saved.preferences.favorites.slice(0, 2), ['youtube.leanback.v4', 'netflix']);
    const upload = await scenario('wallpaper-upload', `${backgroundsPage},up,enter,await-upload`);
    assert.equal(upload.modal, true);
    assert.equal(upload.focus, 'CloseDialog');
    assert.ok(upload.ui_text.includes('Upload'));
    assert.ok(upload.ui_text.includes('Scan this QR code'));
    assert.ok(upload.ui_text.includes('or enter this URL in the browser'));
    assert.ok(upload.ui_text.some((text) => text.startsWith('Keep this window open')));
    assert.ok(
      upload.ui_text.some((text) =>
        /^http:\/\/127\.0\.0\.1:\d+\/[1-9A-HJ-NP-Za-km-z]{8}$/.test(text),
      ),
    );
    const uploadClosed = await scenario(
      'wallpaper-upload-closed',
      `${backgroundsPage},up,enter,await-upload,back`,
    );
    assert.equal(uploadClosed.modal, false);
    assert.equal(uploadClosed.focus, 'UploadWallpaper');
    const customId = `custom-${'1'.repeat(32)}`;
    const customDirectory = path.join(temporary, 'wallpapers', customId);
    await fs.mkdir(customDirectory, { recursive: true });
    await sharp({ create: { width: 1920, height: 1080, channels: 3, background: '#263832' } })
      .jpeg()
      .toFile(path.join(customDirectory, 'wallpaper.jpg'));
    await sharp({ create: { width: 480, height: 270, channels: 3, background: '#749788' } })
      .jpeg()
      .toFile(path.join(customDirectory, 'thumbnail.jpg'));
    await fs.writeFile(
      path.join(customDirectory, 'metadata.json'),
      JSON.stringify({ id: customId }),
    );
    const custom = await scenario('wallpaper-custom', `${backgroundsPage},right,enter,enter`);
    assert.equal(custom.preferences.background, customId);
    assert.equal(custom.modal, false);
    assert.deepEqual(custom.focus, { Background: 1 });
    const customRestored = await scenario('wallpaper-custom-restored', 'home,down');
    assert.equal(customRestored.preferences.background, customId);
    const bundledRestored = await scenario(
      'wallpaper-bundled-restored',
      `${backgroundsPage},left,enter,enter`,
    );
    assert.equal(bundledRestored.preferences.background, 'midnight');
    const clock = await scenario('clock', 'settings,click:900:200');
    assert.equal(clock.subpage, 'Clock');
    assert.equal(clock.focus, 'ClockFormat');
    assert.ok(clock.ui_text.includes('Clock format'));
    assert.ok(clock.ui_text.includes('Time format'));
    const inputsPage = 'settings,down,down,down,enter';
    const inputs = await scenario('inputs-page', inputsPage);
    assert.equal(inputs.subpage, null);
    assert.deepEqual(inputs.focus, { InputMode: 'com.webos.app.hdmi1' });
    const input = await scenario('inputs', `${inputsPage},enter,up,enter`);
    assert.equal(input.preferences.input_modes['com.webos.app.hdmi1'], 'Off');
    assert.equal(input.subpage, null);
    const closed = await scenario('dialog-closed', `${manageApps},enter,click:100:900`);
    assert.equal(closed.modal, false);
    assert.deepEqual(closed.focus, { App: 'youtube.leanback.v4' });
    const { render: density } = await scenario('density', 'home', fixedTime);
    const { capture, last_presented: presented } = density;
    assert.deepEqual(capture.target, { width: 1920, height: 1080 });
    assert.equal(capture.viewport.scale, 1);
    assert.deepEqual(presented.target, density.drawable);
    assert.ok(
      Math.abs(presented.max_logical_font_px - capture.max_logical_font_px) < 1,
      'Physical size quantization may change the effective logical em by less than one pixel',
    );
    for (const frame of [capture, presented]) {
      const scale = Math.min(frame.target.width / 1920, frame.target.height / 1080);
      assert.ok(Math.abs(frame.viewport.scale - scale) < 0.001);
      assert.ok(Math.abs(frame.max_physical_font_px - frame.max_logical_font_px * scale) <= 0.126);
      assert.ok(frame.cached_glyphs > 0);
      assert.ok(frame.cached_text_runs > 0);
      assert.ok(frame.text_geometry_bytes > 0);
      assert.ok(frame.text_triangles > 0);
    }
    const profiled = await scenario('profile', 'home', ['--profile-frames', '24', ...fixedTime]);
    assert.equal(profiled.render.profile.presented, 24);
    assert.ok(profiled.render.profile.pacing.samples > 0);
    assert.ok(profiled.render.profile.cpu_submission.mean_ms >= 0);
    const widgets = await scenario('widgets-settings', widgetsPage);
    assert.equal(widgets.focus, 'WidgetAdd');
    assert.ok(widgets.ui_text.includes('Add widget'));
    assert.ok(widgets.ui_text.includes('Reset to defaults'));
    assert.ok(widgets.ui_text.includes('Widgets'));
    assert.ok(!widgets.ui_text.includes('Shortcuts'));
    for (const title of ['Weather', 'Inputs']) assert.ok(widgets.ui_text.includes(title));
    assert.ok(widgets.ui_text.includes('Greeting'));
    assert.ok(!widgets.ui_text.includes('Date'));

    const general = await scenario('general-without-app-names', 'settings,enter');
    assert.deepEqual(general.focus, { Setting: 1 });
    assert.ok(!general.ui_text.includes('App names'));
    for (const [name, script] of [
      ['home-artwork-only', 'home'],
      ['drawer-artwork-only', 'apps'],
      ['app-settings-artwork-only', 'settings,down,down,enter'],
    ]) {
      const artwork = await scenario(name, script);
      assert.ok(!artwork.ui_text.includes('Netflix'));
      assert.ok(!artwork.ui_text.includes('Amazon Music'));
    }

    const renamedInput = await scenario(
      'input-rename-focus',
      `${inputsPage},down,enter,down,type:Console,back`,
    );
    assert.equal(renamedInput.focus, 'InputRename');
    assert.equal(renamedInput.preferences.input_names['com.webos.app.hdmi2'], 'Console');
    assert.ok(renamedInput.ui_text.includes('Clear name'));
    const clockEditor = 'settings,enter,enter';
    const timeFormat = await scenario('clock-time-format', `${clockEditor},down,enter`);
    assert.equal(timeFormat.subpage, 'TimeFormat');
    assert.deepEqual(timeFormat.focus, { Choice: 0 });
    assert.ok(timeFormat.ui_text.includes('HH:MM'));
    assert.ok(timeFormat.ui_text.includes('HH:MM:SS'));
    const withSeconds = await scenario(
      'clock-time-format-saved',
      `${clockEditor},down,enter,down,enter`,
    );
    assert.equal(withSeconds.subpage, 'Clock');
    assert.equal(withSeconds.focus, 'ClockTimeFormat');
    assert.equal(withSeconds.preferences.show_seconds, true);
    assert.equal(withSeconds.preferences.clock_hour_24, undefined);
    assert.equal(withSeconds.preferences.hour_24, undefined);
    const clockFocus = await scenario('clock-format-focus', `${clockEditor},enter,down`);
    assert.equal(clockFocus.subpage, 'ClockFormat');
    for (const label of ['Auto', '12-hour', '24-hour'])
      assert.ok(clockFocus.ui_text.includes(label));
    assert.deepEqual(clockFocus.focus, { Choice: 1 });
    const remote = await scenario('remote-settings', remoteButton);
    assert.ok(remote.ui_text.includes('Set up mapper'));
    assert.ok(!remote.ui_text.includes('Open Luma with'));
    assert.ok(!remote.ui_text.includes('Button Mapper'));
    const conflict = await scenario('remote-conflict', remoteButton, [], 90, {
      LUMA_TEST_MAPPER: 'native',
    });
    assert.ok(conflict.ui_text.includes('Magic Mapper is installed'));
    assert.ok(
      conflict.ui_text.includes("Uninstall Magic Mapper to use Luma's built-in button mapping."),
    );
    assert.ok(conflict.ui_text.includes('Check again'));
    assert.ok(!conflict.ui_text.includes('Disable mapper'));
    assert.ok(!conflict.ui_text.includes('Disable at startup'));
    const leftover = await scenario('remote-startup', remoteButton, [], 90, {
      LUMA_TEST_MAPPER: 'blocked',
    });
    assert.ok(leftover.ui_text.includes('Previous mapper startup detected'));
    assert.ok(leftover.ui_text.includes('Disable at startup'));
    assert.ok(!leftover.ui_text.includes('Check again'));
    const paused = await scenario('remote-paused', `${remoteButton},enter,down,enter`, [], 110, {
      LUMA_TEST_MAPPER: 'inputhook',
    });
    assert.ok(paused.ui_text.includes('Restart your TV'));
    assert.ok(paused.ui_text.includes('Check again'));
    assert.ok(paused.ui_text.includes('Restore at startup'));
    assert.deepEqual(paused.focus, { Choice: 1 });
    assert.ok(paused.ui_text.some((line) => line.includes('Fully restart')));
    const inactive = await scenario('remote-inactive', remoteButton, [], 90, {
      LUMA_TEST_MAPPER: 'inactive',
    });
    assert.ok(inactive.ui_text.includes('Start mapper'));
    assert.ok(!inactive.ui_text.includes('Settings'));
    assert.ok(!conflict.ui_text.includes('Set up mapper'));
    assert.ok(!conflict.ui_text.includes('Open Luma with'));
    const setupRemote = `${remoteButton},enter`;
    const firstRemote = await scenario('mapper-first', setupRemote);
    assert.ok(firstRemote.ui_text.includes('Press a button to continue'));
    const mappedHome = await scenario('mapper-home', setupRemote + ',button:home', [], 125);
    const irHome = await scenario('mapper-ir', setupRemote + ',button:ir:home', [], 125);
    assert.ok(mappedHome.ui_text.includes('Single press'));
    assert.ok(mappedHome.ui_text.some((line) => line.includes('773')));
    assert.deepEqual(irHome.ui_text, mappedHome.ui_text);
    const manual = await scenario('mapper-ir-manual', setupRemote + ',button:ir:ok', [], 145);
    assert.ok(manual.ui_text.includes('Choose a button by name'));
    assert.ok(manual.ui_text.includes('OK'));
    const skipped = await scenario('mapper-ir-cancel', setupRemote + ',button:ir:back', [], 110);
    assert.ok(skipped.ui_text.includes('Map button'));
    const irBusy = await scenario('mapper-ir-busy', setupRemote + ',button:ir_busy', [], 110);
    assert.ok(irBusy.ui_text.includes('Another app is using the remote'));
    const retryRemote = await scenario(
      'mapper-retry',
      setupRemote + ',button:timeout,enter,button:blue',
      [],
      125,
    );
    assert.ok(retryRemote.ui_text.includes('Blue'));
    const running = `${setupRemote},button:back,up,up,up,up`;
    const mapper = await scenario('button-mapper', running);
    assert.ok(mapper.ui_text.includes('Open Luma with'));
    assert.deepEqual(
      mapper.ui_text.filter((line) =>
        [
          'Open Luma with',
          'Open App Switcher with',
          'Open Quick Settings with',
          'Open Advanced Settings with',
          'Map button',
          'Choose by name',
          'Settings',
        ].includes(line),
      ),
      [
        'Open Luma with',
        'Open App Switcher with',
        'Open Quick Settings with',
        'Open Advanced Settings with',
        'Map button',
        'Settings',
      ],
    );
    assert.ok(!mapper.ui_text.includes('Button Mapper'));
    const remotePicker = await scenario('remote-button', `${running},right,down`);
    assert.equal(remotePicker.subpage, 'RemoteShortcut');
    assert.deepEqual(remotePicker.focus, { Choice: 1 });
    assert.ok(remotePicker.ui_text.includes('Netflix'));
    assert.ok(!remotePicker.ui_text.includes('IR remote input'));
    const homePicker = await scenario('remote-home', running + ',right' + ',down'.repeat(11));
    assert.deepEqual(homePicker.focus, { Choice: 11 });
    assert.ok(homePicker.ui_text.includes('Home'));
    const switcherPicker = await scenario('remote-switcher', `${running},down,right`);
    assert.equal(switcherPicker.subpage, 'SwitcherShortcut');
    assert.deepEqual(switcherPicker.focus, { Choice: 1 });
    const savedSwitcher = await scenario(
      'remote-switcher-saved',
      `${running},down,enter,down,enter`,
    );
    assert.equal(savedSwitcher.subpage, null);
    assert.deepEqual(savedSwitcher.focus, { Setting: 21 });
    assert.ok(savedSwitcher.ui_text.includes('Back (Double press)'));
    const quickPicker = await scenario('remote-quick', `${running},down,down,right`);
    assert.equal(quickPicker.subpage, 'QuickShortcut');
    assert.deepEqual(quickPicker.focus, { Choice: 0 });
    assert.ok(quickPicker.ui_text.includes('Settings (Single press)'));
    const advancedPicker = await scenario('remote-advanced', `${running},down,down,down,right`);
    assert.equal(advancedPicker.subpage, 'AdvancedShortcut');
    assert.deepEqual(advancedPicker.focus, { Choice: 0 });
    const buttonMapper = `${running},down,down,down,down`;
    // The fresh mapper lists its Back binding between Map button and Settings.
    const mapperSettings = buttonMapper + ',down,down,right';
    const nested = await scenario('button-mapper-navigation', `${mapperSettings},left`);
    assert.equal(nested.subpage, null);
    assert.deepEqual(nested.focus, { Choice: 0 });
    assert.ok(nested.ui_text.includes('Map button'));
    const pointer = await scenario('mapper-pointer', mapperSettings + ',enter', [], 150);
    assert.ok(pointer.ui_text.includes('Magic Remote pointer'));
    assert.ok(pointer.ui_text.includes('Off'));
    assert.ok(!pointer.ui_text.includes('Mapper running'));
    assert.ok(!pointer.ui_text.includes('IR remote input'));
    assert.ok(!pointer.ui_text.includes('The mapper runs locally on this TV.'));
    assert.ok(!pointer.ui_text.includes('Settings'));
    const backup = await scenario(
      'mapper-backup',
      mapperSettings + ',down,down,right,enter,down,enter',
      [],
      180,
    );
    assert.ok(backup.ui_text.includes('Mappings imported'));
    assert.ok(!backup.ui_text.includes('Cancel'));
    assert.deepEqual(backup.focus, { Choice: 1 });
    const waiting = await scenario('button-mapper-listening', `${buttonMapper},enter`);
    assert.ok(waiting.ui_text.includes('Press a button to continue'));
    assert.ok(waiting.ui_text.includes('OK · Choose by name    Back · Cancel'));
    assert.ok(!waiting.ui_text.includes('Close'));
    assert.ok(!waiting.ui_text.includes('Red'));
    const blue = await scenario('button-mapper-blue', `${buttonMapper},enter,button:blue`);
    assert.ok(blue.ui_text.some((line) => line.includes('401')));
    assert.ok(blue.ui_text.some((line) => line.includes('Blue')));
    assert.ok(blue.ui_text.includes('Single press'));
    assert.equal(blue.ui_text.filter((line) => line === 'Not set').length, 3);
    const picker = await scenario('mapper-actions', `${buttonMapper},enter,button:blue,right`);
    assert.ok(!picker.ui_text.includes('Basic'));
    assert.ok(picker.ui_text.includes('Open an app'));
    assert.ok(picker.ui_text.includes('Devices & automation'));
    assert.ok(picker.ui_text.includes('Advanced'));
    assert.ok(!picker.ui_text.includes('Open an app with parameters'));
    const launchEditor = await scenario(
      'mapper-launch-parameters',
      `${buttonMapper},enter,button:blue,right,down,down,down,down,down,down,right,right,right`,
      [],
      160,
    );
    for (const label of ['Launch parameters (JSON)', 'Save action', 'Test action'])
      assert.ok(launchEditor.ui_text.includes(label));
    const save = `${buttonMapper},enter,button:blue,right,right,enter`;
    const mapperSaved = await scenario('mapper-app', save, [], 150);
    assert.deepEqual(
      mapperSaved.ui_text.filter((line) => line.includes('Blue')),
      ['Blue'],
    );
    assert.ok(!mapperSaved.ui_text.some((line) => line.includes('Undo')));
    assert.ok(mapperSaved.ui_text.some((line) => line.startsWith('Opens ')));
    const mapperRestored = await scenario(
      'mapper-restore',
      save + ',right,down,down,down,down,enter',
      [],
      190,
    );
    assert.ok(!mapperRestored.ui_text.includes('Blue'));
    assert.ok(mapperRestored.ui_text.includes('Map button'));
    const copy = await scenario(
      'button-mapper-copy',
      `${buttonMapper},enter,button:red,right,down,right,enter,button:green`,
      [],
      150,
    );
    assert.ok(copy.ui_text.includes('Red'));
    assert.ok(copy.ui_text.includes('Acts like Green'));
    const mapped = await scenario(
      'button-mapper-existing',
      `${buttonMapper},enter,button:red,right,down,right,enter,button:green,right`,
      [],
      160,
    );
    assert.deepEqual(mapped.focus, { Choice: 0 });
    assert.deepEqual(
      mapped.ui_text.filter((line) =>
        [
          'Single press',
          'Long press',
          'Double press',
          'App rules',
          'Restore default action',
        ].includes(line),
      ),
      ['Single press', 'Long press', 'Double press', 'App rules', 'Restore default action'],
    );
    assert.equal(mapped.ui_text.filter((line) => line === 'Acts like Green').length, 1);
    const ruleApps = buttonMapper + ',enter,button:blue' + ',down'.repeat(6) + ',right,right';
    const search = ruleApps + ',up,type:NeTf,click:1480:725';
    const matches = await scenario('mapper-search', search, [], 155);
    assert.ok(matches.ui_text.includes('Netflix'));
    assert.ok(!matches.ui_text.includes('Apple TV'));
    const emptyApps = await scenario(
      'mapper-empty',
      ruleApps + ',up,type:qzx,click:1480:725',
      [],
      155,
    );
    assert.equal(emptyApps.focus, 'MapperSearch');
    assert.ok(emptyApps.ui_text.includes('No matching apps'));
    const returned = await scenario('mapper-return', search + ',enter,back', [], 165);
    assert.ok(returned.ui_text.includes('Search apps · NeTf'));
    assert.deepEqual(returned.focus, { Choice: 0 });

    const resetIconsRow = `${textRenderingRow},down,down`;
    const tvInputRow = `${resetIconsRow},down`;
    const quitRow = `${tvInputRow},down`;
    const system = await scenario('system-settings', quitRow);
    assert.ok(!system.ui_text.includes('Open Luma with'));
    assert.ok(!system.ui_text.includes('Button Mapper'));
    assert.deepEqual(system.focus, { Setting: 5 });
    assert.ok(system.ui_text.includes('Refresh apps & inputs'));
    assert.ok(!system.ui_text.includes('Luma update'));
    assert.ok(system.ui_text.includes('Quit app'));
    assert.ok(system.ui_text.includes('Text rendering'));
    assert.ok(system.ui_text.includes('Reset icon cache'));
    assert.ok(system.ui_text.includes('Attributions'));
    const attributionPage = `${quitRow},down,enter`;
    const credits = await scenario('attributions', attributionPage);
    assert.equal(credits.subpage, 'Attributions');
    assert.equal(credits.focus, 'AttributionText');
    assert.ok(credits.ui_text.some((text) => text.startsWith('Luma — acknowledgements')));
    const creditsBottom = await scenario(
      'attributions-bottom',
      `${attributionPage},${Array(50).fill('down').join(',')}`,
      [],
      360,
    );
    assert.ok(creditsBottom.scroll > 0);
    assert.ok(creditsBottom.ui_text.some((text) => text.startsWith('Thank you')));
    assert.deepEqual(creditsBottom.preferences, system.preferences);
    const creditsBack = await scenario('attributions-back', `${attributionPage},down,back`);
    assert.equal(creditsBack.subpage, null);
    assert.equal(creditsBack.focus, 'Attributions');
    const resetIcons = await scenario('reset-icon-cache', `${resetIconsRow},enter`);
    assert.deepEqual(resetIcons.focus, { Setting: 9 });
    assert.deepEqual(resetIcons.preferences, system.preferences);
    // System rows draw their value immediately after the title. Check each
    // toggle independently so unrelated switches cannot satisfy the assertion.
    const assertToggle = (screen, title, expected) => {
      const index = screen.ui_text.indexOf(title);
      assert.notEqual(index, -1, `Missing System control: ${title}`);
      assert.equal(screen.ui_text[index + 1], expected, title);
    };
    // Desktop previews keep the registration in memory, so the row can be toggled safely.
    const tvInput = await scenario('tv-input', `${tvInputRow},enter`);
    assert.deepEqual(tvInput.focus, { Setting: 18 });
    for (const screen of [system, tvInput]) {
      assertToggle(screen, 'Notifications', 'On');
      assertToggle(screen, 'Show What’s new updates', 'On');
    }
    const tvInputTitle = 'Show as TV input (older webOS versions)';
    assertToggle(system, tvInputTitle, 'Off');
    assertToggle(tvInput, tvInputTitle, 'On');
    const updatePreview = await scenario('update-preview', systemPage, [
      '--test-update-version',
      '99.0.0',
    ]);
    assert.equal(updatePreview.focus, 'InstallUpdate');
    assert.ok(updatePreview.ui_text.includes('Update available'));
    assert.ok(updatePreview.ui_text.some((label) => label.includes('Latest: 99.0.0')));
    assert.ok(updatePreview.ui_text.includes('Install 99.0.0'));
    const migration = await scenario('v4-upgrade-confirmation', `${systemPage},enter`, [
      '--test-update-version',
      '4.0.0',
    ]);
    assert.equal(migration.focus, 'CloseDialog');
    assert.ok(migration.ui_text.includes('Before upgrading to Luma v4'));
    assert.ok(migration.ui_text.includes('I understand'));
    const migrationClosed = await scenario('v4-upgrade-closed', `${systemPage},enter,enter`, [
      '--test-update-version',
      '4.0.0',
    ]);
    assert.equal(migrationClosed.focus, 'InstallUpdate');
    assert.ok(!migrationClosed.ui_text.includes('Before upgrading to Luma v4'));
    const afterUpdatePreview = await scenario('update-preview-cleared', systemPage);
    assert.equal(afterUpdatePreview.focus, 'CheckUpdates');
    assert.ok(!afterUpdatePreview.ui_text.includes('Update available'));
    const currentVersion = JSON.parse(
      await fs.readFile(path.join(root, 'package.json'), 'utf8'),
    ).version;
    const latestPreview = await scenario('update-current-preview', `${systemPage},enter`, [
      '--test-update-version',
      currentVersion,
    ]);
    assert.equal(latestPreview.focus, 'CheckUpdates');
    assert.equal(latestPreview.update_status, 'checked');
    assert.equal(latestPreview.available_update, null);
    assert.ok(latestPreview.ui_text.includes('No newer version found'));
    assert.ok(latestPreview.ui_text.includes('Check again'));
    assert.ok(latestPreview.ui_text.includes(`Current version: ${currentVersion}`));
    assert.ok(!latestPreview.ui_text.some((label) => label.startsWith('Luma v')));
    const textRenderingFocus = await scenario('text-rendering-focus', textRenderingRow);
    assert.deepEqual(textRenderingFocus.focus, { Setting: 7 });
    assert.equal(textRenderingFocus.subpage, null);
    const textOptions = `${textRenderingRow},enter`;
    const textRendering = await scenario('text-rendering-options', textOptions);
    assert.equal(textRendering.subpage, 'TextRendering');
    assert.deepEqual(textRendering.focus, { Choice: 0 });
    assert.ok(textRendering.ui_text.includes('MSAA (default)'));
    assert.ok(textRendering.ui_text.includes('Analytic'));
    assert.ok(textRendering.ui_text.includes('Restart Luma to apply changes.'));
    const analyticSaved = await scenario('text-rendering-saved', `${textOptions},down,enter`);
    assert.equal(analyticSaved.preferences.text_rendering, 'analytic');
    assert.deepEqual(analyticSaved.focus, { Setting: 7 });
    assert.equal(
      analyticSaved.render.text_rendering.mode,
      'msaa',
      'Mode changes apply next launch',
    );
    const analytic = await scenario('text-rendering-analytic', 'home,down');
    assert.equal(analytic.render.text_rendering.mode, 'analytic');
    assert.equal(analytic.render.text_rendering.embolden, 0.25);
    assert.equal(analytic.render.last_presented.multisample_samples, 0);
    const msaaSaved = await scenario('text-rendering-msaa-saved', `${textOptions},up,enter`);
    assert.equal(msaaSaved.preferences.text_rendering, 'msaa');
    const msaa = await scenario('text-rendering-msaa', 'home,down');
    assert.equal(msaa.render.text_rendering.mode, 'msaa');
    assert.equal(msaa.render.text_rendering.embolden, 0);
    // Companion HTTP writes are covered by loopback Rust tests. Seed its persisted result
    // here to exercise Configure on a placed endpoint.
    const beforeShortcut = JSON.parse(await fs.readFile(preferences, 'utf8'));
    await fs.writeFile(
      preferences,
      JSON.stringify({
        ...beforeShortcut,
        endpoints: [
          {
            id: 'custom.sandmann',
            title: 'Sandmann',
            url: 'http://127.0.0.1:9/api/webhook/luma',
            method: 'POST',
          },
        ],
        favorites: [...beforeShortcut.favorites, 'custom.sandmann'],
      }),
    );
    const shortcutHome = await scenario('shortcut-home', 'home');
    assert.ok(shortcutHome.ui_text.includes('Sandmann'));
    const { column, row } = shortcutHome.preferences.endpoint_positions[0].position;
    const shortcutsPage = `${widgetsPage},down${',right'.repeat(column)}${',down'.repeat(row)},enter,enter${',down'.repeat(5)}`;
    const shortcut = await scenario('shortcut-settings', shortcutsPage);
    assert.equal(shortcut.focus, 'TileEditor');
    assert.ok(shortcut.ui_text.includes('Invoke Endpoint'));
    assert.deepEqual(shortcut.preferences.endpoints, [
      {
        id: 'custom.sandmann',
        title: 'Sandmann',
        url: 'http://127.0.0.1:9/api/webhook/luma',
        method: 'POST',
      },
    ]);
    assert.ok(!shortcut.preferences.favorites.includes('custom.sandmann'));
    assert.ok(!shortcut.inventory.some((app) => app.id === 'custom.sandmann'));
    assert.equal(shortcut.preferences.endpoint_positions[0].enabled, true);
    assert.ok(shortcut.ui_text.includes('Edit on phone or computer'));
    assert.ok(shortcut.ui_text.includes('Sandmann'));
    assert.ok(
      !shortcut.ui_text.includes('Type names and addresses there instead of with the remote'),
    );
    assert.ok(!shortcut.ui_text.includes('Add shortcut'));
    assert.ok(shortcut.ui_text.includes('Request method'));
    const tileEditorOpen = `${shortcutsPage},enter,await-tile-editor`;
    const tileEditor = await scenario('tile-editor', tileEditorOpen);
    assert.equal(tileEditor.modal, true);
    assert.equal(tileEditor.focus, 'CloseDialog');
    assert.ok(tileEditor.ui_text.includes('Edit on phone or computer'));
    assert.ok(tileEditor.ui_text.includes('Scan this QR code'));
    assert.ok(tileEditor.ui_text.some((text) => text.startsWith('Keep this window open while')));
    assert.ok(
      tileEditor.ui_text.some((text) =>
        /^http:\/\/127\.0\.0\.1:\d+\/[1-9A-HJ-NP-Za-km-z]{8}$/.test(text),
      ),
    );
    const tileEditorClosed = await scenario('tile-editor-closed', `${tileEditorOpen},back`);
    assert.equal(tileEditorClosed.modal, false);
    assert.equal(tileEditorClosed.focus, 'TileEditor');
    const removed = await scenario('shortcut-removed', `${shortcutsPage},down,enter,down,enter`);
    assert.deepEqual(removed.focus, { WidgetCell: row * 6 + column });
    assert.equal(removed.subpage, null);
    assert.deepEqual(removed.preferences.endpoints, []);
    assert.ok(!removed.preferences.favorites.includes('custom.sandmann'));
    assert.ok(!removed.inventory.some((app) => app.id === 'custom.sandmann'));
    // Favourites stay inside their glass card: the space beside it is no pointer target.
    const edgeFavorites = [
      'netflix',
      'youtube.leanback.v4',
      'com.apple.appletv',
      'com.disney.disneyplus-prod',
      'amazon',
      'com.arte.tv',
      'de.zdf.app.zdfm3',
      'ard.mediathek',
      'plex',
    ];
    await fs.writeFile(
      preferences,
      JSON.stringify({ favorites: edgeFavorites, show_weather: false }),
    );
    const edgeRight = await scenario('favorites-edge-right', 'home,click:1880:884');
    assert.notDeepEqual(edgeRight.focus, { App: edgeFavorites[6] });
    assert.equal(edgeRight.home_scroll, 0, 'Clicking beside the card must not scroll it');
    const edgeLeft = await scenario(
      'favorites-edge-left',
      `home,${Array(6).fill('right').join(',')},click:40:884`,
    );
    assert.deepEqual(edgeLeft.focus, { App: edgeFavorites[6] });
    assert.ok(
      Math.abs(edgeLeft.home_scroll - 296.4) < 0.01,
      'Clicking beside the card keeps the strip position',
    );
    await fs.writeFile(preferences, JSON.stringify({ show_weather: false }));
    // The gradient cycles On -> Subtle -> Off.
    const gradientSubtle = await scenario(
      'wallpaper-gradient-subtle',
      `${backgroundsPage},up,right,enter`,
    );
    assert.equal(gradientSubtle.focus, 'WallpaperGradient');
    assert.equal(gradientSubtle.preferences.wallpaper_gradient, true);
    assert.equal(gradientSubtle.preferences.subtle_photo_gradient, true);
    assert.ok(gradientSubtle.ui_text.includes('Subtle'));
    const gradientDisabled = await scenario(
      'wallpaper-gradient-disabled',
      `${backgroundsPage},up,right,enter`,
    );
    assert.equal(gradientDisabled.focus, 'WallpaperGradient');
    assert.equal(gradientDisabled.preferences.wallpaper_gradient, false);
    assert.ok(gradientDisabled.ui_text.includes('Gradient'));
    const gradientRestored = await scenario('wallpaper-gradient-restored', 'home,down');
    assert.equal(gradientRestored.preferences.wallpaper_gradient, false);
    const gradientEnabled = await scenario(
      'wallpaper-gradient-enabled',
      `${backgroundsPage},up,right,enter`,
    );
    assert.equal(gradientEnabled.preferences.wallpaper_gradient, true);
    assert.equal(gradientEnabled.preferences.subtle_photo_gradient, false);
    const cycleEnabled = await scenario(
      'wallpaper-cycle-enabled',
      `${backgroundsPage},up,right,right,enter,down,down,enter`,
    );
    assert.equal(cycleEnabled.subpage, null);
    assert.equal(cycleEnabled.focus, 'WallpaperCycle');
    assert.equal(cycleEnabled.preferences.wallpaper_cycle, true);
    assert.equal(cycleEnabled.preferences.wallpaper_interval_minutes, 5);
    assert.ok(cycleEnabled.ui_text.includes('5 min'));
    assert.ok(cycleEnabled.ui_text.includes('Rotation'));
    const cycledAfterRestart = await scenario('wallpaper-cycle-restart', 'down');
    assert.equal(
      cycledAfterRestart.preferences.background,
      customId,
      'enabled rotation advances to the next wallpaper when Luma restarts',
    );
    const cycleDisabled = await scenario(
      'wallpaper-cycle-disabled',
      `${backgroundsPage},up,right,right,enter,up,up,enter`,
    );
    assert.equal(cycleDisabled.preferences.wallpaper_cycle, false);
    assert.ok(cycleDisabled.ui_text.includes('Rotation'));
    for (const column of [0, 1, 2, 3, 4]) {
      await fs.writeFile(
        preferences,
        JSON.stringify({
          weather_position: { column, row: 1 },
          greeting_position: { column: 0, row: 0 },
        }),
      );
      const widgets = await scenario(`widgets-weather-column-${column}`, 'home');
      assert.equal(widgets.preferences.weather_position.column, column);
      assert.equal(widgets.ui_text.includes('Weather'), true);
      assert.equal(
        widgets.ui_text.some((label) => label.startsWith('Good ')),
        true,
      );
    }
    await fs.writeFile(preferences, '{}');
    const greetingPage = `${widgetsPage},down,enter,enter`;
    const greetingConfig = await scenario('widget-configure', greetingPage);
    assert.equal(greetingConfig.subpage, 'Greeting');
    assert.equal(greetingConfig.focus, 'DateToggle');
    assert.ok(!greetingConfig.ui_text.includes('Show widget'));
    const positioned = await scenario(
      'widget-position-setting',
      `${widgetsPage},down,enter,down,enter,down,down,enter`,
    );
    assert.deepEqual(positioned.preferences.greeting_position, { column: 0, row: 2 });
    assert.deepEqual(positioned.focus, { WidgetCell: 12 });
    await fs.writeFile(preferences, '{}');
    const removedWidget = await scenario(
      'widget-remove',
      `${widgetsPage},down,enter,down,down,enter`,
    );
    assert.equal(removedWidget.preferences.show_greeting, false);
    assert.deepEqual(removedWidget.focus, { WidgetCell: 0 });
    const addFlow = `${widgetsPage},enter,enter`;
    const cancelledAdd = await scenario('widget-add-cancel', `${addFlow},back`);
    assert.equal(cancelledAdd.preferences.show_greeting, false);
    const added = await scenario('widget-add-save', `${addFlow},down,down,enter`);
    assert.equal(added.preferences.show_greeting, true);
    assert.deepEqual(added.preferences.greeting_position, { column: 0, row: 2 });
    const resetWidgets = await scenario('widget-reset-defaults', `${widgetsPage},left,enter`);
    assert.equal(resetWidgets.focus, 'WidgetReset');
    assert.deepEqual(resetWidgets.preferences.greeting_position, { column: 0, row: 0 });
    assert.deepEqual(resetWidgets.preferences.weather_position, { column: 0, row: 1 });
    assert.equal(resetWidgets.preferences.show_greeting, true);
    assert.equal(resetWidgets.preferences.show_weather, true);
    await fs.writeFile(preferences, JSON.stringify({ show_weather: false }));
    const overnight = await scenario('greeting-overnight', 'home', [
      '--time',
      '2026-10-22T02:00:00+02:00',
    ]);
    assert.ok(overnight.ui_text.includes('Welcome back.'));
    assert.ok(!overnight.ui_text.includes('One more moment.'));
    const personalized = await scenario(
      'greeting-personalized',
      `${greetingPage},down,down,enter,type:Ana,back,home`,
      ['--time', '2026-10-22T02:00:00+02:00'],
    );
    assert.equal(personalized.preferences.greeting_name, 'Ana');
    assert.ok(personalized.ui_text.includes('Welcome back, Ana.'));
    const greetingRestart = await scenario('greeting-restart', 'home', [
      '--time',
      '2026-10-22T09:00:00+02:00',
    ]);
    assert.ok(greetingRestart.ui_text.includes('Good morning, Ana.'));
    const greetingOptions = await scenario('greeting-name-options', greetingPage);
    assert.ok(greetingOptions.ui_text.includes('Name'));
    assert.ok(greetingOptions.ui_text.includes('Clear name'));
    assert.ok(greetingOptions.ui_text.includes('Ana'));
    const clearedGreeting = await scenario(
      'greeting-cleared',
      `${greetingPage},down,down,down,enter,home`,
      ['--time', '2026-10-22T09:00:00+02:00'],
    );
    assert.equal(clearedGreeting.preferences.greeting_name, '');
    assert.ok(clearedGreeting.ui_text.includes('Good morning.'));
    await fs.writeFile(
      preferences,
      JSON.stringify({
        web_access: true,
        guest_wifi: true,
        guest_wifi_ssid: 'Luma Guest',
        guest_wifi_password: 'sample-password',
        reduced_motion: true,
      }),
    );
    const controlCenterPage = 'settings,down,right';
    const controlCenter = await scenario('control-center', controlCenterPage);
    assert.deepEqual(controlCenter.focus, { Setting: 17 });
    assert.ok(controlCenter.ui_text.includes('Device Pairing'));
    const controlMenu = 'home,up,right,right,enter';
    const tiles = await scenario('control-center-tiles', controlMenu);
    assert.ok(!tiles.ui_text.includes('Guest Wi-Fi'));
    assert.ok(!tiles.ui_text.includes('Device Pairing'));
    const wifi = await scenario('guest-wifi-dialog', `${controlMenu},down,left,enter`);
    assert.equal(wifi.focus, 'CloseDialog');
    assert.ok(wifi.ui_text.includes('Luma Guest'));
    assert.ok(!wifi.ui_text.includes('sample-password'));
    assert.ok(!wifi.ui_text.some((label) => label.startsWith('WIFI:T:')));
    const wifiBack = await scenario('guest-wifi-back', `${controlMenu},down,left,enter,back`);
    assert.equal(wifiBack.focus, 'GuestWifiShortcut');
    assert.equal(wifiBack.page, 'Home');
    const wifiSettings = await scenario('guest-wifi-settings', `${controlCenterPage},down,enter`);
    assert.equal(wifiSettings.subpage, 'GuestWifi');
    assert.ok(wifiSettings.ui_text.includes('Network name'));
  }
  await fs.writeFile(preferences, connectedPrefs);
  await writeConnectedCredentials();
  if (selected('discover')) {
    const discover = await scenario('discover', 'discover', [], 45);
    assert.equal(discover.modal, true);
    assert.equal(discover.discovery.scenario, 'Ready');
    assert.deepEqual(discover.focus, { DiscoverItem: 'jellyfin-movie' });
    for (const label of [
      'Jellyfin',
      'Immich',
      'YouTube',
      'The Matrix',
      'Sunset over the lake',
      'Rust on the LG TV',
    ]) {
      assert.ok(discover.ui_text.includes(label), `discover should show ${label}`);
    }
    const discoverDetail = await scenario('discover-detail', 'discover,enter', [], 45);
    assert.deepEqual(discoverDetail.focus, { DiscoverApp: 'org.litefin.app' });
    assert.ok(discoverDetail.ui_text.includes('Direct play'));
    assert.ok(discoverDetail.ui_text.includes('App only'));
    assert.ok(discoverDetail.ui_text.includes('Opens selected item'));
    assert.ok(discoverDetail.ui_text.includes('Opens app only (no item handoff)'));
    assert.ok(discoverDetail.ui_text.includes('Default'));
    const discoverChoose = await scenario('discover-choose', 'discover,enter,down,enter', [], 45);
    assert.equal(discoverChoose.discovery_launch.app_id, 'org.jellyfin.webos');
    assert.deepEqual(discoverChoose.discovery_launch.request, {
      app_id: 'org.jellyfin.webos',
      params: {},
    });
    assert.equal(discoverChoose.discovery.launcher.requests.length, 1);
    assert.equal(
      discoverChoose.preferences.discovery_preferred_apps['jellyfin:jellyfin-movie'],
      'org.jellyfin.webos',
    );
    const discoverRemembered = await scenario('discover-remembered', 'discover,enter', [], 45);
    assert.deepEqual(discoverRemembered.focus, { DiscoverApp: 'org.jellyfin.webos' });
    assert.ok(discoverRemembered.ui_text.includes('Preferred'));
    await fs.writeFile(preferences, connectedPrefs);
    const discoverScroll = await scenario(
      'discover-scroll',
      'discover,right,right,right,right,right',
      [],
      45,
    );
    assert.deepEqual(discoverScroll.focus, { DiscoverItem: 'jellyfin-extra-3' });
    const discoverYoutube = await scenario(
      'discover-youtube',
      'discover,right,down,down,enter,enter',
      [],
      45,
    );
    assert.equal(discoverYoutube.discovery_launch.app_id, 'youtube.leanback.v4');
    assert.deepEqual(discoverYoutube.discovery_launch.request.params, {
      contentTarget: 'v=dQw4w9WgXcQ',
    });
    await fs.writeFile(preferences, connectedPrefs);
    for (const [name, action, expected] of [
      ['discover-loading', 'discover:loading', 'Loading content…'],
      ['discover-empty', 'discover:empty', 'Nothing to discover yet'],
      ['discover-missing-artwork', 'discover:missing-artwork', 'Artwork unavailable'],
      ['discover-provider-error', 'discover:error', 'Provider unavailable'],
      ['discover-no-compatible', 'discover:no-compatible,enter', 'No compatible app installed'],
    ]) {
      const result = await scenario(name, action, [], 45);
      assert.ok(result.ui_text.includes(expected), `${name} should show ${expected}`);
    }
  }
  await fs.writeFile(preferences, connectedPrefs);
  await writeConnectedCredentials();
  if (selected('jellyfin')) {
    const jellyfinArgs = [];
    const contentPage = 'settings,down,down,down,down,enter';
    const jellyfinPage = `${contentPage},enter`;
    const contentList = await scenario('content-list', contentPage, jellyfinArgs);
    assert.equal(contentList.focus, 'ContentJellyfin');
    for (const label of ['Content', 'Jellyfin', 'Connected']) {
      assert.ok(contentList.ui_text.includes(label), `content list should show ${label}`);
    }
    const jellyfin = await scenario('jellyfin-settings', jellyfinPage, jellyfinArgs);
    assert.equal(jellyfin.subpage, 'Jellyfin');
    assert.equal(jellyfin.focus, 'JellyfinPlayback');
    for (const label of [
      'Playback app',
      'App only',
      'Opens app only (no item handoff)',
      'Home rows',
      'Continue Watching',
      'Next Up',
      'Recently Added',
      'Sign out',
      'Change server',
    ]) {
      assert.ok(jellyfin.ui_text.includes(label), `Jellyfin settings should show ${label}`);
    }
    assert.ok(jellyfin.ui_text.some((line) => line.includes('Smoke Jellyfin')));
    assert.ok(jellyfin.ui_text.some((line) => line.includes('Smoke account')));
    // Playback compatibility uses the actual installed inventory (demo has Jellyfin
    // for webOS only), never the review-build mock fixture's Litefin entry.
    const playbackFirst = await scenario(
      'jellyfin-playback-first',
      `${jellyfinPage},enter`,
      jellyfinArgs,
    );
    assert.equal(playbackFirst.preferences.jellyfin_playback_app, 'org.jellyfin.webos');
    assert.ok(!playbackFirst.ui_text.includes('Litefin'));
    const playbackSecond = await scenario(
      'jellyfin-playback-second',
      `${jellyfinPage},enter`,
      jellyfinArgs,
    );
    assert.equal(playbackSecond.preferences.jellyfin_playback_app, 'org.jellyfin.webos');
    assert.ok(playbackSecond.ui_text.includes('Opens app only (no item handoff)'));
    await fs.writeFile(preferences, connectedPrefs);

    // Extra frames let the 350 ms Home backdrop crossfade settle before capture.
    const homeFeed = await scenario('home-feed', 'home,await-jellyfin,down', jellyfinArgs, 300);
    assert.equal(homeFeed.page, 'Apps');
    assert.deepEqual(homeFeed.focus, { HomeRowItem: [0, 'jellyfin-episode'] });
    assert.ok(homeFeed.scroll >= 0);
    assert.ok(homeFeed.ui_text.includes('Jellyfin · Continue Watching'));
    assert.ok(homeFeed.ui_text.includes('The Bear'));
    assert.ok(!homeFeed.ui_text.includes('See all apps'));
    assert.equal(homeFeed.render.capture.glass_backdrop_sampling, true);
    assert.equal(homeFeed.content_library_active, true);
    assert.equal(homeFeed.content_row_counts[2], 2);
    assert.ok(jellyfinLibraryHits.thumb > 0, 'Home cards should request 16:9 Thumb art');
    assert.ok(
      jellyfinLibraryHits.resume > 0 &&
        jellyfinLibraryHits.next_up > 0 &&
        jellyfinLibraryHits.recent > 0,
    );
    const homeRecentGrouped = await scenario(
      'home-recent-grouped',
      'home,await-jellyfin,down,down,down',
      jellyfinArgs,
      300,
    );
    assert.deepEqual(homeRecentGrouped.focus, {
      HomeRowItem: [2, 'season-bear-1'],
    });
    assert.ok(homeRecentGrouped.ui_text.includes('The Bear'));
    assert.ok(homeRecentGrouped.ui_text.includes('S1'));
    assert.equal(homeRecentGrouped.content_row_counts[2], 2);
    const homeFeedDeep = await scenario(
      'home-feed-deep',
      'home,await-jellyfin,down,down,down,down',
      jellyfinArgs,
      260,
    );
    assert.ok(homeFeedDeep.page === 'Apps');
    assert.ok(homeFeedDeep.scroll > 0);
    assert.match(Object.keys(homeFeedDeep.focus)[0], /^App$/);
    const homeFeedBack = await scenario(
      'home-feed-back',
      'home,await-jellyfin,down,down,down,down,back',
      jellyfinArgs,
      260,
    );
    assert.deepEqual(homeFeedBack.focus, { App: 'netflix' });
    assert.equal(homeFeedBack.page, 'Home');
    // With no saved preference, selecting a Jellyfin card opens the details/chooser
    // without any app-only confirmation modal.
    const contentDetail = await scenario(
      'jellyfin-content-detail',
      'home,await-jellyfin,down,enter,await-jellyfin',
      jellyfinArgs,
      320,
    );
    assert.equal(contentDetail.modal, true);
    assert.deepEqual(contentDetail.content_detail, { row: 0, item_id: 'jellyfin-episode' });
    assert.deepEqual(contentDetail.focus, { ContentApp: 'org.jellyfin.webos' });
    assert.ok(contentDetail.ui_text.includes('The Bear'));
    assert.ok(contentDetail.ui_text.some((line) => line.includes('Jellyfin')));
    assert.ok(contentDetail.ui_text.includes('Open with'));
    assert.ok(contentDetail.ui_text.includes('App only'));
    assert.ok(contentDetail.ui_text.includes('Opens app only (no item handoff)'));
    assert.ok(!contentDetail.ui_text.includes('Open app only?'));
    assert.ok(!contentDetail.ui_text.includes('Cancel'));
    // Choosing the AppOnly row launches immediately and saves the single default.
    const contentLaunch = await scenario(
      'jellyfin-content-launch',
      'home,await-jellyfin,down,enter,enter',
      jellyfinArgs,
      300,
    );
    assert.equal(contentLaunch.modal, false);
    assert.deepEqual(contentLaunch.focus, { HomeRowItem: [0, 'jellyfin-episode'] });
    assert.equal(contentLaunch.preferences.jellyfin_playback_app, 'org.jellyfin.webos');

    // A saved preferred app launches directly, skipping the details/chooser screen.
    await fs.writeFile(
      preferences,
      JSON.stringify({ ...connectedJellyfin, jellyfin_playback_app: 'org.jellyfin.webos' }),
    );
    const preferredDirect = await scenario(
      'jellyfin-preferred-direct',
      'home,await-jellyfin,down,enter,await-jellyfin',
      jellyfinArgs,
      320,
    );
    assert.equal(preferredDirect.modal, false);
    assert.equal(preferredDirect.content_detail, null);
    assert.deepEqual(preferredDirect.focus, { HomeRowItem: [0, 'jellyfin-episode'] });
    assert.ok(!preferredDirect.ui_text.includes('Open with'));
    await fs.writeFile(
      preferences,
      JSON.stringify({ ...connectedJellyfin, jellyfin_playback_app: 'org.jellyfin.webos' }),
    );

    const rowsOff = await scenario(
      'jellyfin-row-toggle-off',
      `${jellyfinPage},down,down,enter`,
      jellyfinArgs,
    );
    assert.deepEqual(rowsOff.focus, { JellyfinHomeRow: 'NextUp' });
    assert.equal(rowsOff.preferences.jellyfin_home_rows.next_up, false);
    const homeRowsOff = await scenario(
      'home-rows-off',
      'home,await-jellyfin,down',
      jellyfinArgs,
      260,
    );
    assert.deepEqual(homeRowsOff.jellyfin_rows, ['Continue Watching', 'Recently Added']);
    assert.ok(!homeRowsOff.ui_text.some((line) => line.includes('Jellyfin · Next Up')));
    const rowsOn = await scenario(
      'jellyfin-row-toggle-on',
      `${jellyfinPage},down,down,enter`,
      jellyfinArgs,
    );
    assert.equal(rowsOn.preferences.jellyfin_home_rows.next_up, true);
    const homeRowsOn = await scenario(
      'home-rows-on',
      'home,await-jellyfin,down',
      jellyfinArgs,
      260,
    );
    assert.deepEqual(homeRowsOn.jellyfin_rows, ['Continue Watching', 'Next Up', 'Recently Added']);

    // A failed empty row shows a compact Retry panel; Retry restores the row and card focus.
    await fs.rm(path.join(temporary, 'jellyfin-cache.json'), { force: true });
    jellyfinNextUpFailures = 1;
    const rowError = await scenario(
      'jellyfin-row-error',
      'home,await-jellyfin,down,down',
      jellyfinArgs,
      280,
    );
    assert.equal(rowError.content_row_errors[1], 'contentRowError');
    assert.deepEqual(rowError.focus, { HomeRowRetry: 1 });
    assert.ok(rowError.ui_text.includes('Couldn’t load this row'));
    assert.ok(rowError.ui_text.includes('Try again'));
    jellyfinNextUpFailures = 1;
    const rowRetry = await scenario(
      'jellyfin-row-retry',
      'home,await-jellyfin,down,down,enter,await-jellyfin',
      jellyfinArgs,
      360,
    );
    assert.equal(rowRetry.content_row_errors[1], null);
    assert.deepEqual(rowRetry.focus, { HomeRowItem: [1, 'jellyfin-next-bear'] });
    assert.ok(rowRetry.content_row_counts[1] > 0);

    const signOutCancel = await scenario(
      'jellyfin-sign-out-cancel',
      `${jellyfinPage},down,down,down,down,enter,back`,
      jellyfinArgs,
    );
    assert.equal(signOutCancel.focus, 'JellyfinSignOut');
    assert.equal(signOutCancel.jellyfin_status, 'Connected');
    assert.equal(signOutCancel.preferences.jellyfin_signed_out, false);
    const signOutDialog = await scenario(
      'jellyfin-sign-out-dialog',
      `${jellyfinPage},down,down,down,down,enter`,
      jellyfinArgs,
    );
    assert.ok(signOutDialog.modal);
    assert.ok(signOutDialog.ui_text.includes('Sign out of Jellyfin?'));
    const signedOut = await scenario(
      'jellyfin-sign-out',
      `${jellyfinPage},down,down,down,down,enter,right,enter`,
      jellyfinArgs,
      180,
    );
    assert.equal(signedOut.focus, 'JellyfinConnect');
    assert.equal(signedOut.jellyfin_status, 'NotConnected');
    assert.deepEqual(signedOut.jellyfin_rows, []);
    assert.equal(signedOut.preferences.jellyfin_signed_out, true);
    assert.equal(signedOut.preferences.jellyfin_playback_app, 'org.jellyfin.webos');
    assert.equal(signedOut.preferences.jellyfin_home_rows.next_up, true);
    assert.equal(signedOut.preferences.jellyfin_server_url, 'http://jellyfin.local');
    assert.equal(signedOut.preferences.jellyfin_server_name, 'Smoke Jellyfin');
    assert.equal('jellyfin_account_id' in signedOut.preferences, false);
    assert.equal(signedOut.preferences.jellyfin_account_name, '');
    assert.ok(signedOut.ui_text.includes('Not connected'));
    assert.ok(signedOut.ui_text.includes('Connect Jellyfin'));
    assert.ok(signedOut.ui_text.includes('Server address'));
    assert.ok(signedOut.ui_text.includes('Use password instead'));
    const homeSignedOut = await scenario('home-signed-out', 'home', jellyfinArgs);
    assert.deepEqual(homeSignedOut.jellyfin_rows, []);
    assert.ok(!homeSignedOut.ui_text.some((line) => line.includes('Jellyfin · Continue Watching')));
    const signedOutList = await scenario('content-list-signed-out', contentPage, jellyfinArgs);
    assert.ok(signedOutList.ui_text.includes('Not connected'));
    // Unconfigured state has real server entry/auth UI, never demo Connected fallback.
    await fs.writeFile(preferences, '{}');
    const unconfiguredPage = await scenario('jellyfin-unconfigured', jellyfinPage);
    assert.equal(unconfiguredPage.jellyfin_status, 'NotConnected');
    assert.equal(unconfiguredPage.focus, 'JellyfinConnect');
    assert.deepEqual(unconfiguredPage.jellyfin_rows, []);
    assert.ok(unconfiguredPage.ui_text.includes('Not connected'));
    assert.ok(unconfiguredPage.ui_text.includes('Server address'));
    assert.ok(unconfiguredPage.ui_text.includes('Connect Jellyfin'));
    assert.ok(unconfiguredPage.ui_text.includes('Use password instead'));
    assert.ok(!unconfiguredPage.ui_text.includes('Demo Jellyfin'));
    assert.ok(!unconfiguredPage.ui_text.includes('Demo account'));
    const unconfiguredHome = await scenario('home-unconfigured', 'home');
    assert.deepEqual(unconfiguredHome.jellyfin_rows, []);
    assert.ok(
      !unconfiguredHome.ui_text.some((line) => line.includes('Jellyfin · Continue Watching')),
    );

    // Password fallback validates, warns about HTTP, signs in and masks credentials.
    await fs.rm(path.join(temporary, 'credentials'), { recursive: true, force: true });
    await fs.rm(path.join(temporary, 'jellyfin-cache.json'), { force: true });
    await fs.writeFile(
      preferences,
      JSON.stringify({
        jellyfin_server_url: 'http://jellyfin.local',
        jellyfin_server_name: 'Smoke Jellyfin',
        jellyfin_signed_out: true,
      }),
    );
    const passwordConnected = await scenario(
      'jellyfin-password-connect',
      `${jellyfinPage},down,enter,await-jellyfin,enter,type:alice,back,down,enter,type:secret,back,down,enter,right,enter,await-jellyfin`,
      ['--jellyfin-test-server', jellyfinOrigin],
      320,
    );
    assert.equal(passwordConnected.jellyfin_status, 'Connected');
    assert.equal(passwordConnected.focus, 'JellyfinPlayback');
    assert.equal(passwordConnected.preferences.jellyfin_account_name, 'Smoke Password');
    assert.equal(passwordConnected.preferences.jellyfin_server_name, 'Smoke Loopback');
    assert.equal('jellyfin_account_id' in passwordConnected.preferences, false);
    const passwordDump = JSON.stringify(passwordConnected);
    for (const secret of ['secret', 'smoke-pass-token', 'smoke-account-pass']) {
      assert.ok(!passwordDump.includes(secret), `password scenario leaked ${secret}`);
    }

    // Quick Connect through the desktop loopback test server starts from retained URL.
    await fs.rm(path.join(temporary, 'credentials'), { recursive: true, force: true });
    await fs.rm(path.join(temporary, 'jellyfin-cache.json'), { force: true });
    await fs.writeFile(
      preferences,
      JSON.stringify({
        jellyfin_server_url: 'http://jellyfin.local',
        jellyfin_server_name: 'Smoke Jellyfin',
        jellyfin_signed_out: true,
      }),
    );
    const connected = await scenario(
      'jellyfin-connect',
      `${jellyfinPage},enter,await-jellyfin,right,enter,await-jellyfin`,
      ['--jellyfin-test-server', jellyfinOrigin],
      340,
    );
    assert.equal(connected.jellyfin_status, 'Connected');
    assert.equal(connected.focus, 'JellyfinPlayback');
    assert.equal(connected.preferences.jellyfin_signed_out, false);
    assert.equal(connected.preferences.jellyfin_server_name, 'Smoke Loopback');
    assert.equal(connected.preferences.jellyfin_account_name, 'Smoke Loop');
    assert.equal('jellyfin_account_id' in connected.preferences, false);
    assert.ok(!JSON.stringify(connected).includes('smoke-account-loop'));
    assert.ok(!JSON.stringify(connected).includes('smoke-token'));
    assert.ok(!JSON.stringify(connected).includes('246810'));
    assert.deepEqual(connected.jellyfin_rows, ['Continue Watching', 'Next Up', 'Recently Added']);
    assert.ok(jellyfinLibraryHits.artwork > 0, 'real artwork endpoint should be fetched');
    const changeServer = await scenario(
      'jellyfin-change-server',
      `${jellyfinPage},down,down,down,down,down,enter,back`,
      jellyfinArgs,
    );
    assert.equal(changeServer.focus, 'JellyfinChangeServer');
    assert.equal(changeServer.jellyfin_status, 'Connected');
    assert.equal(changeServer.preferences.jellyfin_signed_out, false);
  }
  if (timings) {
    const sorted = [...scenarioTimings].sort((a, b) => b.ms - a.ms);
    await fs.writeFile(
      path.join(out, 'smoke-timings.json'),
      JSON.stringify({ groups: [...smokeGroups], scenarios: sorted }, null, 2),
    );
    console.log(
      `Smoke timings (${scenarioTimings.length} scenarios, ${Math.round(
        scenarioTimings.reduce((total, entry) => total + entry.ms, 0) / 1000,
      )}s): ${sorted
        .slice(0, 8)
        .map((entry) => `${entry.name}=${(entry.ms / 1000).toFixed(1)}s`)
        .join(', ')}`,
    );
  }
  console.log(
    `Native smoke checks passed (${scenarioTimings.length} scenarios, groups: ${[
      ...smokeGroups,
    ].join(
      ',',
    )}): rendering/alpha, navigation, persistence, SDL pointer input, DPI-aware glyphs, 1080p capture and presentation profiling.`,
  );
} finally {
  jellyfinServer?.close();
  await fs.rm(path.join(temporary, 'credentials'), { recursive: true, force: true });
  await fs.rm(temporary, { recursive: true, force: true });
}
