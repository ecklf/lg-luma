import fs from 'node:fs/promises';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import sharp from 'sharp';
import { verifyWebosSdl } from '../webos-runtime.mjs';
import { normalizeProbePackage } from '../ipk.mjs';

const out = path.resolve('.build/native-overlay');
const stage = path.join(out, 'app');
const manifest = {
  id: 'com.ecklf.luma.nativeprobe',
  version: '0.0.19',
  vendor: 'Luma',
  type: 'native',
  main: 'luma-native-probe',
  title: 'Luma Native Overlay Probe',
  icon: 'icon.png',
  noSplashOnLaunch: true,
  requiredACG: ['application.launcher', 'application.query', 'lunabus.query'],
  resolution: '1920x1080',
};
const lib = 'libSDL2-2.0.so.0';
const bytes = await fs.readFile(path.join(out, 'build', lib));
verifyWebosSdl(bytes);
if (!bytes.includes('SDL_WEBOS_WINDOW_TYPE')) throw new Error('Missing overlay hint');
await fs.rm(stage, { recursive: true, force: true });
await fs.mkdir(path.join(stage, 'lib'), { recursive: true });
await fs.writeFile(path.join(stage, 'lib', lib), bytes);
await fs.copyFile(path.join(process.argv[2], 'LICENSE.txt'), path.join(stage, 'SDL2.txt'));
await fs.copyFile('license', path.join(stage, 'LICENSE'));
await fs.writeFile(path.join(stage, 'appinfo.json'), JSON.stringify(manifest));
await sharp('assets/app-icon.svg').resize(80, 80).png().toFile(path.join(stage, manifest.icon));
await fs.copyFile(
  path.join(out, 'target/armv7-unknown-linux-gnueabi/release/luma'),
  path.join(stage, manifest.main),
);
await fs.chmod(path.join(stage, manifest.main), 0o755);
await fs.copyFile(
  path.join(out, 'target/armv7-unknown-linux-gnueabi/release/luma-helper'),
  path.join(stage, 'luma-helper'),
);
await fs.cp('assets/licenses', path.join(stage, 'licenses'), { recursive: true });
const assets = path.join(stage, 'assets');
await fs.mkdir(path.join(assets, 'ui-icons'), { recursive: true });
for (const name of await fs.readdir('.build/assets')) {
  if (name.startsWith('font-') || name === 'logos' || name === 'surfaces')
    await fs.cp(path.join('.build/assets', name), path.join(assets, name), { recursive: true });
}
const icons = [
  'luma-mark',
  'wifi',
  'ribbon-gear',
  'generic',
  'gaming',
  'moonlight',
  'coffee',
  'globe',
  'tv',
  'kodi',
  'spotify',
];
for (const file of await fs.readdir('.build/assets/ui-icons')) {
  const name = path.parse(file).name;
  if (!name.startsWith('input-') && !icons.includes(name)) continue;
  await fs.copyFile(
    `.build/assets/ui-icons/${name}.lvec`,
    path.join(assets, 'ui-icons', `${name}.lvec`),
  );
}
execFileSync(
  process.execPath,
  ['node_modules/@webos-tools/cli/bin/ares-package.js', stage, '--outdir', out, '--no-minify'],
  { stdio: 'inherit' },
);
const filename = `${manifest.id}_${manifest.version}_arm.ipk`;
const ipk = normalizeProbePackage(await fs.readFile(path.join(out, filename)), manifest);
await fs.writeFile(path.join(out, filename), ipk);
const hash = createHash('sha256').update(ipk).digest('hex');
await fs.writeFile(path.join(out, 'sha256sums'), `${hash}  ${filename}\n`);
