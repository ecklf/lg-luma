// Capture documentation from the actual native desktop renderer, not a browser.
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import http from 'node:http';

const root = path.resolve(import.meta.dirname, '..');
const docs = path.join(root, 'docs');
const scratch = path.join(root, '.build');
await fs.mkdir(docs, { recursive: true });
await fs.mkdir(scratch, { recursive: true });

async function run(command, args, env = process.env) {
  const child = spawn(command, args, { cwd: root, stdio: 'inherit', timeout: 120000, env });
  const [status] = await once(child, 'exit');
  if (status !== 0) throw new Error(`${command} exited with status ${status}`);
}

// Force the desktop feature set even after a previous all-features lint/build.
await run('cargo', ['build', '--locked', '--package', 'luma', '--no-default-features']);
const binary = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/luma');
const temporary = await fs.mkdtemp(path.join(scratch, 'documentation-'));
const preferences = path.join(temporary, 'preferences.json');
const configuration = {
  language: 'en',
  background: 'midnight',
  clock_hour_24: false,
  show_weather: true,
  weather_location: {
    name: 'Vienna',
    region: 'Vienna',
    country: 'Austria',
    latitude: 48.2085,
    longitude: 16.3721,
  },
  hidden: [],
  input_modes: {},
  reduced_motion: false,
};
const sortingPreviews = process.argv.includes('--sorting');
const widgetPreviews = process.argv.includes('--widgets');
const forecastPreviews = process.argv.includes('--weather-forecast');
const weatherPreviews = process.argv.includes('--weather-styles');
const weatherIconPreviews = process.argv.includes('--weather-icons');
const weatherConfiguration = (name) => ({
  ...configuration,
  reduced_motion: true,
  weather_icons: 'kuankuan',
  weather_position: { column: 4, row: 0 },
  weather_show_icon:
    !name.includes('no-icons') && !name.includes('none-picker') && name !== 'weather-style-no-icon',
  weather_show_location: name !== 'weather-style-private' && name !== 'weather-icon-picker',
  weather_style: name.includes('one-line')
    ? 'one_line'
    : name === 'weather-style-compact'
      ? 'compact'
      : 'standard',
  ...(name === 'weather-setup' ? { weather_location: null } : {}),
  ...(name === 'weather-style-one-line-below-greeting'
    ? { weather_position: { column: 0, row: 1 } }
    : {}),
});
const widgetsPage = 'settings,down,down,down,down,down,down,right';
const updateRow = 'settings,down,down,down,down,down,down,down,down,right';
const weatherPage = `${widgetsPage},down,right,right,right,right,enter,enter`;
const webPage = 'settings,down,right,enter';
const remotePage = 'settings,down,down,down,down,down,down,down,right';
const remotePreviews = process.argv.includes('--remote');
const remoteRunning = `${remotePage},enter,button:back,up,up,up,up`;
const remoteCaptures = [
  ['remote-setup', remotePage],
  ['remote-existing', remotePage, 'native'],
  ['remote-running', remoteRunning],
  ['remote-settings', `${remoteRunning},down,down,down,down,down,down,right`],
  ['remote-listening', `${remotePage},enter`],
  ['remote-override', `${remotePage},enter,button:blue`],
  ['remote-inactive', remotePage, 'inactive'],
  ['remote-restart', remotePage, 'live-inputhook'],
  ['remote-blocked', remotePage, 'blocked'],
];
const webPreviews = process.argv.includes('--web');
const controlCenterPreviews = process.argv.includes('--control-center');
const controlCenterPage = 'settings,down,right';
const controlCenterCaptures = [
  ['control-center', controlCenterPage],
  ['control-center-menu', 'home,up,right,right,enter'],
  ['guest-wifi-settings', `${controlCenterPage},down,enter`],
  ['guest-wifi', 'home,up,right,right,enter,down,left,enter'],
];
const webCaptures = [
  ['web-devices', webPage],
  ['web-pairing', `${webPage},enter,await-web-pairing`],
];
const captures = weatherIconPreviews
  ? [
      ['weather-icon-picker', `${weatherPage},down,down,enter,up,enter`],
      ['weather-style-private', `${weatherPage},down,down,enter`],
      ['weather-style-city', `${weatherPage},down,down,enter`],
      ['weather-style-one-line', 'home'],
      ['weather-style-one-line-below-greeting', 'home'],
      ['weather-style-one-line-picker', `${weatherPage},down,down,enter`],
      ['weather-style-no-icons', `${weatherPage},down,down,enter`],
      ['weather-icon-none-picker', `${weatherPage},down,down,enter,up,up`],
      ['weather-style-standard', 'home'],
      ['weather-style-compact', 'home'],
      ['weather-style-no-icon', 'home'],
      ['weather-style-picker', `${weatherPage},down,down,enter`],
      ['weather-setup', 'home,up,down'],
      ['attributions', `${updateRow},down,down,down,down,down,down,down,down,enter`],
    ]
  : widgetPreviews
    ? [
        ['home-layout-grid', 'home'],
        ['home-layout-moved', 'home'],
        ['home-layout-settings', widgetsPage],
        ['home-widget-actions', `${widgetsPage},down,enter`],
        ['home-widget-add', `${widgetsPage},enter`],
        ['home-widget-shortcuts', `${widgetsPage},left,left,enter`],
        ['input-settings', 'settings,down,down,down,right'],
      ]
    : weatherPreviews
      ? [
          ['weather-style-standard', 'home'],
          ['weather-style-no-icon', 'home'],
          ['weather-style-compact', 'home'],
          ['weather-style-one-line', 'home'],
          [
            'weather-style-picker',
            `${widgetsPage},down,right,right,right,right,enter,enter,down,down,enter`,
          ],
        ]
      : sortingPreviews
        ? [
            ['app-sorting-general', 'settings,right,down,down,down,enter,down'],
            ['app-sorting-picker', 'settings,right,down,down,down,enter,down,enter'],
            ['app-sorting-az', 'apps,down'],
            ['app-sorting-usage', 'apps,down'],
            ['disc-input', 'home'],
          ]
        : [
            ['home', 'home'],
            ['weather-setup', 'home,up,down'],
            ['apps', 'apps,down'],
            ['settings', 'settings'],
            ['update-card', updateRow],
            ['inputs', 'home,up'],
            ['clock-menu', 'home,up,right,right,enter'],
            ['manage-apps', 'settings,down,down,enter'],
            ['app-actions', 'settings,down,down,enter,enter'],
          ];
let server;
try {
  const only = process.argv.find((argument) => argument.startsWith('--only='))?.slice(7);
  let selected = remotePreviews
    ? remoteCaptures
    : controlCenterPreviews
      ? controlCenterCaptures
      : webPreviews
        ? webCaptures
        : captures;
  let time = '2026-10-22T20:41:00+02:00';
  // Forecast intervals are memory-only. Serve the built-in widget sample while the renderer runs.
  if (forecastPreviews) {
    const { forecast, timeline } = await import('../tests/weather-timeline.mjs');
    server = http.createServer((_, res) => {
      res.writeHead(200, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify(forecast));
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    time = '2026-10-22T10:30:00+02:00';
    selected = [4, 2].map((width) => [
      width === 4 ? 'weather-forecast' : 'weather-forecast-compact',
      'home,await-weather,wait,wait,wait',
      '',
      {
        ...timeline(width),
        temperature_unit: width === 4 ? 'celsius' : 'fahrenheit',
        reduced_motion: true,
      },
    ]);
  }
  for (const [name, script, mapper = '', overrides] of selected) {
    if (only && name !== only) continue;
    Object.assign(configuration, overrides);
    if (controlCenterPreviews) {
      configuration.web_access = true;
      configuration.guest_wifi = true;
      configuration.guest_wifi_ssid = 'Luma Guest';
      configuration.guest_wifi_password = 'sample-wifi-password';
    }
    // Independent state makes screenshots stable regardless of capture order.
    if (webPreviews) {
      // Sample records have no usable credentials. Scripted previews bind to loopback only.
      configuration.web_access = true;
      const now = Math.floor(Date.now() / 1000);
      await fs.writeFile(
        path.join(temporary, 'web-devices.json'),
        JSON.stringify(
          ['iPhone · Safari', 'MacBook · Firefox', 'Pixel · Chrome'].map((device, i) => ({
            id: `preview-${i}`,
            hash: '',
            name: device,
            paired: now - (i + 1) * 86400 * 7,
            last_seen: now - i * 86400,
            last_ip: `192.168.1.${21 + i}`,
          })),
        ),
      );
    }
    await fs.writeFile(
      preferences,
      JSON.stringify(
        weatherIconPreviews
          ? weatherConfiguration(name)
          : widgetPreviews
            ? {
                ...configuration,
                reduced_motion: true,
                show_greeting: name !== 'home-widget-add',
                greeting_position:
                  name === 'home-layout-moved' ? { column: 1, row: 3 } : { column: 0, row: 0 },
                weather_position:
                  name === 'home-layout-moved' ? { column: 0, row: 1 } : { column: 4, row: 0 },
              }
            : weatherPreviews
              ? weatherConfiguration(name)
              : sortingPreviews
                ? {
                    ...configuration,
                    app_sorting: name === 'app-sorting-az' ? 'alphabetical' : 'usage',
                    app_launch_counts: {
                      'org.jellyfin.webos': 42,
                      'cdp-30': 24,
                      'spotify-beehive': 18,
                    },
                    ...(name === 'disc-input'
                      ? { input_icons: { 'com.webos.app.hdmi1': 'disk' } }
                      : {}),
                  }
                : name === 'weather-setup'
                  ? { ...configuration, weather_location: null }
                  : configuration,
      ),
    );
    await fs.writeFile(
      path.join(temporary, 'preferences.weather.json'),
      JSON.stringify({
        key: '48.2085,16.3721',
        updated_at: Math.floor(Date.now() / 1000),
        reading: { temperature: 14.2, code: 2, is_day: true },
      }),
    );
    await run(
      binary,
      [
        '--assets',
        path.join(scratch, 'assets'),
        '--preferences',
        preferences,
        '--weather-test-server',
        `http://127.0.0.1:${server?.address().port ?? 1}`,
        '--time',
        webPreviews ? new Date().toISOString() : time,
        '--script',
        script,
        ...(name === 'update-card' ? ['--test-update-version', '99.0.0'] : []),
        '--frames',
        '90',
        '--screenshot',
        path.join(docs, `${name}.png`),
      ],
      { ...process.env, LUMA_TEST_MAPPER: mapper },
    );
    console.log(`Native screenshot: docs/${name}.png (1920×1080)`);
  }
} finally {
  server?.close();
  await fs.rm(temporary, { recursive: true, force: true });
}
