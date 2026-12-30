// Use the built-in Weather Forecast sample for both loopback forecasts and native captures.
import fs from 'node:fs/promises';

const sample = JSON.parse(
  await fs.readFile(
    new URL('../skills/luma-widget/examples/weather-timeline.json', import.meta.url),
    'utf8',
  ),
);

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
    show_weather_forecast: true,
    weather_forecast_position: { column: 0, row: 1 },
    weather_forecast_small: width === 2,
  };
}
