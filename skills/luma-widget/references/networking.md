# JSON feeds and preview fixtures

Only Luma can perform requests. Lua receives data, never a network client.
Settings cannot interpolate URL parameters. Leave the URL empty and LAN off
for offline widgets. A feed is a read-only GET; actions are separate.

- Public: HTTPS with public IPv4 resolution. LAN: explicitly enable LAN and
  use a literal private IPv4 address over HTTP or HTTPS.
- Maximum 2048-byte ASCII URL, 64 KiB JSON response, five-second timeout.
  No redirects, proxies, embedded credentials or script-supplied headers.
- Paired devices can read source, URLs and settings. Prefer an owner-controlled
  service that exposes only the required fields. Never put secrets in Lua or
  the editor. A named JSON feed can reference an `auth` alias provisioned
  separately by the owner for that exact URL (not images). A LAN feed needs a
  grant that also allows LAN. The owner's grant chooses `Authorization: Bearer`
  or one `X-` header such as `X-Plex-Token`. The alias is not a token. Preview
  never resolves it. For a script to share, prefer a
  [connection](api.md#connections): the owner enters its token under **Configure**.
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

A named feed or image can include `"refresh":600` (60–86400 seconds).
Without it the widget interval applies. Use `ctx.status.feeds.calendar` to
read optional `updated` (Unix seconds) and `stale`. A new render is not
proof of a new reading. Preview has empty status maps and no saved state.

## Action bindings

For `ui.button {label="Kitchen", action="switchOn"}`, supply an
**actions · JSON** object separately, for example:

```json
{ "switchOn": { "url": "http://192.168.1.10/on", "lan": true, "method": "POST" } }
```

Replace the sample URL. Bind up to 12 names to a fixed GET, HEAD, POST,
PUT, PATCH or DELETE without a body, with the usual public/LAN policy, or `{"app":"com.example.app"}` for an
installed, visible app. No custom body, headers, tokens or deep links. Only
explicit activation can send a request; never simulate one in Preview. Luma
forces a refresh on success and keeps the last reading on failure. Unknown
bindings and stale readings cannot trigger actions.

## Primary feed

A primary URL or a plain sample without named feeds replaces native provider data. A Weather
copy also understands Open-Meteo `current` data. Request
`current=temperature_2m,weather_code,is_day` in Celsius and preview with
`{"current":{"temperature_2m":14.2,"weather_code":2,"is_day":1}}`. Luma
derives the localized condition, icon and formatted temperature. The source
widget's location label and unit still apply. For daily forecasts use the
raw feed example below without a provider.

For a Weather copy that should follow a selected location, the owner can
instead set the **mirror** option and enter a public HTTPS endpoint without
query or fragment, e.g. `https://mirror.example.org/v1/forecast`. This sends
that Weather instance's selected coordinates to the mirror. Luma builds the
query and exposes normalized fields including optional `forecast`, not raw
mirror JSON. Clear the URL to return to the native provider.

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
