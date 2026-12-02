import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const script = path.resolve(import.meta.dirname, '../tools/ci-install-deps.sh');

async function fixture(
  t,
  { mirror = true, updateFailures = 0, updateStatus = 100, installStatus = 0 } = {},
) {
  const directory = await fs.mkdtemp(path.join(os.tmpdir(), 'luma-ci-deps-'));
  t.after(() => fs.rm(directory, { recursive: true, force: true }));
  const mirrorList = path.join(directory, 'apt-mirrors.txt');
  const log = path.join(directory, 'commands');
  if (mirror) await fs.writeFile(mirrorList, 'http://unreachable.example/ubuntu/\n');
  await fs.writeFile(
    path.join(directory, 'sudo'),
    `#!/usr/bin/env bash
set -eu
printf '%s\\n' "$*" >> "$COMMAND_LOG"
if [ "$1" = tee ]; then
  exec "$@"
fi
if [[ "$*" == *" update" ]]; then
  count=0
  if [ -f "$UPDATE_COUNT" ]; then read -r count < "$UPDATE_COUNT"; fi
  count=$((count + 1))
  printf '%s\\n' "$count" > "$UPDATE_COUNT"
  if [ "$count" -le "$UPDATE_FAILURES" ]; then exit "$UPDATE_STATUS"; fi
elif [[ "$*" == *" install "* ]]; then
  exit "$INSTALL_STATUS"
fi
`,
    { mode: 0o755 },
  );
  await fs.writeFile(
    path.join(directory, 'sleep'),
    '#!/usr/bin/env bash\nprintf "sleep %s\\n" "$*" >> "$COMMAND_LOG"\n',
    { mode: 0o755 },
  );
  const result = spawnSync('bash', [script, 'libsdl2-2.0-0', 'xvfb', 'xauth'], {
    encoding: 'utf8',
    env: {
      ...process.env,
      PATH: `${directory}:${process.env.PATH}`,
      APT_MIRROR_LIST: mirrorList,
      COMMAND_LOG: log,
      UPDATE_COUNT: path.join(directory, 'update-count'),
      UPDATE_FAILURES: String(updateFailures),
      UPDATE_STATUS: String(updateStatus),
      INSTALL_STATUS: String(installStatus),
    },
  });
  return { result, mirrorList, commands: (await fs.readFile(log, 'utf8')).trim().split('\n') };
}

test('CI dependency setup replaces regional mirrors before updating and installing', async (t) => {
  const { result, mirrorList, commands } = await fixture(t);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(await fs.readFile(mirrorList, 'utf8'), 'https://archive.ubuntu.com/ubuntu/\n');
  assert.equal(commands[0], `tee ${mirrorList}`);
  const options =
    '-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30 -o APT::Update::Error-Mode=any';
  assert.deepEqual(commands.slice(1), [
    `timeout --kill-after=5s 90s apt-get ${options} update`,
    `apt-get ${options} install -y --no-install-recommends libsdl2-2.0-0 xvfb xauth`,
  ]);
});

test('CI dependency setup also works without a hosted-runner mirror list', async (t) => {
  const { result, mirrorList, commands } = await fixture(t, { mirror: false });
  assert.equal(result.status, 0, result.stderr);
  await assert.rejects(fs.access(mirrorList), { code: 'ENOENT' });
  assert.equal(commands.length, 2);
  assert.match(commands[0], / update$/);
  assert.match(commands[1], / install /);
});

for (const status of [100, 124, 137]) {
  test(`CI dependency setup retries a failed index refresh (exit ${status}) before installing`, async (t) => {
    const { result, commands } = await fixture(t, { updateFailures: 1, updateStatus: status });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(commands.length, 5);
    assert.match(commands[1], /^timeout --kill-after=5s 90s apt-get .* update$/);
    assert.equal(commands[2], 'sleep 5');
    assert.equal(commands[3], commands[1]);
    assert.match(commands[4], / install /);
    assert.match(result.stderr, new RegExp(`exit ${status}.*retrying`));
  });

  test(`CI dependency setup stops after two failed refreshes (exit ${status}) without installing`, async (t) => {
    const { result, commands } = await fixture(t, { updateFailures: 2, updateStatus: status });
    assert.equal(result.status, status, result.stderr);
    assert.equal(commands.length, 4);
    assert.equal(commands[2], 'sleep 5');
    assert.equal(commands[3], commands[1]);
    assert.ok(commands.every((command) => !command.includes(' install ')));
    assert.match(result.stderr, /failed twice/);
  });
}

test('CI dependency setup never times out or retries a failed package installation', async (t) => {
  const { result, commands } = await fixture(t, { installStatus: 100 });
  assert.equal(result.status, 100, result.stderr);
  assert.equal(commands.length, 3);
  assert.match(commands[2], /^apt-get .* install /);
});

test('all CI dependency steps leave time for bounded index retries and package installation', async () => {
  const workflow = await fs.readFile(
    new URL('../.github/workflows/ci.yml', import.meta.url),
    'utf8',
  );
  for (const name of [
    'Install desktop and asset dependencies',
    'Install desktop rendering dependencies',
    'Install cross-build dependencies',
  ]) {
    assert.ok(workflow.includes(`- name: ${name}\n        timeout-minutes: 10\n`), name);
  }
});
