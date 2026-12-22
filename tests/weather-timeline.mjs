// Use the editor's offline sample for both loopback forecasts and native captures.
import fs from 'node:fs/promises';

const example = new URL('../skills/luma-widget/examples/weather-timeline.lua', import.meta.url);
const code = await fs.readFile(example, 'utf8');
const sample = JSON.parse(await fs.readFile(new URL('weather-timeline.json', example), 'utf8'));

function series(rows) {
  const keys = new Set(rows.flatMap(Object.keys));
  keys.delete('weekday');
  keys.delete('icon');
  return Object.fromEntries([...keys].map((key) => [key, rows.map((row) => row[key] ?? 0)]));
}

export const forecast = {
  current: {
    ...sample.forecast.current,
    temperature_2m: sample.temperature,
    weather_code: 2,
    is_day: 1,
  },
  hourly: series(sample.forecast.hourly),
  daily: series(sample.forecast.daily),
};

export function timeline(width) {
  return {
    show_weather: false,
    lua_widgets: {
      0: {
        enabled: true,
        revision: '12345678',
        position: { column: 0, row: 1 },
        manifest: {
          name: 'Weather forecast',
          width,
          height: 2,
          sizes: [
            [4, 2],
            [2, 2],
          ],
          provider: 'weather',
          forecast: true,
          refresh: 900,
        },
        source: { size: [width, 2], code },
      },
    },
  };
}
