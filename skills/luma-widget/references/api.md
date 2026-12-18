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
- `ctx.data`: parsed [feed](networking.md) or sample JSON. Arrays start at 1.
  Check types before indexing; JSON null need not behave like Lua `nil`.

Use `assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`,
`math`, `table.insert` and basic string functions such as `string.format`,
`sub`, `len`, `byte`, `char`, `lower`, `upper` and `reverse`. Avoid pattern
matching, `string.rep`, `table.sort`, `pcall`, loaders, modules, coroutines,
OS, files, sockets and device APIs. There is no persistent script state.

Budget: 32 KiB source, 4 KiB settings, 2 MiB VM memory and approximately
200,000 instructions or 50 ms. Bound loops and avoid large temporary strings.
