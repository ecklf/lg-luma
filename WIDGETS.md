# Luma Widget SDK v1

On a paired phone or computer open **Widgets → Lua widgets → Add widget**.
Choose a bundled example, paste your own Lua 5.4 source or open a `.lua` file.
**Preview** runs the script against sample JSON without contacting a server.
**Save** installs it locally and places it in the first free space if possible.
If the grid is full, free some space and add the installed widget from the grid.
Select its name in the editor to update or delete it. Removing it from the grid
only hides it. Share the Lua file separately from your URL and settings.

```lua
return {
    name = "Weekend", size = {1, 1}, refresh = 60,
    render = function(ctx)
        local days = math.max(0, 6 - ctx.time.weekday)
        return ui.card {
            ui.text(ctx.settings.title or "Days until Saturday"),
            ui.number(days)
        }
    end
}
```

Set **Settings · JSON** to `{"title":"Weekend in"}` to customize the label.
For AI-assisted writing, [install the luma-widget agent skill](readme.md#build-a-widget-with-a-coding-agent)
or copy the [SDK prompt](examples/widgets/prompt.txt) from the editor and describe
your widget. Review the result before saving.

## Data sources

Leave **JSON · GET** empty for offline widgets. Otherwise enter a complete URL.
Luma fetches it when the widget is due on visible Home. Both bundled and custom
scripts receive the parsed response as `ctx.data`. Neither can select the URL,
change the request, or access other widgets. Use only trusted, read-only URLs.
Paired devices can read the stored source, settings and URL. Avoid secrets.

- [Clock](skills/luma-widget/examples/clock.lua): works offline.
- [Forecast](skills/luma-widget/examples/forecast.lua): for an Open-Meteo-compatible mirror,
  replace the host and coordinates in this example:
  `https://mirror.example.org/v1/forecast?latitude=52.52&longitude=13.41&daily=temperature_2m_min,temperature_2m_max&timezone=auto&forecast_days=3`.
  Set `{"city":"Berlin"}` in settings. This widget uses its own feed; the
  built-in Weather forecast and location search keep their original servers.
- [Watchlist](skills/luma-widget/examples/watchlist.lua): serve
  `{"quotes":[{"symbol":"ACME","price":42,"history":[0.2,0.5,0.8]}]}`.
  Add quotes to rotate the selection each minute.
- For a home status dashboard, enable **LAN** and point to a private IPv4
  address like `http://192.168.1.10:8080/status`. For `{"lights":3}` use
  `ui.number(ctx.data.lights)` in a card. Keep Home Assistant credentials on
  your server. Widgets cannot trigger scenes or send commands.

Public feeds require HTTPS and public IPv4 addresses. LAN mode requires a
literal private IPv4 address and allows HTTP or HTTPS. No redirects, proxies
or custom headers. Responses are limited to 64 KiB with a five-second timeout.
Refresh failures mark the last good result stale until the next successful
refresh. The cache lasts for the launcher session.

## Contract

Return a table with a stable `name` (1–28 characters), `size` (1–4 columns
by 1–2 rows), optional `refresh` (60–86400 seconds, default 300), and
`render(ctx)`. Each refresh starts fresh. JSON arrays start at index 1.
`ctx.settings` is a JSON object; `ctx.time` contains `year`, `month`, `day`,
`weekday` (Monday = 1), `hour`, `minute` and Unix seconds as `unix`.

Return `ui.card { ... }` with one to three lines per grid row:

- `ui.text(value)` or `ui.text(value, {style="caption"})`
- `ui.number(value)` for a headline, including formatted strings
- `ui.progress(fraction)` or `ui.bars({0.1, 0.6, 1})` (1–32 values from 0 to 1)

Use short single-line labels (96 characters maximum). Luma fits text to the
available width. The preview shows content; final typography comes from the TV.

Up to four installed widgets. Source is limited to 32 KiB and settings to 4 KiB.
The in-process Lua VM has a 2 MiB allocation limit and checks instruction and
elapsed-time budgets every 1,000 instructions (about 200,000 instructions or
50 ms). These are cooperative limits, not process isolation. Available functions:
`assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`, `math`,
`table.insert` and basic string operations including `string.format`.
No loaders, bytecode, file access, sockets, OS, debug or TV APIs.
