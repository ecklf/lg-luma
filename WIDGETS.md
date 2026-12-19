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

## Offer multiple sizes and controls

Try **Widgets → Lua widgets → Add widget → Weather · 1×1 / 2×1 / 2×2**.
Choose a size, change the controls, then preview. The [example](skills/luma-widget/examples/adaptive-weather.lua)
shows the current temperature at 1×1, adds today's range at 2×1, and includes
two more days at 2×2. Its sample data stays in the editor. Set the first
Weather widget's location to receive live forecasts.

```lua
return {
    name = "Clock", sizes = {{1, 1}, {2, 1}}, refresh = 60,
    settings = {
        {key="accent", type="color", label="Accent", default="#60A5FA"},
        {key="date", type="boolean", label="Show date", default=true}
    },
    render = function(ctx)
        local clock = ui.number(string.format("%02d:%02d", ctx.time.hour, ctx.time.minute),
                                {color=ctx.settings.accent})
        if ctx.size.width == 2 and ctx.settings.date then
            return ui.card {clock, ui.text(ctx.format.date())}
        end
        return ui.card {clock}
    end
}
```

The first size is the default. On TV, select an installed card under **Settings →
Widgets → Configure**. Press OK on Size to cycle through declared sizes that fit.
Luma keeps the current anchor if possible, otherwise moves the card to free space.
If no alternative fits, the layout stays unchanged. On the paired page, open the
installed widget by name, choose a size and save. Each installation keeps its own
selection and overrides. Export shares the supported sizes and defaults only.

The [settings reference](skills/luma-widget/references/api.md) covers text,
numbers, switches, lists, color, date and URL fields. Set `forecast=true` with
`provider="weather"` to get `ctx.data.forecast` while the widget is active.

## Customize a built-in widget

Under **Widgets → Lua widgets → Customize a copy**, select Greeting, Weather,
Stocks or Crypto. Edit the draft, preview it and save as a separate widget.
The copy shares provider settings but its Lua source is independent.

To share code, choose **Export .lua** and select a built-in or installed widget. The download
contains only the script, including any comments you wrote. Feed URL, LAN
permission, settings and sample JSON are not bundled.

Edit or share the file, then choose **Import .lua** to open a new draft.
Review the source, supply settings and any feed URL, preview and save. To
update an existing widget instead, open it first and import into its editor.
An imported provider script can still receive updates if the original is hidden.

The manifest field `provider` selects `greeting`, `weather`, `stocks` or
`crypto`. `instance` defaults to 0 for the first widget, 1 for the second
and so on. Leave the URL and sample empty to use the provider. Preview reads
an existing snapshot without starting requests. See the [provider fields](skills/luma-widget/references/api.md)
and built-in [greeting](assets/widgets/greeting.lua), [weather](assets/widgets/weather.lua)
and [market](assets/widgets/markets.lua) sources.

To use a mirror with an imported Weather widget, enter a full URL like
`https://mirror.example.org/v1/forecast?latitude=52.52&longitude=13.41&current=temperature_2m,weather_code,is_day`.
Replace the host and coordinates. Preview with
`{"current":{"temperature_2m":14.2,"weather_code":2,"is_day":1}}`.
The widget uses the original unit, style and location label. Match the coordinates
to the label or edit the Lua. The URL replaces the imported widget's live data source.
Unconfigured originals still use the TV's normal setup action.

## Data sources

Leave **JSON · GET** empty for offline widgets or native providers. Otherwise enter a complete URL.
Luma fetches it when the widget is due on visible Home. Both bundled and custom
scripts receive the parsed response as `ctx.data`. Neither can select the URL,
change the request, or access other scripts. Use only trusted, read-only URLs.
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

### Combine native data with named feeds

Leave the main URL empty to keep the provider. Under **ctx.feeds · JSON · GET**,
configure up to three additional feeds, for example:

```json
{ "calendar": { "url": "https://example.org/calendar.json" } }
```

Replace the example URL with your own. For a Greeting copy, try this sample
in **Sample JSON for preview**: `{"feeds":{"calendar":{"name_day":"Štěpán"}}}`.
Replace `ctx.format.date()` in the copied `ui.text` call with `date` and insert
these lines at the start of `render`:

```lua
local date = ctx.format.date()
local calendar = ctx.feeds.calendar
if type(calendar) == "table" and type(calendar.name_day) == "string" then
    date = date .. " · " .. calendar.name_day
end
```

For Weather, use a `rain` feed and read `ctx.feeds.rain` alongside
`ctx.data.formatted`. Feed URLs are fixed, so choose coordinates matching the
provider. Named feeds refresh on the widget's schedule and keep the last
successful response during outages. See [feed options and previews](skills/luma-widget/references/networking.md).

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
`ctx.locale.language` is Luma's language code. `ctx.format.date()` uses the
configured date format, `ctx.format.isoDate()` returns `YYYY-MM-DD` and
`ctx.format.monthDay()` returns `MM-DD` for recurring events.

Return `ui.card { ... }` with one to three lines per grid row:

- `ui.text(value)` or `ui.text(value, {style="caption"})`
- `ui.number(value)` for a headline, including formatted strings
- `ui.progress(fraction)` or `ui.bars({0.1, 0.6, 1})` (1–32 values from 0 to 1)
- `ui.sparkline({0.1, 0.6, 1})` for a trend
- `ui.row {ui.icon("heart"), ui.text("Favorites", {size=22, weight=600})}`
- `ui.grid {columns=2, ui.text("Left"), ui.badge("LIVE")}` for equal-width cells
- `ui.stack {ui.image("poster"), ui.badge("NEW")}` to layer content in order
- `ui.divider({color="#FFFFFF40"})` and `ui.lineChart({0, 0.4, 1})`

Use the **ui.image · JSON · GET** field for up to two owner-selected image
URLs, e.g. `{"poster":{"url":"https://example.org/poster.jpg"}}`.
The preview displays names without downloading images. See the [limits](skills/luma-widget/references/networking.md).

Text, numbers, icons and charts accept `{color="#RGB"}`, `#RRGGBB` or
`#RRGGBBAA` in addition to the theme colors. For example, `ui.progress(0.7, {color="#60A5FA"})`.

`ui.column` is an alias for `ui.card`. See [layout options](skills/luma-widget/references/layout.md)
for named colors, weather icons, positioned rows and font fitting.

Use short single-line labels (96 characters maximum). Luma fits text to the
available width. The preview shows content; final typography comes from the TV.

Installed widgets share 1 MiB of storage, including metadata and hidden widgets.
Source is limited to 32 KiB and settings to 4 KiB per widget.
The in-process Lua VM has a 2 MiB allocation limit and checks instruction and
elapsed-time budgets every 1,000 instructions (about 200,000 instructions or
50 ms). These are cooperative limits, not process isolation. Available functions:
`assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`, `math`,
`table.insert` and basic string operations including `string.format`.
No loaders, bytecode, file access, sockets, OS, debug or TV APIs.
