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
- `ctx.locale.language`: Luma interface language code, e.g. `cs`.
  `ctx.format.isoDate()` and `ctx.format.monthDay()` return local `YYYY-MM-DD`
  and `MM-DD` strings for date-keyed data.

## Read-only providers

Set `provider` alongside `name` and `size`. Leave the URL and preview sample
empty to use native data. `instance=0` is the primary card. Set `instance=1`
for a configured second Weather, Stocks or Crypto widget. A local copy shares
the original settings and service, including when the original is hidden.

- `greeting`: `greeting` (localized text) and `show_date`.
- `weather`: `style` (`one_line`, `compact`, `standard`, `no_icon`), `small`,
  `icons`, `show_location`, optional `location` label, `loading`, `failed`.
  A reading adds `temperature` (Celsius), `formatted`, `icon` and `condition`.
- `stocks` or `crypto`: `kind`, `symbol`, `configured`, `failed`. A quote adds
  `price`, `currency`, `formatted`, `age` and optionally `change` (percent).

Use `ctx.format.date()` for today's localized date, `ctx.format.temperature(celsius)`
for local units and `ctx.format.currency(price, "EUR")` for a price with code.
Prefer provider `formatted` when present. `ctx.i18n(key)` returns a localized
string or the key itself. Keys: `weather`, `greeting`, `stocks`, `crypto`,
`notSet`, `lastReading`, `setWeatherLocation`, `loadingWeather`,
`weatherUnavailable`, `marketChangeUnavailable`, `configureInSettings`,
`marketUnavailable`, `marketLoading`.

## Sandbox

Use `assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`,
`math`, `table.insert` and basic string functions such as `string.format`,
`sub`, `len`, `byte`, `char`, `lower`, `upper` and `reverse`. Avoid pattern
matching, `string.rep`, `table.sort`, `pcall`, loaders, modules, coroutines,
OS, files, sockets and device APIs. There is no persistent script state.

Budget: 32 KiB source, 4 KiB settings, 2 MiB VM memory and approximately
200,000 instructions or 50 ms. Bound loops and avoid large temporary strings.
