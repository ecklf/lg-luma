import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

const root = path.resolve(import.meta.dirname, '..');
const tool = path.join(root, 'tools/test-affected.mjs');
const smoke = path.join(root, 'tests/smoke.mjs');

const run = (args, options = {}) =>
  spawnSync(process.execPath, args, {
    cwd: options.cwd ?? root,
    encoding: 'utf8',
    timeout: 30_000,
    env: { ...process.env, ...options.env },
  });

const runTool = (args, options = {}) => run([tool, ...args], options);

test('affected runner routes Jellyfin and detail changes to narrow smoke', () => {
  const result = runTool(['--dry-run', '--files=src/jellyfin/client.rs,src/content-view.rs']);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /Rust clippy/);
  assert.match(result.stdout, /Rust workspace tests/);
  assert.match(result.stdout, /Suggested smoke: .*--only=jellyfin --timings/);
  assert.doesNotMatch(result.stdout, /--only=(?:all|ui|discover)/);
});

test('affected runner covers shared discovery and asset routes', () => {
  const shared = runTool(['--dry-run', '--files=src/discovery/model.rs']);
  assert.equal(shared.status, 0, shared.stderr);
  assert.match(shared.stdout, /--only=all --timings/);

  const resolver = runTool(['--dry-run', '--files=src/discovery/resolver.rs']);
  assert.equal(resolver.status, 0, resolver.stderr);
  assert.match(resolver.stdout, /--only=discover,jellyfin --timings/);

  const rustMembers = runTool(['--dry-run', '--files=tools/vector-assets/src/lib.rs']);
  assert.equal(rustMembers.status, 0, rustMembers.stderr);
  assert.match(rustMembers.stdout, /Rust workspace tests/);

  const cargo = runTool(['--dry-run', '--files=Cargo.toml']);
  assert.equal(cargo.status, 0, cargo.stderr);
  assert.match(cargo.stdout, /Rust workspace tests/);
  assert.match(cargo.stdout, /version sync check/);
  assert.match(cargo.stdout, /release tooling tests/);

  const workspace = runTool(['--dry-run', '--files=pnpm-workspace.yaml']);
  assert.equal(workspace.status, 0, workspace.stderr);
  assert.match(workspace.stdout, /version sync check/);
  assert.match(workspace.stdout, /release tooling tests/);
  assert.match(workspace.stdout, /oxfmt check/);

  const messages = runTool(['--dry-run', '--files=assets/messages.json']);
  assert.equal(messages.status, 0, messages.stderr);
  assert.match(messages.stdout, /Rust workspace tests/);
  assert.match(messages.stdout, /translation smoke/);

  const homebrew = runTool(['--dry-run', '--files=assets/homebrew-description.html']);
  assert.equal(homebrew.status, 0, homebrew.stderr);
  assert.match(homebrew.stdout, /Rust workspace tests/);
});

test('affected runner maps asset and tv scripts to their Node tests', () => {
  const cases = [
    ['assets/tile-editor/state.js', 'tests/tile-editor.test.mjs'],
    ['assets/wallpaper-upload/editor.js', 'tests/wallpaper-upload.test.mjs'],
    ['assets/logos/example.svg', 'tests/brand-assets.test.mjs'],
    ['assets/weather/sample.json', 'tests/weather-assets.test.mjs'],
    ['assets/ui-icons/weather-sun.svg', 'tests/weather-assets.test.mjs'],
    ['assets/ui-icons/volume.svg', 'tests/brand-assets.test.mjs'],
    ['assets/attributions.txt', 'tests/weather-assets.test.mjs'],
    ['tools/brand-assets.mjs', 'tests/brand-assets.test.mjs'],
    ['tools/input-trademark-assets.mjs', 'tests/brand-assets.test.mjs'],
    ['tools/weather-assets.mjs', 'tests/weather-assets.test.mjs'],
    ['tv/home.sh', 'tests/home-wrapper.test.mjs'],
    ['tv/home-filter.js', 'tests/home-filter.test.mjs'],
    ['tv/self-update.sh', 'tests/self-update.test.mjs'],
    ['tools/test-affected.mjs', 'tests/tooling.test.mjs'],
    ['tests/smoke.mjs', 'tests/tooling.test.mjs'],
  ];
  for (const [file, expected] of cases) {
    const result = runTool(['--dry-run', `--files=${file}`]);
    assert.equal(result.status, 0, `${file}: ${result.stderr}`);
    assert.ok(
      result.stdout.includes(expected),
      `${file} should run ${expected}\\n${result.stdout}`,
    );
  }
});

test('affected runner normalizes explicit paths and rejects empty paths', () => {
  const relative = runTool(['--dry-run', '--files=./src/view.rs']);
  assert.equal(relative.status, 0, relative.stderr);
  assert.match(relative.stdout, /Changed files: src\/view\.rs/);
  assert.match(relative.stdout, /--only=all --timings/);

  const absolute = runTool(['--dry-run', `--files=${path.join(root, 'src/content-view.rs')}`]);
  assert.equal(absolute.status, 0, absolute.stderr);
  assert.match(absolute.stdout, /Changed files: src\/content-view\.rs/);
  assert.match(absolute.stdout, /--only=jellyfin --timings/);

  for (const empty of ['', ',', ' , ']) {
    const result = runTool(['--dry-run', `--files=${empty}`]);
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /--files= requires at least one path/);
  }
  const outside = runTool(['--dry-run', '--files=../outside.rs']);
  assert.notEqual(outside.status, 0);
  assert.match(outside.stderr, /outside the repository/);
});

test('affected runner includes deleted tracked Rust files via git diff', async () => {
  const temporary = await fs.mkdtemp(path.join(os.tmpdir(), 'luma-tooling-'));
  try {
    await fs.mkdir(path.join(temporary, 'tools'), { recursive: true });
    await fs.copyFile(tool, path.join(temporary, 'tools/test-affected.mjs'));
    await fs.mkdir(path.join(temporary, 'src'), { recursive: true });
    await fs.writeFile(path.join(temporary, 'src/removed.rs'), 'fn removed() {}\n');
    const git = (...args) => {
      const result = spawnSync('git', args, { cwd: temporary, encoding: 'utf8' });
      assert.equal(result.status, 0, `${args.join(' ')}: ${result.stderr}`);
    };
    git('init', '-q');
    git('config', 'user.name', 'Test');
    git('config', 'user.email', 'test@example.com');
    git('add', 'src/removed.rs');
    git('commit', '-qm', 'initial');
    await fs.rm(path.join(temporary, 'src/removed.rs'));
    const result = run([path.join(temporary, 'tools/test-affected.mjs'), '--dry-run'], {
      cwd: temporary,
    });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /Changed files: src\/removed\.rs/);
    assert.match(result.stdout, /Rust workspace tests/);
  } finally {
    await fs.rm(temporary, { recursive: true, force: true });
  }
});

test('affected runner rejects empty explicit smoke selections', () => {
  for (const value of ['', ',', ' , ', 'ui,']) {
    const result = runTool(['--dry-run', '--files=src/view.rs', `--smoke=${value}`]);
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /--smoke= (?:requires|contains)/);
  }
  const unknown = runTool(['--dry-run', '--files=src/view.rs', '--smoke=bogus']);
  assert.notEqual(unknown.status, 0);
  assert.match(unknown.stderr, /Unknown smoke group/);
});

test('smoke CLI rejects empty and malformed group selections before building', () => {
  for (const args of [['--only='], ['--only=ui,,discover'], ['--only=bogus']]) {
    const result = run([smoke, ...args]);
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /smoke group|Empty smoke/i);
  }
  const emptyEnv = run([smoke], { env: { LUMA_SMOKE_ONLY: '' } });
  assert.notEqual(emptyEnv.status, 0);
  assert.match(emptyEnv.stderr, /Empty smoke group selection/);
});
