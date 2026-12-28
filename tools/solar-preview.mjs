// Run the actual Home renderer with one isolated, offline Lua installation. Solar itself has
// no made-up data, so this wraps it in tools/solar-sample.lua, which only exists here.
import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..');
const scratch = path.join(root, '.build');
const solar = await readFile(
  path.join(root, 'skills/luma-widget/examples/solar-history.lua'),
  'utf8',
);
const sample = await readFile(path.join(root, 'tools/solar-sample.lua'), 'utf8');
const code = sample.replace('--[[solar-history.lua]]', () => solar);
const { version } = JSON.parse(await readFile(path.join(root, 'package.json'), 'utf8'));
const width = Number(process.argv.find((arg) => arg.startsWith('--width='))?.slice(8) ?? 3);
if (![2, 3, 4].includes(width)) throw new Error('Use --width=2, --width=3 or --width=4.');
const curve = process.argv.includes('--curve');
const settings = JSON.stringify(curve ? { chartStyle: 'Curve' } : {});
const source = { code, size: [width, 2], settings };
// Keep the persisted settings schema identical to an installation via /api/lua.
const manifest = JSON.parse(
  execFileSync(
    'cargo',
    ['run', '--locked', '--quiet', '-p', 'luma-widget-runtime', '--example', 'inspect'],
    { cwd: root, input: JSON.stringify(source), encoding: 'utf8' },
  ),
);

await mkdir(scratch, { recursive: true });
const directory = await mkdtemp(path.join(scratch, 'solar-sample-'));
try {
  const preferences = path.join(directory, 'preferences.json');
  const widget = {
    revision: 'solarsam',
    enabled: true,
    position: { column: 0, row: 1 },
    manifest,
    source,
  };
  await writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      background: 'midnight',
      reduced_motion: true,
      show_weather: false,
      lua_widgets: { 0: widget },
    }),
  );
  const run = (...args) =>
    execFileSync(
      'cargo',
      [
        'run',
        '--locked',
        '--package',
        'luma',
        '--no-default-features',
        '--',
        '--assets',
        path.join(scratch, 'assets'),
        '--preferences',
        preferences,
        '--test-update-version',
        version,
        '--weather-test-server',
        'http://127.0.0.1:1',
        '--market-test-server',
        'http://127.0.0.1:1',
        ...args,
      ],
      { cwd: root, stdio: 'inherit' },
    );
  if (process.argv.includes('--capture')) {
    for (const [name, actions] of [
      ['month', ''],
      ['year', ',up,right,enter'],
      ['inspect', ',up,right,enter,up,left,left'],
    ]) {
      run(
        '--time',
        '2026-08-23T13:40:00+02:00',
        '--frames',
        '90',
        '--script',
        `home,wait,wait,wait,wait,wait${actions}`,
        '--screenshot',
        path.join(scratch, `solar-${curve ? 'curve-' : ''}${name}-${width}.png`),
      );
    }
  } else {
    run();
  }
} finally {
  await rm(directory, { recursive: true, force: true });
}
