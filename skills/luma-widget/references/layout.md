# Native card layout

`ui.card { ... }` or `ui.column { ... }` takes a dense list of lines, stacked vertically.
One grid row allows 1–3 lines; two allow 1–6. Extra columns add width, not
lines. Luma divides height equally among lines and fits text to the width.

| Line                                          | Usage                                 |
| --------------------------------------------- | ------------------------------------- |
| `ui.text("Kitchen")`                          | Standard label                        |
| `ui.text("Updated today", {style="caption"})` | Smaller supporting label              |
| `ui.number(string.format("%.1f°C", temp))`    | Headline, including formatted strings |
| `ui.progress(0.75)`                           | Fraction from 0 to 1                  |
| `ui.bars({0.1, 0.6, 1})`                      | 1–32 fractions from 0 to 1            |

Keep text nonblank, single-line and at most 96 characters. Prefer short
labels over fitting long sentences. Clamp fractions with
`math.max(0, math.min(1, value))` after checking the denominator and inputs.
Normalize a flat series explicitly instead of dividing by zero.

`ui.sparkline(values)` and `ui.curveChart(values, options)` use the same range and
count as `ui.bars`. Use `ui.curveChart({0.1, 0.8, 0.4, 1}, {color="#60A5FA"})`
for a smooth line with a shaded area beneath it. Supply 1–32 evenly spaced numbers
in `[0, 1]`. A single sample draws a point. Use `ui.history` for missing dates or
interactive inspection. Charts and progress are full lines. Use a horizontal row for up to six text, icon or spacer
items. Rows cannot contain other rows.

Use `ui.row {equal=true, gap=6, ...}` to center up to 12 single-line labels,
icons, spacers or chart bands in equal-width columns. Repeat the same item count,
left and right insets and gap to align multiple rows. Do not combine `equal` with `fit`,
`wrap`, badges or images. In an equal row, `ui.band {height=60, upper=0.4,
lower=0.2, point=0.7}` draws an amber fill from the top, a blue fill from the
bottom and a dot measured from the bottom. All three fractions are optional
and must be in 0–1. `color` tints the dot and optional `highlight=true` outline.
`footer` extends the tile backdrop by 0–280 pixels below the plot, behind later
rows. See [Weather Forecast](../examples/weather-timeline.lua).

```lua
return ui.column {
    ui.row {gap=8, ui.icon("market-up", {color=ctx.theme.success}),
        ui.text("+2.5%", {size=22, weight=550, color="success"})},
    ui.sparkline({0.2, 0.5, 0.4, 0.9})
}
```

- Text options: `size` 10–144, `weight` 100–900, `min` 8–144, `tracking`
  −0.1–0.2, `leading` 1–2, `opacity` 0–1, `color` (`white`, `secondary`,
  `danger`, `success`, `#RGB`, `#RRGGBB` or `#RRGGBBAA`), `width`, `height`, `offset` (vertical), `wrap`.
  `ctx.theme.text`, `.secondary`, `.success` and `.danger` are color names.
  Hex alpha multiplies opacity. `ui.number` accepts text options. Pass a color
  to charts as the second argument, e.g. `ui.bars({0.2,0.8}, {color="#60A5FA"})`.
- `ui.spacer(width)` takes 1–512 logical pixels. `ui.icon(name, options)`
  accepts the names of all bundled UI icons, without `.svg`. The editor's
  **Lua SDK · AI** section lists them, e.g. `thermometer`, `wifi`, `clock`.
- `ui.weatherIcon(name, {size=32, icons="kuankuan"})` accepts `sun`, `moon`,
  `partly-cloudy`, `partly-cloudy-night`, `cloud`, `fog`, `drizzle`, `rain`,
  `snow`, `storm`. Sets: `kuankuan`, `lucide`, `kickstand`, `breezy`.
- Row options: `left` and `right` insets, `top`, `gap` (default 8), `fit=true` to shrink text
  together, `center=true` to center a stack vertically. One cell measures
  272×128 logical pixels, with 24-pixel gutters. Up to six explicit `top`
  rows can share a card. Check that they fit the chosen footprint.

Use a 1×1 card for one reading and a 2×1 card for a wider forecast. There is
no HTML, event callback or script-controlled focus.

## Calendar history

Return `ui.history` as the **only** line in a 2×2, 3×2 or 4×2 card. For example:

```lua
return ui.card {ui.history {
    title="Energy", current="482 W", unit="kWh", color="#FFBD49",
    price={rate=0.28, currency="EUR"},
    months={{year=2026, month=12, days={1.20, false, 0, 2.10}}}
}}
```

`title`, `current` and `unit` are required single-line strings (48, 28 and 12
characters respectively). Use `style="bars"` (default) or `style="curve"` for a
smooth, shaded curve. Optional `color` tints either chart. The curve stops at missing
readings, shows isolated readings as points and never goes beyond the values of two
adjacent samples. `current` stays visible in both views, independent of the selected
period. Use a separate, current measurement.

Optional `price` adds the value of the selected period to its total. `rate` is a
positive number up to 1,000,000 per unit, in the currency's major units. `currency`
is a three-letter uppercase code. Omit `price` for the original quantity-only
header. Missing readings are not priced as zero; partial values retain `≥`.

Supply 1–36 consecutive months, oldest first (year 1970–9999, month 1–12).
Each `days` array starts on day 1. Use nonnegative finite values up to 1 billion
in the given unit, **not** normalized bar heights. Use Lua `false` for every
missing day, never a sparse array. Include every calendar day except that the
last month can end early. Omitted trailing days are blank. A real zero is a short
bar or a point on the baseline. A missing day is a dot and incomplete sums are
lower bounds (`≥`).

A month may also supply `total` (0–1 billion, same unit as `days`). This replaces
its daily sum for the header, yearly chart and price estimate, even when the total
is zero or daily detail is missing. It never fills in daily bars or points.

Home starts at the latest month. Press OK on the date to toggle to yearly totals.
Arrows page within the supplied history. Move Up to inspect a reading and press OK
on a month to drill down. Back/Down returns to the date. Browsing cannot trigger
script actions. A script with a [connection](api.md#connections) can load the visible
period from `ctx.history`, and Luma keeps earlier replies. The paired editor previews the latest
month only. See [solar-history.lua](../examples/solar-history.lua).

## Lists and details

Use `ui.item("Kitchen · off", {id="kitchen", action="kitchen_on"})` as a
**top-level** card line. `id` is required and unique per card. Keep it stable
when reordering. IDs and optional action keys use ASCII identifiers like feed
names. `detail="..."` adds a native detail view. Label and detail each take
1–96 single-line characters. An item with both detail and action needs a
second explicit confirmation. With multiple details, Up/Down browses them;
Back restores the current item. No action means read-only. Bindings live in the
[paired editor](networking.md), not in Lua. Never derive an arbitrary binding
from untrusted feed text; use a small allowlist as in [lights.lua](../examples/lights.lua).

Keep the usual 3/6-line budget. Interactive cards reserve 20 pixels for
status. Do not use `top` or `center` on their rows, or put items inside a
layout. Luma manages focus, Back, pointer input and stale/action feedback.

## Composing layouts

Inside `ui.card`, `ui.grid {columns=2, gap=8, ...}` arranges up to seven
items in row-major order. Columns default to the number of items. Use
`ui.column {...}` in a cell for equal-height rows. `ui.stack {...}` draws
layers in order in the same space. Children are clipped to their cells.
Limit nesting to three levels and 32 layout nodes in total.

Set `side` to place something large beside the rows, such as a picture next to buttons:

```lua
ui.card {
    side = {width = 0.58, ui.image("plan", {width = 320, height = 192})},
    ui.item("Living room · on", {id = "living", action = "living"}),
    ui.item("Kitchen · off", {id = "kitchen", action = "kitchen"})
}
```

It stands on the left and takes `width` of the card, 0.2–0.8 and half by default. It uses none
of the card's rows and is centered. It can hold up to six lines but no `ui.item`. Luma scales
images down to 320×280, so a larger one gets softer.

For lights and switches, use square tiles instead of items. The picture then gets all the
space they leave, so omit `width`:

```lua
ui.card {
    side = ui.image("plan", {width = 412, height = 248}),
    ui.tile("Living room", {id = "living", state = "on", action = "living"}),
    ui.tile("Kitchen", {id = "kitchen", state = "unknown"})
}
```

`state` is `"on"` for a warm sun, `"off"` for a dark moon or `"unknown"`, which takes no action.
Everything else works as for `ui.item`. Tiles need a `side`, one per grid row of the card and no
other rows. They need Luma 3.29, so set `sdk = 2`. Keep labels short, as a tile is about 124 pixels wide. See
[home-assistant-plan.lua](../examples/home-assistant-plan.lua).

`ui.badge("LIVE",{color="danger"})` draws a tinted pill. `ui.divider()`
draws a thin horizontal line centered in its row. `ui.lineChart(values,options)`
uses sparkline fractions. `ui.image("poster",{width=80,height=120})` fits
a [configured image](networking.md) inside the rectangle.
