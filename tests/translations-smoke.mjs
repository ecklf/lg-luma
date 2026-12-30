import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import http from 'node:http';
import { spawn } from 'node:child_process';
import messages from '../assets/messages.json' with { type: 'json' };

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(root, '.build');
await fs.mkdir(out, { recursive: true });
const temporary = await fs.mkdtemp(path.join(out, 'translations-smoke-'));
const preferences = path.join(temporary, 'preferences.json');
const binary = path.resolve(root, process.env.CARGO_TARGET_DIR ?? 'target', 'debug/luma');
const requests = [];
const discoveryKeys = [
  'jellyfinSearchingNetwork',
  'jellyfinNoServersFound',
  'jellyfinFoundServers',
  'jellyfinRefreshServers',
  'jellyfinDiscoveryFailed',
];
for (const key of discoveryKeys) {
  assert.ok(messages[key], `Missing message key ${key}`);
  for (const [language, value] of Object.entries(messages[key])) {
    assert.ok(value && value.trim(), `Missing ${language} translation for ${key}`);
    if (language !== 'en')
      assert.notEqual(value, messages[key].en, `Untranslated ${language} ${key}`);
  }
}
const places = {
  ca: { name: 'Viena', region: 'Viena', country: 'Àustria' },
  hu: { name: 'Bécs', region: 'Bécs', country: 'Ausztria' },
  el: { name: 'Βιέννη', region: 'Βιέννη', country: 'Αυστρία' },
  bg: { name: 'Виена', region: 'Виена', country: 'Австрия' },
  uk: { name: 'Відень', region: 'Відень', country: 'Австрія' },
  en: { name: 'Vienna', region: 'Vienna', country: 'Austria' },
  de: { name: 'Wien', region: 'Wien', country: 'Österreich' },
  zh: { name: '维也纳', region: '维也纳', country: '奥地利' },
  pt: { name: 'Viena', region: 'Viena', country: 'Áustria' },
  tr: { name: 'İzmir', region: 'İzmir', country: 'Türkiye' },
  vi: { name: 'Viên', region: 'Viên', country: 'Áo' },
  ko: { name: '빈', region: '빈', country: '오스트리아' },
};
const server = http.createServer((request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1');
  requests.push({ path: url.pathname, query: Object.fromEntries(url.searchParams) });
  response.setHeader('Content-Type', 'application/json');
  if (url.pathname === '/Users/Me') {
    response.end(
      JSON.stringify({
        Id: 'translation-account',
        Name: 'Alex',
        ServerId: 'translation-server',
      }),
    );
  } else if (
    url.pathname === '/Users/translation-account/Items/Resume' ||
    url.pathname === '/Shows/NextUp' ||
    url.pathname === '/Items'
  ) {
    response.end(JSON.stringify({ Items: [], TotalRecordCount: 0 }));
  } else if (url.pathname === '/v1/search') {
    const place = places[url.searchParams.get('language')];
    assert.ok(place, 'Geocoding must use a supported UI language');
    response.end(
      JSON.stringify({
        results: [{ ...place, admin1: place.region, latitude: 48.2085, longitude: 16.3721 }],
      }),
    );
  } else if (url.pathname === '/v1/forecast') {
    assert.equal(url.searchParams.get('temperature_unit'), 'celsius');
    response.end(JSON.stringify({ current: { temperature_2m: 14.2, weather_code: 2, is_day: 1 } }));
  } else {
    response.writeHead(404);
    response.end('{}');
  }
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
async function run(command, args) {
  await new Promise((resolve, reject) => {
    const child = spawn(command, args, { cwd: root, stdio: 'inherit' });
    const timer = setTimeout(() => {
      child.kill('SIGKILL');
      reject(new Error('Translation smoke child timed out'));
    }, 45000);
    child.on('error', (error) => {
      clearTimeout(timer);
      reject(error);
    });
    child.on('exit', (code) => {
      clearTimeout(timer);
      if (code === 0) resolve();
      else reject(new Error(`${command} exited ${code}`));
    });
  });
}
async function scenario(name, script, extra = []) {
  const dump = path.join(temporary, `${name}.json`);
  const report = path.join(out, `language-${name}-render.json`);
  await run(binary, [
    '--preferences',
    preferences,
    '--weather-test-server',
    origin,
    '--jellyfin-test-server',
    origin,
    '--script',
    script,
    '--frames',
    '120',
    '--time',
    '2026-10-21T20:41:00+02:00',
    '--screenshot',
    path.join(out, `language-${name}.png`),
    '--dump-state',
    dump,
    '--diagnostics',
    report,
    ...extra,
  ]);
  const state = JSON.parse(await fs.readFile(dump, 'utf8'));
  const render = JSON.parse(await fs.readFile(report, 'utf8'));
  assert.equal(state.error, null);
  assert.equal(
    render.capture.missing_glyphs,
    0,
    'Translated text must not become missing-character boxes',
  );
  assert.equal(render.capture.glyph_failures, 0);
  assert.equal(
    render.capture.missing_images,
    0,
    'Settings icons and other translated-screen artwork must be present',
  );
  return state;
}
function contains(state, key, language) {
  assert.ok(state.ui_text.includes(messages[key][language]), `Missing rendered ${key}/${language}`);
}
function containsWeatherCondition(state, language) {
  const city = state.preferences.weather_location.name;
  assert.ok(
    state.ui_text.includes(`${city} · ${messages.partlyCloudy[language]}`),
    `Missing combined city and translated condition/${language}`,
  );
}
const picker = 'settings,enter,down,enter';
const widgetsPage = 'settings,down,down,down,down,down,down,enter';
const weatherPage = `${widgetsPage},down,right,right,right,right,enter,enter`;
const inputsPage = 'settings,down,down,down,enter';
const backgroundsPage = 'settings,down,down,down,down,down,enter';
const manageApps = 'settings,down,down,enter,enter';
const location = `${weatherPage},enter`;
try {
  if (process.env.LUMA_SMOKE_SKIP_BUILD !== '1')
    await run('cargo', ['build', '--locked', '--package', 'luma']);
  const credentials = path.join(temporary, 'credentials', 'jellyfin.json');
  const writeConnectedCredentials = async (accountId) => {
    await fs.mkdir(path.dirname(credentials), { recursive: true, mode: 0o700 });
    await fs.rm(credentials, { force: true });
    await fs.writeFile(
      credentials,
      JSON.stringify({
        server_url: 'http://jellyfin.local',
        account_id: accountId,
        access_token: 'translation-token',
        device_id: 'translation-device',
      }),
      { mode: 0o600 },
    );
    await fs.chmod(credentials, 0o600);
  };
  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
      jellyfin_server_url: 'http://jellyfin.local',
      jellyfin_server_name: 'Wohnzimmer',
      jellyfin_account_id: 'translation-account',
      jellyfin_account_name: 'Alex',
      jellyfin_signed_out: false,
    }),
  );
  await writeConnectedCredentials('translation-account');
  const languages = await scenario('picker-en', picker);
  assert.equal(languages.subpage, 'Language');
  for (const name of ['Català', 'English', 'Deutsch', '简体中文', 'Español', 'Português (Brasil)'])
    assert.ok(languages.ui_text.includes(name));

  const german = await scenario('de-home', `${picker},up,enter,home`);
  assert.equal(german.preferences.language, 'de');
  contains(german, 'setWeatherLocation', 'de');
  assert.ok(!german.ui_text.includes('Netflix'), 'Home remains artwork-only');
  const persisted = await scenario('de-settings', 'settings');
  assert.equal(persisted.preferences.language, 'de');
  contains(persisted, 'language', 'de');
  contains(persisted, 'content', 'de');
  const germanContent = await scenario('de-content', 'settings,down,down,down,down,enter,enter');
  assert.equal(germanContent.subpage, 'Jellyfin');
  for (const key of ['jellyfinPlaybackApp', 'jellyfinHomeRows', 'jellyfinSignOut'])
    contains(germanContent, key, 'de');
  const currentPreferences = JSON.parse(await fs.readFile(preferences, 'utf8'));
  await fs.rm(path.join(temporary, 'credentials'), { recursive: true, force: true });
  await fs.writeFile(
    preferences,
    JSON.stringify({
      ...currentPreferences,
      language: 'de',
      jellyfin_signed_out: true,
      jellyfin_account_id: '',
      jellyfin_account_name: '',
      jellyfin_server_name: 'Wohnzimmer',
      jellyfin_server_url: '',
    }),
  );
  const germanAuth = await scenario(
    'de-jellyfin-auth',
    'settings,down,down,down,down,enter,enter,await-jellyfin',
  );
  assert.equal(germanAuth.subpage, 'Jellyfin');
  assert.equal(germanAuth.jellyfin_status, 'NotConnected');
  for (const key of [
    'jellyfinServerAddress',
    'jellyfinConnect',
    'jellyfinUsePasswordInstead',
    'jellyfinNoServersFound',
    'jellyfinRefreshServers',
  ])
    contains(germanAuth, key, 'de');
  await fs.writeFile(preferences, JSON.stringify(currentPreferences));

  const chinese = await scenario(
    'zh-home',
    `${picker},${Array(18).fill('down').join(',')},enter,home`,
  );
  assert.equal(chinese.preferences.language, 'zh');
  contains(chinese, 'setWeatherLocation', 'zh');
  assert.ok(!chinese.ui_text.includes('Netflix'));
  assert.ok(chinese.ui_text.includes('10月21日星期三'));
  const chineseSettings = await scenario('zh-settings', 'settings');
  contains(chineseSettings, 'language', 'zh');

  const selected = await scenario(
    'zh-weather',
    `${location},type:Vienna,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(selected.preferences.weather_location.name, '维也纳');
  containsWeatherCondition(selected, 'zh');
  assert.equal(requests.find((request) => request.path === '/v1/search').query.language, 'zh');
  const forecasts = requests.filter((request) => request.path === '/v1/forecast').length;
  const changed = await scenario(
    'de-weather',
    `${picker},${Array(18).fill('up').join(',')},enter,home,await-weather`,
  );
  assert.equal(changed.preferences.language, 'de');
  assert.equal(changed.preferences.weather_location.name, '维也纳');
  containsWeatherCondition(changed, 'de');
  assert.equal(
    requests.filter((request) => request.path === '/v1/forecast').length,
    forecasts,
    'Language changes reuse weather cache',
  );
  const germanPlace = await scenario(
    'de-search',
    `${location},type:Wien,back,enter,await-search,down,enter`,
  );
  assert.equal(germanPlace.preferences.weather_location.name, 'Wien');
  assert.equal(
    requests.filter((request) => request.path === '/v1/search').at(-1).query.language,
    'de',
  );

  const germanDialog = await scenario('de-dialog', manageApps);
  contains(germanDialog, 'removeFavorite', 'de');
  contains(germanDialog, 'hideApp', 'de');
  const saved = JSON.parse(await fs.readFile(preferences, 'utf8'));
  await fs.writeFile(preferences, JSON.stringify({ ...saved, language: 'zh' }));
  const chineseDialog = await scenario('zh-dialog', manageApps);
  contains(chineseDialog, 'removeFavorite', 'zh');
  contains(chineseDialog, 'hideApp', 'zh');
  const input = await scenario('zh-input-options', `${inputsPage},enter`);
  for (const key of ['stateOn', 'stateOff', 'stateAuto', 'inputWhenConnected'])
    contains(input, key, 'zh');
  const customId = `custom-${'2'.repeat(32)}`;
  const customDirectory = path.join(temporary, 'wallpapers', customId);
  await fs.mkdir(customDirectory, { recursive: true });
  await fs.copyFile(
    path.join(out, 'assets/wallpapers/midnight.jpg'),
    path.join(customDirectory, 'wallpaper.jpg'),
  );
  await fs.copyFile(
    path.join(out, 'assets/thumbnails/midnight.jpg'),
    path.join(customDirectory, 'thumbnail.jpg'),
  );
  await fs.writeFile(path.join(customDirectory, 'metadata.json'), JSON.stringify({ id: customId }));
  const background = await scenario('zh-background', backgroundsPage);
  for (const key of ['background', 'uploadWallpaper']) contains(background, key, 'zh');
  assert.deepEqual(background.focus, { Background: 0 });
  // Background thumbnails have no captions; their actions are translated in the popup.
  const backgroundOptions = await scenario(
    'zh-background-options',
    `${backgroundsPage},right,enter`,
  );
  assert.equal(backgroundOptions.modal, true);
  assert.equal(backgroundOptions.focus, 'UseBackground');
  for (const key of ['useBackground', 'deleteBackground']) contains(backgroundOptions, key, 'zh');
  const keyboard = await scenario('zh-keyboard', `${location},type:Vienna`);
  for (const key of ['cityPostcode', 'space', 'delete', 'clear', 'done'])
    contains(keyboard, key, 'zh');
  const widgetSettings = await scenario('zh-widget-manager', widgetsPage);
  assert.equal(widgetSettings.focus, 'WidgetAdd');
  for (const key of ['widgets', 'addWidget', 'resetWidgets']) contains(widgetSettings, key, 'zh');
  const weatherSettings = await scenario('zh-weather-settings', weatherPage);
  assert.equal(weatherSettings.subpage, 'Weather');
  assert.equal(weatherSettings.focus, 'WeatherLocation');
  assert.ok(!weatherSettings.ui_text.includes(messages.showWidget.zh));
  for (const key of ['widgets', 'location', 'temperature', 'weatherStyle'])
    contains(weatherSettings, key, 'zh');
  assert.ok(
    !weatherSettings.ui_text.some((label) => label.includes('Open-Meteo')),
    'Weather credit is not shown in the UI',
  );

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const portuguese = await scenario(
    'pt-home',
    `${picker},${Array(7).fill('down').join(',')},enter,home`,
  );
  assert.equal(portuguese.preferences.language, 'pt');
  contains(portuguese, 'setWeatherLocation', 'pt');
  assert.ok(portuguese.ui_text.includes('QUARTA-FEIRA, 21 DE OUTUBRO'));
  assert.ok(!portuguese.ui_text.includes('Netflix'), 'Home remains artwork-only in Portuguese');
  const portugueseSettings = await scenario('pt-settings', 'settings');
  assert.equal(
    portugueseSettings.preferences.language,
    'pt',
    'Portuguese is restored after restart',
  );
  assert.ok(portugueseSettings.ui_text.includes('Português (Brasil)'));
  for (const key of ['language', 'clock']) contains(portugueseSettings, key, 'pt');
  assert.equal(JSON.parse(await fs.readFile(preferences, 'utf8')).language, 'pt');

  const portugueseDialog = await scenario('pt-dialog', manageApps);
  for (const key of ['removeFavorite', 'hideApp']) contains(portugueseDialog, key, 'pt');
  const portugueseKeyboard = await scenario('pt-keyboard', `${location},type:Vienna`);
  for (const key of ['cityPostcode', 'space', 'delete', 'clear', 'done'])
    contains(portugueseKeyboard, key, 'pt');
  const portugueseInputs = await scenario('pt-input-options', `${inputsPage},enter`);
  for (const key of ['stateOn', 'stateOff', 'stateAuto', 'inputWhenConnected'])
    contains(portugueseInputs, key, 'pt');

  const portugueseWeather = await scenario(
    'pt-weather',
    `${location},type:Viena,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(portugueseWeather.preferences.language, 'pt');
  assert.equal(portugueseWeather.preferences.weather_location.name, 'Viena');
  assert.equal(portugueseWeather.preferences.weather_location.country, 'Áustria');
  containsWeatherCondition(portugueseWeather, 'pt');
  assert.equal(
    requests.filter((request) => request.path === '/v1/search').at(-1).query.language,
    'pt',
    'Geocoding must use the Portuguese locale',
  );

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const portuguesePicker = `${picker},${Array(7).fill('down').join(',')}`;
  const portugueseFocused = await scenario('pt-picker', portuguesePicker);
  assert.deepEqual(portugueseFocused.focus, { Choice: 9 });
  assert.equal(portugueseFocused.scroll, 0, 'The first ten language rows fit without scrolling');
  const swedishPicker = `${portuguesePicker},down`;
  const swedishFocused = await scenario('sv-picker', swedishPicker);
  assert.deepEqual(swedishFocused.focus, { Choice: 10 });
  assert.ok(swedishFocused.scroll > 0, 'Swedish must scroll fully into view');
  const vietnamesePicker = `${swedishPicker},down`;
  const vietnameseFocused = await scenario('vi-picker', vietnamesePicker);
  assert.deepEqual(vietnameseFocused.focus, { Choice: 11 });
  assert.ok(vietnameseFocused.ui_text.includes('Tiếng Việt'));
  const turkishPicker = `${vietnamesePicker},down`;
  const turkishFocused = await scenario('tr-picker', turkishPicker);
  assert.deepEqual(turkishFocused.focus, { Choice: 12 });
  assert.ok(turkishFocused.ui_text.includes('Türkçe'));
  const ukrainianPicker = `${turkishPicker},down,down,down,down,down`;
  const ukrainianFocused = await scenario('uk-picker', ukrainianPicker);
  assert.deepEqual(ukrainianFocused.focus, { Choice: 17 });
  assert.ok(ukrainianFocused.ui_text.includes('Українська'));
  const hebrewPicker = `${ukrainianPicker},down`;
  const hebrewFocused = await scenario('he-picker', hebrewPicker);
  assert.deepEqual(hebrewFocused.focus, { Choice: 18 });
  assert.ok(hebrewFocused.ui_text.includes('עברית'));
  const chineseFocused = await scenario('zh-picker-last', `${hebrewPicker},down`);
  assert.deepEqual(chineseFocused.focus, { Choice: 19 });
  assert.ok(chineseFocused.scroll > 0, 'Simplified Chinese must scroll fully into view');
  assert.ok(chineseFocused.ui_text.includes('简体中文'));
  const vietnamese = await scenario('vi-home', `${vietnamesePicker},enter,home`);
  assert.equal(vietnamese.preferences.language, 'vi');
  contains(vietnamese, 'setWeatherLocation', 'vi');
  assert.ok(vietnamese.ui_text.includes('THỨ TƯ, 21 THÁNG 10'));
  assert.ok(!vietnamese.ui_text.includes('Netflix'), 'Home remains artwork-only');
  assert.equal(JSON.parse(await fs.readFile(preferences, 'utf8')).language, 'vi');

  const vietnameseSettings = await scenario('vi-settings', 'settings');
  assert.equal(vietnameseSettings.preferences.language, 'vi', 'Vietnamese survives a restart');
  assert.ok(vietnameseSettings.ui_text.includes('Tiếng Việt'));
  for (const key of ['language', 'clock']) contains(vietnameseSettings, key, 'vi');
  const vietnameseOptions = await scenario('vi-app-options', manageApps);
  for (const key of ['open', 'removeFavorite', 'hideApp', 'deleteApp'])
    contains(vietnameseOptions, key, 'vi');
  const deleteConfirmation = `${manageApps},down,down,down,down,enter`;
  const vietnameseDelete = await scenario('vi-delete-confirm', deleteConfirmation);
  assert.equal(vietnameseDelete.focus, 'CancelDelete');
  contains(vietnameseDelete, 'cancel', 'vi');
  contains(vietnameseDelete, 'deleteApp', 'vi');
  assert.ok(
    vietnameseDelete.ui_text.includes(messages.deleteAppWarning.vi.replace('{app}', 'Netflix')),
    'The deletion warning must be Vietnamese and preserve the installed app name',
  );
  const vietnameseCancel = await scenario('vi-delete-cancel', `${deleteConfirmation},enter`);
  assert.deepEqual(vietnameseCancel.focus, { Option: 2 });
  assert.ok(vietnameseCancel.apps.includes('netflix'), 'Cancel must not delete the app');
  const vietnameseKeyboard = await scenario('vi-keyboard', `${location},type:Vienna`);
  for (const key of ['cityPostcode', 'space', 'delete', 'clear', 'done'])
    contains(vietnameseKeyboard, key, 'vi');

  const vietnameseWeather = await scenario(
    'vi-weather',
    `${location},type:Viên,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(vietnameseWeather.preferences.weather_location.name, 'Viên');
  assert.equal(vietnameseWeather.preferences.weather_location.country, 'Áo');
  containsWeatherCondition(vietnameseWeather, 'vi');
  const vietnameseSearch = requests.filter((request) => request.path === '/v1/search').at(-1);
  assert.equal(vietnameseSearch.query.language, 'vi', 'Geocoding must use the Vietnamese locale');
  assert.equal(vietnameseSearch.query.name, 'Viên', 'Accented queries must round-trip unchanged');
  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const turkish = await scenario('tr-home', `${turkishPicker},enter,home`);
  assert.equal(turkish.preferences.language, 'tr');
  assert.ok(turkish.ui_text.includes('21 EKİM ÇARŞAMBA'));
  contains(turkish, 'setWeatherLocation', 'tr');
  const turkishSettings = await scenario('tr-settings', 'settings');
  assert.equal(turkishSettings.preferences.language, 'tr', 'Turkish survives a restart');
  for (const key of ['language', 'clock']) contains(turkishSettings, key, 'tr');
  const turkishWeather = await scenario(
    'tr-weather',
    `${location},type:İzmir,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(turkishWeather.preferences.weather_location.name, 'İzmir');
  containsWeatherCondition(turkishWeather, 'tr');
  const turkishSearch = requests.filter((request) => request.path === '/v1/search').at(-1);
  assert.equal(turkishSearch.query.language, 'tr');
  assert.equal(turkishSearch.query.name, 'İzmir');

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const traditionalPicker = `${picker},${Array(18).fill('down').join(',')}`;
  const traditionalFocused = await scenario('zh-tw-picker', traditionalPicker);
  assert.deepEqual(traditionalFocused.focus, { Choice: 20 });
  assert.ok(traditionalFocused.scroll > 0);
  assert.ok(traditionalFocused.ui_text.includes('繁體中文'));
  const traditional = await scenario('zh-tw-home', `${traditionalPicker},enter,home`);
  assert.equal(traditional.preferences.language, 'zh-tw');
  contains(traditional, 'setWeatherLocation', 'zh-tw');
  assert.ok(traditional.ui_text.includes('10月21日星期三'));
  assert.ok(!traditional.ui_text.includes('Netflix'));
  const traditionalSettings = await scenario('zh-tw-settings', 'settings');
  assert.equal(traditionalSettings.preferences.language, 'zh-tw');
  for (const key of ['language', 'clock']) contains(traditionalSettings, key, 'zh-tw');
  const traditionalWeather = await scenario(
    'zh-tw-weather',
    `${location},type:Vienna,back,enter,await-search,down,enter,home,await-weather`,
  );
  containsWeatherCondition(traditionalWeather, 'zh-tw');
  assert.equal(
    requests.filter((request) => request.path === '/v1/search').at(-1).query.language,
    'zh',
  );

  const hebrew = await scenario('he-home', `${picker},up,up,enter,home`);
  assert.equal(hebrew.preferences.language, 'he');
  const hebrewSettings = await scenario('he-settings', 'settings');
  assert.equal(hebrewSettings.preferences.language, 'he');
  for (const key of ['language', 'clock']) contains(hebrewSettings, key, 'he');

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const catalan = await scenario('ca-home', `${picker},up,up,enter,home`);
  assert.equal(catalan.preferences.language, 'ca');
  contains(catalan, 'setWeatherLocation', 'ca');
  assert.ok(catalan.ui_text.includes('DIMECRES, 21 D’OCTUBRE'));
  assert.ok(!catalan.ui_text.includes('Netflix'));

  const catalanSettings = await scenario('ca-settings', 'settings');
  assert.equal(catalanSettings.preferences.language, 'ca', 'Catalan survives a restart');
  assert.ok(catalanSettings.ui_text.includes('Català'));
  contains(catalanSettings, 'language', 'ca');
  const catalanDelete = await scenario('ca-delete-confirm', deleteConfirmation);
  contains(catalanDelete, 'cancel', 'ca');
  assert.ok(
    catalanDelete.ui_text.includes(messages.deleteAppWarning.ca.replace('{app}', 'Netflix')),
  );
  const catalanWeather = await scenario(
    'ca-weather',
    `${location},type:Viena,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(catalanWeather.preferences.weather_location.country, 'Àustria');
  containsWeatherCondition(catalanWeather, 'ca');
  assert.equal(
    requests.filter((request) => request.path === '/v1/search').at(-1).query.language,
    'ca',
  );

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const hungarianPicker = `${picker},${Array(4).fill('down').join(',')}`;
  const hungarianFocused = await scenario('hu-picker', hungarianPicker);
  assert.deepEqual(hungarianFocused.focus, { Choice: 6 });
  assert.equal(hungarianFocused.scroll, 0);
  assert.ok(hungarianFocused.ui_text.includes('Magyar'));
  const hungarian = await scenario('hu-home', `${hungarianPicker},enter,home`);
  assert.equal(hungarian.preferences.language, 'hu');
  contains(hungarian, 'setWeatherLocation', 'hu');
  assert.ok(hungarian.ui_text.includes('2026. OKTÓBER 21., SZERDA'));
  const hungarianSettings = await scenario('hu-settings', 'settings');
  assert.ok(hungarianSettings.ui_text.includes('Magyar'));
  contains(hungarianSettings, 'language', 'hu');
  const hungarianWidgets = await scenario('hu-widget-manager', widgetsPage);
  assert.equal(hungarianWidgets.focus, 'WidgetAdd');
  for (const key of ['widgets', 'addWidget', 'resetWidgets']) contains(hungarianWidgets, key, 'hu');
  const hungarianWeather = await scenario(
    'hu-weather',
    `${location},type:Bécs,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(hungarianWeather.preferences.weather_location.name, 'Bécs');
  assert.equal(hungarianWeather.preferences.weather_location.country, 'Ausztria');
  containsWeatherCondition(hungarianWeather, 'hu');
  assert.equal(
    requests.filter((request) => request.path === '/v1/search').at(-1).query.language,
    'hu',
  );

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const greekPicker = `${picker},${Array(12).fill('down').join(',')}`;
  const greekFocused = await scenario('el-picker', greekPicker);
  assert.deepEqual(greekFocused.focus, { Choice: 14 });
  assert.ok(greekFocused.scroll > 0, 'Greek must scroll fully into view');
  assert.ok(greekFocused.ui_text.includes('Ελληνικά'));
  const greek = await scenario('el-home', `${greekPicker},enter,home`);
  assert.equal(greek.preferences.language, 'el');
  contains(greek, 'setWeatherLocation', 'el');
  assert.ok(greek.ui_text.includes('ΤΕΤΑΡΤΗ 21 ΟΚΤΩΒΡΙΟΥ'));
  assert.ok(!greek.ui_text.includes('Netflix'), 'Home remains artwork-only');
  const greekSettings = await scenario('el-settings', 'settings');
  assert.equal(greekSettings.preferences.language, 'el', 'Greek survives a restart');
  assert.ok(greekSettings.ui_text.includes('Ελληνικά'));
  for (const key of ['language', 'clock']) contains(greekSettings, key, 'el');
  const greekDelete = await scenario('el-delete-confirm', deleteConfirmation);
  assert.equal(greekDelete.focus, 'CancelDelete');
  contains(greekDelete, 'cancel', 'el');
  assert.ok(
    greekDelete.ui_text.includes(messages.deleteAppWarning.el.replace('{app}', 'Netflix')),
    'The deletion warning must be Greek and preserve the installed app name',
  );
  const greekKeyboard = await scenario('el-keyboard', `${location},type:Vienna`);
  for (const key of ['cityPostcode', 'space', 'delete', 'clear', 'done'])
    contains(greekKeyboard, key, 'el');
  const greekWeather = await scenario(
    'el-weather',
    `${location},type:Βιέννη,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(greekWeather.preferences.weather_location.name, 'Βιέννη');
  assert.equal(greekWeather.preferences.weather_location.country, 'Αυστρία');
  containsWeatherCondition(greekWeather, 'el');
  const greekSearch = requests.filter((request) => request.path === '/v1/search').at(-1);
  assert.equal(greekSearch.query.language, 'el', 'Geocoding must use the Greek locale');
  assert.equal(greekSearch.query.name, 'Βιέννη', 'Greek queries must round-trip unchanged');

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const bulgarianPicker = `${greekPicker},down`;
  const bulgarianFocused = await scenario('bg-picker', bulgarianPicker);
  assert.deepEqual(bulgarianFocused.focus, { Choice: 15 });
  assert.ok(bulgarianFocused.scroll > 0, 'Bulgarian must scroll fully into view');
  assert.ok(bulgarianFocused.ui_text.includes('Български'));
  const bulgarian = await scenario('bg-home', `${bulgarianPicker},enter,home`);
  assert.equal(bulgarian.preferences.language, 'bg');
  contains(bulgarian, 'setWeatherLocation', 'bg');
  assert.ok(bulgarian.ui_text.includes('СРЯДА, 21 ОКТОМВРИ'));
  assert.ok(!bulgarian.ui_text.includes('Netflix'), 'Home remains artwork-only');
  const bulgarianSettings = await scenario('bg-settings', 'settings');
  assert.equal(bulgarianSettings.preferences.language, 'bg', 'Bulgarian survives a restart');
  assert.ok(bulgarianSettings.ui_text.includes('Български'));
  for (const key of ['language', 'clock']) contains(bulgarianSettings, key, 'bg');
  const bulgarianDelete = await scenario('bg-delete-confirm', deleteConfirmation);
  assert.equal(bulgarianDelete.focus, 'CancelDelete');
  contains(bulgarianDelete, 'cancel', 'bg');
  assert.ok(
    bulgarianDelete.ui_text.includes(messages.deleteAppWarning.bg.replace('{app}', 'Netflix')),
    'The deletion warning must be Bulgarian and preserve the installed app name',
  );
  const bulgarianKeyboard = await scenario('bg-keyboard', `${location},type:Vienna`);
  for (const key of ['cityPostcode', 'space', 'delete', 'clear', 'done'])
    contains(bulgarianKeyboard, key, 'bg');
  const bulgarianWeather = await scenario(
    'bg-weather',
    `${location},type:Виена,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(bulgarianWeather.preferences.weather_location.name, 'Виена');
  assert.equal(bulgarianWeather.preferences.weather_location.country, 'Австрия');
  containsWeatherCondition(bulgarianWeather, 'bg');
  const bulgarianSearch = requests.filter((request) => request.path === '/v1/search').at(-1);
  assert.equal(bulgarianSearch.query.language, 'bg', 'Geocoding must use the Bulgarian locale');
  assert.equal(bulgarianSearch.query.name, 'Виена', 'Cyrillic queries must round-trip unchanged');

  // From Bulgarian, move past Russian to Ukrainian.
  const ukrainian = await scenario('uk-home', `${picker},down,down,enter,home`);
  assert.equal(ukrainian.preferences.language, 'uk');
  assert.ok(ukrainian.ui_text.includes('СЕРЕДА, 21 ЖОВТНЯ'));
  const ukrainianSettings = await scenario('uk-settings', 'settings');
  assert.equal(ukrainianSettings.preferences.language, 'uk', 'Ukrainian survives a restart');
  assert.ok(ukrainianSettings.ui_text.includes('Українська'));
  contains(ukrainianSettings, 'language', 'uk');
  const ukrainianWeather = await scenario(
    'uk-weather',
    `${location},type:Відень,back,enter,await-search,down,enter,home,await-weather`,
  );
  assert.equal(ukrainianWeather.preferences.weather_location.name, 'Відень');
  containsWeatherCondition(ukrainianWeather, 'uk');
  assert.equal(
    requests.filter((request) => request.path === '/v1/search').at(-1).query.language,
    'uk',
  );

  await fs.writeFile(
    preferences,
    JSON.stringify({
      language: 'en',
      reduced_motion: true,
      weather_style: 'standard',
      weather_position: { column: 4, row: 0 },
    }),
  );
  const koreanPicker = `${picker},${Array(19).fill('down').join(',')}`;
  const koreanFocused = await scenario('ko-picker', koreanPicker);
  assert.deepEqual(koreanFocused.focus, { Choice: 21 });
  assert.ok(koreanFocused.scroll > 0, 'Korean must scroll fully into view');
  assert.ok(koreanFocused.ui_text.includes('한국어'));
  const korean = await scenario('ko-home', `${koreanPicker},enter,home`);
  assert.equal(korean.preferences.language, 'ko');
  contains(korean, 'setWeatherLocation', 'ko');
  assert.ok(korean.ui_text.includes('10월 21일 수요일'));
  assert.ok(!korean.ui_text.includes('Netflix'), 'Home remains artwork-only');
  const koreanSettings = await scenario('ko-settings', 'settings');
  assert.equal(koreanSettings.preferences.language, 'ko', 'Korean survives a restart');
  assert.ok(koreanSettings.ui_text.includes('한국어'));
  for (const key of ['language', 'clock']) contains(koreanSettings, key, 'ko');
  const koreanDelete = await scenario('ko-delete-confirm', deleteConfirmation);
  assert.equal(koreanDelete.focus, 'CancelDelete');
  contains(koreanDelete, 'cancel', 'ko');
  assert.ok(
    koreanDelete.ui_text.includes(messages.deleteAppWarning.ko.replace('{app}', 'Netflix')),
    'The deletion warning must be Korean and preserve the installed app name',
  );
  const koreanKeyboard = await scenario('ko-keyboard', `${location},type:Vienna`);
  for (const key of ['cityPostcode', 'space', 'delete', 'clear', 'done'])
    contains(koreanKeyboard, key, 'ko');
  const koreanWeather = await scenario(
    'ko-weather',
    `${location},type:비엔나,back,enter,await-search,down,enter,home,await-weather`,
  );
  const koreanSearch = requests.filter((request) => request.path === '/v1/search').at(-1);
  assert.equal(koreanSearch.query.language, 'ko', 'Geocoding must use the Korean locale');
  assert.equal(koreanSearch.query.name, '비엔나', 'Hangul queries must round-trip unchanged');
  assert.equal(koreanWeather.preferences.weather_location.name, '빈');
  assert.equal(koreanWeather.preferences.weather_location.country, '오스트리아');
  containsWeatherCondition(koreanWeather, 'ko');

  console.log(
    'Native translation checks passed: saved language selection, shared labels, locale formatting, accented, Greek, Cyrillic, Chinese and Korean glyphs, deletion dialogs, localized geocoding/weather and unchanged app names.',
  );
} finally {
  server.closeAllConnections();
  await new Promise((resolve) => server.close(resolve));
  await fs.rm(path.join(temporary, 'credentials'), { recursive: true, force: true });
  await fs.rm(temporary, { recursive: true, force: true });
}
