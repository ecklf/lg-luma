# JSON feeds and preview fixtures

Luma performs one read-only GET per configured URL per widget refresh.
Lua receives `ctx.data`, never a network client. Settings cannot interpolate
URL parameters. Leave the URL empty and LAN off for offline widgets.

- Public: HTTPS with public IPv4 resolution. LAN: explicitly enable LAN and
  use a literal private IPv4 address over HTTP or HTTPS.
- Maximum 2048-byte ASCII URL, 64 KiB JSON response, five-second timeout.
  No redirects, proxies, embedded credentials, custom headers or POSTs.
- Paired devices can read source, URLs and settings. For authentication
  or dynamic queries, have an owner-controlled service
  expose only the required fields. Keep credentials on that service.
- Preview uses sample JSON only. A failed refresh marks the previous good
  card stale for the current launcher session. Save validates the manifest;
  preview the render function separately.

## Supplementary feeds

Leave the primary URL empty to keep native `ctx.data`. In **ctx.feeds · JSON · GET**
enter up to three named sources, each with its own LAN permission:

```json
{
  "calendar": { "url": "https://example.org/calendar.json" },
  "lights": { "url": "http://192.168.1.10/status", "lan": true }
}
```

Names start with an ASCII letter and contain up to 32 ASCII letters, digits
or underscores. With named feeds configured, preview with
`{"feeds":{"calendar":{"name_day":"Ada"},"lights":{"on":3}}}`. An optional
top-level `data` replaces `ctx.data` in the preview. Lua reads
`ctx.feeds.calendar` and `ctx.feeds.lights`. Guard missing data. If a request
fails, its previous response is retained and the card is marked stale.

## Primary feed

A primary URL or a plain sample without named feeds replaces native provider data. A Weather
copy also understands Open-Meteo `current` data. Request
`current=temperature_2m,weather_code,is_day` in Celsius and preview with
`{"current":{"temperature_2m":14.2,"weather_code":2,"is_day":1}}`. Luma
derives the localized condition, icon and formatted temperature. The source
widget's location label and unit still apply. For daily forecasts use the
raw feed example below without a provider.

## Images

Configure up to two named images under **ui.image · JSON · GET**, e.g.
`{"poster":{"url":"https://example.org/poster.jpg"}}`. Names and LAN
permissions follow the feed rules. Use `ui.image("poster")` in Lua. URLs
cannot come from Lua or feed responses. The TV accepts PNG, JPEG and WebP
up to 512 KiB and 1024×1024 per image. It decodes thumbnails up to 320×280
off the UI thread, retains the last good image on error and shows a placeholder
until available. Preview does not fetch images.

## Forecast example

For [forecast.lua](../examples/forecast.lua), replace the example host and
coordinates with the owner's Open-Meteo-compatible endpoint:

```text
https://mirror.example.org/v1/forecast?latitude=52.52&longitude=13.41&daily=temperature_2m_min,temperature_2m_max&timezone=auto&forecast_days=3
```

Settings: `{"city":"Berlin"}`. Preview:

```json
{
  "daily": {
    "time": ["2026-04-01", "2026-04-02", "2026-04-03"],
    "temperature_2m_min": [5, 6, 7],
    "temperature_2m_max": [12, 15, 16]
  }
}
```

Expect a `5° – 12°` headline. This feed is independent of built-in Weather.

## Watchlist example

For [watchlist.lua](../examples/watchlist.lua), use `{}` settings and preview:

```json
{ "quotes": [{ "symbol": "ACME", "price": 42, "history": [0.2, 0.5, 0.8] }] }
```

Expect `ACME`, `42.00` and three bars. The example assumes a nonempty
array. For feeds that can legitimately return `{"quotes":[]}`, return
`ui.card {ui.text("No quotes")}` before computing the rotation index.
