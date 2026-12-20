// Release/no-default-features runtime check: mock Jellyfin status, rows and discovery are gated off.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, '.build');
const binary = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'release/luma');
const assets = path.join(out, 'assets');

function run(command, args, environment = {}, allowFailure = false) {
  const result = spawnSync(command, args, {
    cwd: root,
    encoding: 'utf8',
    timeout: 180000,
    env: { ...process.env, ...environment },
  });
  if (result.error) throw result.error;
  if (!allowFailure) assert.equal(result.status, 0, `${command} failed:\n${result.stderr}`);
  return result;
}

if (process.env.LUMA_RELEASE_GATING_SKIP_BUILD !== '1') {
  run('cargo', ['build', '--locked', '--release', '--package', 'luma', '--no-default-features']);
}
try {
  await fs.access(path.join(assets, 'font-metrics.json'));
} catch {
  throw new Error('Missing .build/assets. Run `pnpm assets` before the release gating check.');
}

const temporary = await fs.mkdtemp(path.join(out, 'release-gating-'));
const environment = { SDL_VIDEODRIVER: 'offscreen', LIBGL_ALWAYS_SOFTWARE: '1' };
const scenario = async (name, preferences, script, frames = 90) => {
  const dump = path.join(temporary, `${name}.json`);
  run(
    binary,
    [
      '--assets',
      assets,
      '--preferences',
      preferences,
      '--script',
      script,
      '--frames',
      String(frames),
      '--capture-scale',
      '1',
      '--dump-state',
      dump,
    ],
    environment,
  );
  return JSON.parse(await fs.readFile(dump, 'utf8'));
};

try {
  const fresh = path.join(temporary, 'fresh.json');
  await fs.writeFile(fresh, '{}');
  const contentList = await scenario(
    'settings-content-list',
    fresh,
    'settings,down,down,down,down,enter',
  );
  assert.equal(contentList.jellyfin_status, 'NotConnected');
  assert.equal(contentList.focus, 'ContentJellyfin');
  assert.ok(contentList.ui_text.includes('Not connected'));
  assert.ok(
    contentList.ui_text.includes(
      'Connect Jellyfin to see Continue Watching, Next Up and Recently Added on Home.',
    ),
  );
  assert.ok(!contentList.ui_text.includes('Jellyfin setup is not available in this build.'));

  const expiredPrefs = path.join(temporary, 'expired.json');
  await fs.writeFile(
    expiredPrefs,
    JSON.stringify({
      jellyfin_session_expired: true,
      jellyfin_signed_out: false,
    }),
  );
  const expiredList = await scenario(
    'settings-content-expired',
    expiredPrefs,
    'settings,down,down,down,down,enter',
  );
  assert.equal(expiredList.jellyfin_status, 'SessionExpired');
  assert.equal(expiredList.focus, 'ContentJellyfin');
  assert.ok(expiredList.ui_text.includes('Session expired'));
  assert.ok(
    expiredList.ui_text.includes('Session expired. Sign in again to see Jellyfin rows on Home.'),
  );
  assert.ok(!expiredList.ui_text.includes('Jellyfin setup is not available in this build.'));

  const content = await scenario(
    'settings-content',
    fresh,
    'settings,down,down,down,down,enter,enter',
  );
  assert.equal(content.jellyfin_status, 'NotConnected');
  assert.deepEqual(content.jellyfin_rows, []);
  assert.ok(content.ui_text.includes('Not connected'));
  assert.ok(content.ui_text.includes('Server address'));
  assert.ok(content.ui_text.includes('Connect Jellyfin'));
  assert.ok(content.ui_text.includes('Use password instead'));
  assert.ok(!content.ui_text.includes('Jellyfin setup is not available in this build.'));
  assert.ok(!content.ui_text.includes('Demo Jellyfin'));
  assert.ok(!content.ui_text.includes('Playback app'));
  assert.ok(!('jellyfin_account_id' in content.preferences));

  const stale = path.join(temporary, 'stale.json');
  await fs.writeFile(
    stale,
    JSON.stringify({
      jellyfin_account_id: 'stale-account',
      jellyfin_account_name: 'Stale account',
      jellyfin_server_name: 'Old server',
      jellyfin_server_url: 'http://old.local',
      jellyfin_signed_out: true,
      jellyfin_playback_app: 'org.litefin.app',
    }),
  );
  const staleContent = await scenario(
    'stale-content',
    stale,
    'settings,down,down,down,down,enter,enter',
  );
  assert.equal(staleContent.jellyfin_status, 'NotConnected');
  assert.deepEqual(staleContent.jellyfin_rows, []);
  assert.ok(staleContent.ui_text.includes('Connect Jellyfin'));
  assert.ok(staleContent.ui_text.includes('Use password instead'));
  assert.ok(!staleContent.ui_text.includes('Playback app'));
  assert.ok(!('jellyfin_account_id' in staleContent.preferences));
  assert.ok(!staleContent.ui_text.includes('Demo Jellyfin'));

  const home = await scenario('home', fresh, 'home');
  assert.equal(home.jellyfin_status, 'NotConnected');
  assert.deepEqual(home.jellyfin_rows, []);
  assert.ok(!home.ui_text.some((line) => line.includes('Jellyfin ·')));

  const discover = run(
    binary,
    ['--assets', assets, '--preferences', fresh, '--script', 'discover', '--frames', '30'],
    environment,
    true,
  );
  assert.notEqual(discover.status, 0, 'release discover script must be rejected');
  assert.match(discover.stderr, /Discovery review mock is disabled in this build/);
  console.log(
    'Release gating checks passed: real unconfigured Connect UI, no mock rows/playback, redacted account ID, discover rejected.',
  );
} finally {
  await fs.rm(temporary, { recursive: true, force: true });
}
