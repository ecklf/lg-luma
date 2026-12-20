import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { performance } from 'node:perf_hooks';

const root = path.resolve(import.meta.dirname, '..');
const args = process.argv.slice(2);
if (args.includes('--help') || args.includes('-h')) {
  console.log(`Usage: node tools/test-affected.mjs [options]

Options:
  --dry-run             Print mapped commands without running them
  --smoke               Run suggested smoke group(s) with timings
  --smoke=<groups>      Force smoke groups: ui, discover, jellyfin, all
  --files=a,b           Check explicit files instead of git changes
  --help                Show this help

Changed Markdown-only files skip checks per repository policy.`);
  process.exit(0);
}

const dryRun = args.includes('--dry-run');
const rawSmoke = args.find((arg) => arg === '--smoke' || arg.startsWith('--smoke='));
const runSmoke = rawSmoke !== undefined;
const smokeArg = rawSmoke?.startsWith('--smoke=') ? rawSmoke.slice('--smoke='.length) : undefined;
const filesArg = args.find((arg) => arg.startsWith('--files='));
const explicitFiles = filesArg === undefined ? undefined : filesArg.slice('--files='.length);

const knownSmoke = ['ui', 'discover', 'jellyfin', 'all'];
const parseGroups = (raw, source) => {
  if (raw.trim() === '') throw new Error(`${source} requires at least one smoke group`);
  const parts = raw.split(',').map((group) => group.trim());
  if (parts.some((group) => group === '')) {
    throw new Error(`${source} contains an empty smoke group`);
  }
  for (const group of parts) {
    if (!knownSmoke.includes(group)) {
      throw new Error(
        `Unknown smoke group "${group}" in ${source}; choose: ${knownSmoke.join(', ')}`,
      );
    }
  }
  return parts;
};
const forcedSmokeGroups = smokeArg === undefined ? undefined : parseGroups(smokeArg, '--smoke=');
if (explicitFiles !== undefined && explicitFiles.trim() === '') {
  throw new Error('--files= requires at least one path');
}

const git = (...gitArgs) => {
  const result = spawnSync('git', gitArgs, { cwd: root, encoding: 'utf8' });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(result.stderr.trim() || `git ${gitArgs.join(' ')} failed`);
  }
  return result.stdout
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);
};

const normalizeFile = (file) => {
  const relative = path.relative(root, path.resolve(root, file.trim())).replaceAll('\\', '/');
  if (!relative || relative === '..' || relative.startsWith('../') || path.isAbsolute(relative)) {
    throw new Error(`Changed path is outside the repository: ${file}`);
  }
  return relative;
};

const changed =
  explicitFiles !== undefined
    ? explicitFiles
        .split(',')
        .map((file) => file.trim())
        .filter(Boolean)
        .map(normalizeFile)
    : [
        ...git('diff', '--name-only', '--diff-filter=ACDMR', 'HEAD'),
        ...git('ls-files', '--others', '--exclude-standard'),
      ];
const files = [...new Set(changed)].sort();
if (explicitFiles !== undefined && files.length === 0) {
  throw new Error('--files= requires at least one path');
}

if (files.length === 0) {
  console.log('No changed files; nothing to test.');
  process.exit(0);
}
if (files.every((file) => file.endsWith('.md'))) {
  console.log('Markdown-only changes; repository policy skips checks.');
  process.exit(0);
}

const matches = (predicate) => files.some((file) => predicate(file));
const starts = (...prefixes) =>
  matches((file) => prefixes.some((prefix) => file.startsWith(prefix)));
const equals = (...paths) => matches((file) => paths.includes(file));

const messages = equals('assets/messages.json', 'src/i18n.rs', 'tests/translations-smoke.mjs');
const homebrew = equals('assets/homebrew-description.html');
const rust =
  starts('src/', 'vector-geometry/', 'tv-helper/', 'tools/vector-assets/') ||
  equals('Cargo.toml', 'Cargo.lock') ||
  messages ||
  homebrew;
const webSources =
  starts('assets/web-access/') ||
  equals(
    'src/web-access.rs',
    'src/web-settings.rs',
    'src/companion.rs',
    'src/web-access-tests.rs',
    'tests/web-settings.test.mjs',
  );
const releaseInputs =
  starts('tools/', '.github/workflows/') ||
  equals(
    'package.json',
    'appinfo.json',
    'Cargo.toml',
    'Cargo.lock',
    'pnpm-workspace.yaml',
    'flake.nix',
    'flake.lock',
    'pnpm-lock.yaml',
    'tests/release.test.mjs',
    'tests/sdk.test.mjs',
    'tests/ci-deps.test.mjs',
  );
const changedJs =
  starts('assets/web-access/') || matches((file) => /\.(?:m?js|json|html|css|ya?ml)$/.test(file));

const commands = [];
const seen = new Set();
const add = (label, command, commandArgs) => {
  const key = `${command}\0${commandArgs.join('\0')}`;
  if (seen.has(key)) return;
  seen.add(key);
  commands.push({ label, command, args: commandArgs });
};

if (rust) {
  add('rustfmt check', 'cargo', ['fmt', '--all', '--', '--check']);
  add('Rust clippy', 'cargo', [
    'clippy',
    '--locked',
    '--workspace',
    '--all-targets',
    '--all-features',
    '--',
    '-D',
    'warnings',
  ]);
  add('Rust workspace tests', 'cargo', [
    'test',
    '--locked',
    '--workspace',
    '--all-features',
    '--no-fail-fast',
  ]);
}

const webTests = new Set();
if (webSources) webTests.add('tests/web-settings.test.mjs');
const testAliases = [
  ['assets/tile-editor/', ['tests/tile-editor.test.mjs']],
  ['assets/wallpaper-upload/', ['tests/wallpaper-upload.test.mjs']],
  ['assets/logos/', ['tests/brand-assets.test.mjs']],
  ['assets/weather/', ['tests/weather-assets.test.mjs']],
  ['assets/ui-icons/', ['tests/brand-assets.test.mjs', 'tests/weather-assets.test.mjs']],
];
const exactTestAliases = new Map([
  ['assets/attributions.txt', ['tests/weather-assets.test.mjs']],
  ['tools/brand-assets.mjs', ['tests/brand-assets.test.mjs']],
  ['tools/input-trademark-assets.mjs', ['tests/brand-assets.test.mjs']],
  ['tools/weather-assets.mjs', ['tests/weather-assets.test.mjs']],
  ['tv/home.sh', ['tests/home-wrapper.test.mjs']],
  ['tv/home-filter.js', ['tests/home-filter.test.mjs']],
  ['tv/self-update.sh', ['tests/self-update.test.mjs']],
  ['tools/test-affected.mjs', ['tests/tooling.test.mjs']],
  ['tests/smoke.mjs', ['tests/tooling.test.mjs']],
]);
for (const file of files) {
  if (/^tests\/[^/]+\.test\.mjs$/.test(file)) webTests.add(file);
  for (const [prefix, testFiles] of testAliases) {
    if (file.startsWith(prefix)) {
      for (const testFile of testFiles) webTests.add(testFile);
    }
  }
  const exact = exactTestAliases.get(file);
  if (exact) {
    for (const testFile of exact) webTests.add(testFile);
  }
}
if (webTests.size > 0) {
  add('web/unit Node tests', process.execPath, ['--test', ...[...webTests].sort()]);
}

if (messages) add('translation smoke', process.execPath, ['tests/translations-smoke.mjs']);

if (releaseInputs) {
  add('version sync check', process.execPath, ['tools/sync-version.mjs', '--check']);
  add('release tooling tests', process.execPath, [
    '--test',
    'tests/release.test.mjs',
    'tests/sdk.test.mjs',
    'tests/ci-deps.test.mjs',
  ]);
}

if (changedJs || starts('src/')) {
  add('oxlint', path.join(root, 'node_modules/.bin/oxlint'), ['--deny-warnings', '.']);
  add('oxfmt check', path.join(root, 'node_modules/.bin/oxfmt'), ['--check', '.']);
}

const smokeGroups = new Set();
const sharedSmokeFiles = [
  'src/view.rs',
  'src/state.rs',
  'src/main.rs',
  'src/model.rs',
  'src/renderer.rs',
  'src/preload.rs',
  'src/i18n.rs',
  'assets/messages.json',
  'tests/smoke.mjs',
];
for (const file of files) {
  if (sharedSmokeFiles.includes(file)) {
    smokeGroups.add('ui');
    smokeGroups.add('discover');
    smokeGroups.add('jellyfin');
  } else if (
    file.startsWith('src/jellyfin/') ||
    file === 'src/platform.rs' ||
    file === 'src/content-view.rs'
  ) {
    smokeGroups.add('jellyfin');
  } else if (file === 'src/discovery-view.rs') {
    smokeGroups.add('ui');
    smokeGroups.add('discover');
    smokeGroups.add('jellyfin');
  } else if (file.startsWith('src/discovery/')) {
    smokeGroups.add('discover');
    smokeGroups.add('jellyfin');
    if (
      file === 'src/discovery/model.rs' ||
      file === 'src/discovery/home.rs' ||
      file === 'src/discovery/providers.rs'
    ) {
      smokeGroups.add('ui');
    }
  } else if (
    file.startsWith('src/') &&
    file.endsWith('.rs') &&
    !file.endsWith('-tests.rs') &&
    file !== 'src/tests.rs'
  ) {
    smokeGroups.add('ui');
  }
}
let smokeSelection = [...smokeGroups];
if (smokeSelection.length === 3) smokeSelection = ['all'];

if (runSmoke) {
  const groups = forcedSmokeGroups ?? smokeSelection;
  if (groups.length === 0) {
    console.log(
      'No smoke group mapped to these changes; pass --smoke=all to force the full suite.',
    );
  } else {
    const only = groups.join(',');
    add(`smoke (${only})`, process.execPath, ['tests/smoke.mjs', `--only=${only}`, '--timings']);
  }
}

if (commands.length === 0) {
  console.log(
    `No automated checks mapped for: ${files.join(', ')}\nInspect renders/assets manually if applicable.`,
  );
  process.exit(0);
}

console.log(`Changed files: ${files.join(', ')}`);
if (smokeSelection.length > 0) {
  console.log(`Suggested smoke: node tests/smoke.mjs --only=${smokeSelection.join(',')} --timings`);
}
if (dryRun) {
  for (const command of commands) {
    console.log(`[dry-run] ${command.label}: ${command.command} ${command.args.join(' ')}`);
  }
  process.exit(0);
}

const durations = [];
for (const command of commands) {
  console.log(`\n▶ ${command.label}\n  ${command.command} ${command.args.join(' ')}`);
  const started = performance.now();
  const result = spawnSync(command.command, command.args, { cwd: root, stdio: 'inherit' });
  const ms = performance.now() - started;
  durations.push({ label: command.label, ms });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    console.error(`\n✖ ${command.label} failed after ${(ms / 1000).toFixed(1)}s`);
    process.exit(result.status ?? 1);
  }
}
console.log('\nAffected checks passed:');
for (const { label, ms } of durations.toSorted((a, b) => b.ms - a.ms)) {
  console.log(`  ${label}: ${(ms / 1000).toFixed(1)}s`);
}
