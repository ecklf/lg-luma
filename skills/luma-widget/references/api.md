# Luma Widget SDK v1: Lua contract

Return one table from a UTF-8 Lua 5.4 source file:

```lua
return {
    name = "Weekend", size = {1, 1}, refresh = 3600,
    render = function(ctx)
        local days = math.max(0, 6 - ctx.time.weekday)
        return ui.card {
            ui.text(ctx.settings.title or "Days until the weekend"),
            ui.number(days)
        }
    end
}
```

- `name`: nonblank, single line, at most 28 characters.
- `size`: `{columns, rows}` with 1–4 columns and 1–2 rows.
- `refresh`: integer seconds, 60–86400, default 300. Home refreshes only
  while visible. Use minute precision or coarser for clocks and countdowns.
- `render(ctx)`: returns a [card](layout.md). Each run starts in a fresh VM.
  Keep the manifest independent of time, randomness and data.
- `ctx.time`: local `year`, `month`, `day`, `weekday` (Monday 1 through Sunday 7),
  `hour` (0–23), `minute` and `unix` (seconds since Unix epoch).
- `ctx.settings`: JSON object, default `{}`. Example: `{"title":"Weekend in"}`.
- `ctx.data`: provider data, parsed [feed](networking.md) or sample JSON. Arrays start at 1.
  Check types before indexing; JSON null need not behave like Lua `nil`.
- `ctx.feeds`: supplementary responses keyed by the owner's feed names. A
  missing reading may be absent. Keep provider content useful without it.
- `ctx.status.data`, `ctx.status.feeds[name]`, `ctx.status.images[name]`: optional `{stale, updated}` for each configured request. `updated` is the last successful refresh in Unix seconds, absent until success. Preview has no live timestamps.
- `ctx.state`: last saved object for this installation, or `{}`. A valid, fresh card can replace it by returning `ui.card {state={day=ctx.format.isoDate(), values={2,4}}, ui.text("Saved")}`. Omitting `state` keeps the old object. Use up to 16 identifier keys, each holding a boolean, finite number, string (128 characters) or a dense array of up to 32 such scalars. Total compact JSON limit: 4 KiB. Only save information appropriate to store on the TV. Deduplicate readings by timestamp or day; provider or named-feed updates can render again without a new primary reading. See [visitors.lua](../examples/visitors.lua).
- `ctx.locale.language`: Luma interface language code, e.g. `cs`.
  `ctx.format.isoDate()` and `ctx.format.monthDay()` return local `YYYY-MM-DD`
  and `MM-DD` strings for date-keyed data.

## Size variants and settings

Use `sizes={{1,1},{2,1},{2,2}}` instead of `size` to offer up to eight
unique footprints. The first is the default. Branch on `ctx.size.width` and
`ctx.size.height` in grid cells. Preview every size with the same settings.
See [adaptive-weather.lua](../examples/adaptive-weather.lua).

Declare `settings` as an array of 1–12 entries. Each needs a unique `key`
(ASCII letter, then letters, digits or underscores, 32 bytes total), a
single-line `label` (48 characters), `type` and a valid scalar `default`.
Read the current typed values from `ctx.settings`. Unset values use defaults.

| Type      | Example                          | TV interaction                                 |
| --------- | -------------------------------- | ---------------------------------------------- |
| `boolean` | `default=true`                   | Toggle                                         |
| `select`  | `options={"A","B"}, default="A"` | Cycle 1–16 distinct strings                    |
| `number`  | `min=1, max=7, default=3`        | Type a number within inclusive limits          |
| `text`    | `default="Kitchen"`              | Single line, up to 128 characters              |
| `color`   | `default="#60A5FA"`              | Enter six-digit hex with or without `#`        |
| `date`    | `default="2026-01-31"`           | Enter `YYYY-MM-DD` or clear                    |
| `url`     | `default=""`                     | Public HTTPS URL or empty, passed as text only |

Keep private details out of defaults. URL settings never initiate requests.
Feed and image destinations are configured separately by the owner.

## Connections

A script can fetch from one service that needs a token. The owner types the token, and a
LAN address, on the TV. Never ask for either in Lua, settings or the editor.

```lua
return {
    sdk = 2, name = "Sensor", size = {1, 1}, refresh = 300,
    connection = {server = "lan", token = "bearer"},
    settings = {{key="entity", type="text", label="Entity ID", default="sensor.power"}},
    requests = function(ctx)
        return {sensor = {path = "/api/states/" .. ctx.settings.entity}}
    end,
    render = function(ctx)
        local sensor = ctx.feeds.sensor
        return ui.card {ui.text(type(sensor) == "table" and sensor.state or "No reading yet")}
    end
}
```

- `sdk`: the newest SDK version the script needs, default 1. Connections need `sdk = 2`.
  A Luma that knows about `sdk` rejects a higher number. Luma 3.28 and older ignore it.
- `connection.server`: `"lan"` for a private IPv4 address typed on the TV, or a fixed
  `"https://api.example.org"` without a path.
- `connection.token`: `"bearer"`, or `{header = "X-Api-Key"}` for one `X-` header.
- `requests`: a table, or a function returning one. The function can read `ctx.settings`,
  `ctx.time`, `ctx.size` and `ctx.state`, but no replies. Declare up to 3 JSON and 2 image
  requests, each with a `path` and optional `query`, `refresh` (60–86400) and `image = true`.
  Put query values in `query`, which encodes them. All requests are GET.
- Read JSON from `ctx.feeds[name]` and show images with `ui.image(name)`. Freshness is in
  `ctx.status`. Always handle a missing reply.
- A connection excludes `provider`, feeds, images, inventory and LAN access from the
  editor. Fixed [actions](networking.md#action-bindings) still work, without the token.
- Until the owner connects, or after the server rejects the token, Luma shows its own card
  instead of calling `render`. Preview with `{"feeds":{"sensor":{"state":"42"}}}`.
- Any change to the script needs the owner's approval on the TV. Changing settings or size
  does not.

## Read-only providers

Set `provider` alongside `name` and `size`. Leave the URL and preview sample
empty to use native data. `instance=0` is the primary card. Set `instance=1`
for a configured second Weather, Stocks or Crypto widget. A local copy shares
the original settings and service, including when the original is hidden.

- `greeting`: `greeting` (localized text) and `show_date`.
- `weather`: `style` (`one_line`, `compact`, `standard`, `no_icon`), `small`,
  `icons`, `show_location`, optional `location` label, `loading`, `failed`.
  A reading adds `temperature` (Celsius), `formatted`, `icon` and `condition`.
  Configured locations include `latitude`, `longitude`, `region` and `country`.
  The owner can enable a [forecast mirror](networking.md). Set `forecast=true`
  in the manifest to request additional data on visible Home. Keep the primary
  feed URL empty. Guard `ctx.data.forecast` and all optional values, including
  when previewing before a reading is cached. Use the location's local ISO time.
  - `current`: `temperature_2m` (°C), `weather_code`, `relative_humidity_2m`
    (%), `wind_speed_10m` (km/h), `uv_index`.
  - `hourly`: up to 24 rows with `time`, the current fields, `precipitation`
    (mm), `precipitation_probability` (%), `sunshine_duration` (0–3600 seconds),
    `is_day` (0 or 1) and `icon` when the code and day flag are available.
  - `daily`: up to seven rows with `time`, `weekday` (Monday 1 through Sunday 7),
    `temperature_2m_min`, `temperature_2m_max`, `weather_code`, `icon`,
    `precipitation_sum` (mm), `sunrise`, `sunset` and `uv_index_max`.
  - `minutely_15`: up to twelve rows with `time` and `precipitation` (mm).
    Resolution depends on regional forecast availability.
- `stocks` or `crypto`: `kind`, `symbol`, `configured`, `failed`. A quote adds
  `price`, `currency`, `formatted`, `age` and optionally `change` (percent).
- `solarman` (experimental, may change or be replaced in a later release):
  TV-only sign-in, one shared plant, `instance=0`. No URL, LAN, feeds,
  images, inventory or actions. With `ctx.status.solarman`, expect `ctx.data.message`
  during loading or failure, otherwise `asOf` (TV year/month/day), `realTime` with
  optional `generationPower` (W), a `monthly` array of `{year, month, generationValue}`
  in kWh, and `history` pages of `stationDataItems` with year/month/day and
  `generationValue` (kWh). Monthly totals may arrive before daily detail. Pass them
  as `month.total`, not as extra days. See [Solar](../examples/solar-history.lua).
  Label simulated data clearly: previews and disconnected cards lack this flag.
  Never ask for credentials in a script or settings.

Two additional providers require explicit **inventory** consent in the paired
editor and an empty main URL. They are read-only snapshots, not live device
controls. Preview with sample JSON, not the TV's actual inventory.

- `apps`: `ctx.data.apps`, up to 64 visible `{id, title}` entries, no placeholders or artwork.
- `inputs`: `ctx.data.inputs`, up to 32 visible `{id, title, port, connected}` entries, no USB storage. `connected` may be unknown.

Use `ctx.format.date()` for today's localized date, `ctx.format.temperature(celsius)`
for local units, `ctx.format.temperature(celsius, true)` for degrees without the
unit letter and `ctx.format.currency(price, "EUR")` for a price with code.
Prefer provider `formatted` when present. `ctx.i18n(key)` returns a localized
string or the key itself. Keys: `weather`, `weatherForecast`, `greeting`, `stocks`, `crypto`,
`notSet`, `lastReading`, `setWeatherLocation`, `loadingWeather`,
`weatherUnavailable`, `marketChangeUnavailable`, `configureInSettings`,
`marketUnavailable`, `marketLoading`.

## Sandbox

Use `assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`,
`math`, `table.insert` and basic string functions such as `string.format`,
`sub`, `len`, `byte`, `char`, `lower`, `upper` and `reverse`. Avoid pattern
matching, `string.rep`, `table.sort`, `pcall`, loaders, modules, coroutines,
OS, files, sockets and device APIs. Only the bounded `state` object can persist;
the Lua VM itself is always fresh. Reset in the paired editor to clear it.

Budget: 32 KiB source, 4 KiB settings, 2 MiB VM memory and approximately
200,000 instructions or 50 ms. Bound loops and avoid large temporary strings.
