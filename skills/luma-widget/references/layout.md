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
month only. See [solarman.lua](../examples/solarman.lua).

## Buttons

A button says what it is. Luma chooses how it looks, handles focus and Back, and shows what is
being sent, has failed or is out of date.

```lua
ui.button {
    label = "Kitchen", icon = "lightbulb", state = "on", value = "80%",
    action = {path = "/api/services/light/toggle", body = {entity_id = "light.kitchen"}}
}
```

| Option   | Meaning                                                                                                                                        |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `label`  | Required, 1–96 characters. Keep the state out of it.                                                                                           |
| `icon`   | Any [UI icon](#native-card-layout), such as `lightbulb`, `lock`, `plug`, `fan`, `blinds`, `play` or `house`                                    |
| `image`  | The name of a [configured image](networking.md) that becomes the button. See below.                                                            |
| `state`  | `"on"`, `"off"` or `"unknown"`. Luma tints an "on" button. It ignores the action of an unknown one.                                            |
| `value`  | Up to 48 characters shown instead of the state, which otherwise appears as On, Off or Unavailable in the TV's language                         |
| `color`  | What "on" looks like instead of amber, for example `"success"` for a locked door                                                               |
| `action` | What OK does: a request or message to the widget's [connection](api.md#connections), or the name of a [binding](networking.md#action-bindings) |
| `detail` | Up to 96 characters. OK then opens a detail view first, and an action needs a second press there.                                              |
| `id`     | Only needed for buttons with the same label, or a label that changes. Focus stays on the same `id`.                                            |

The shape follows the room: icon above the text in a place about as wide as it is high, beside
it in a wide one, and a single line in a low one. Size, font and corners are not adjustable.

With `image`, the picture is the button, whatever it shows: a scene, a camera, a room, an album
or a poster. It is as large as its place allows, with a frame when it has the focus. The whole
button stays clickable, including any space around the fitted picture. Its state or
`value` stands on the lower edge, unless the picture is less than 84 pixels high. Its label joins
it with the focus if the picture is at least 150 pixels wide and high, unless `caption = false`, so
a small picture stays free of text. To keep the name in sight, give it as the `value` too. Until the image has loaded, Luma draws the usual button, so
give it an icon as well. Luma 3.29 and earlier reject the option. A script for both can ask first:

```lua
ui.button {label = "Movie night", icon = "lightbulb", action = "movie_night",
    image = ui.supports and ui.supports.button_image and "scene" or nil}
```

See [home-assistant-scenes.lua](../examples/home-assistant-scenes.lua).

Put up to 12 buttons in a card, a `ui.grid` or a `ui.column`, but not in a `ui.stack`. Do not
use `top` or `center` on rows of the same card. Without an action or detail, a button only shows
its state. Never derive the name of a binding from untrusted data. Use a small allowlist as in
[lights.lua](../examples/lights.lua). With several details, Up/Down browses them.

`ui.grid(buttons)` puts them side by side. For a picture with buttons next to it, give the
columns different widths:

```lua
ui.card {
    ui.grid {widths = {3, 1},
        ui.image("plan"),
        ui.column {
            ui.button {label = "Living room", icon = "lightbulb", state = "on", action = "living"},
            ui.button {label = "Kitchen", icon = "lightbulb", state = "off", action = "kitchen"}
        }
    }
}
```

See [home-assistant-plan.lua](../examples/home-assistant-plan.lua). Buttons need Luma 3.29.

### `ui.item` is deprecated

`ui.item(label, {id, detail, action})` was the button of Luma 3.28 and earlier. It still works and
draws a `ui.button`, but has no icon, state or value and gets no new options. Do not use it in new
widgets. To update an old one, move the state out of the label:

```lua
-- Deprecated
ui.item("Kitchen · on", {id = "kitchen", action = "kitchen_off"})
-- Instead
ui.button {label = "Kitchen", state = "on", action = "kitchen_off"}
```

## Glass

A card with a button or a chart sits on the same glass as a history card. Text alone stays on
the wallpaper. On glass, text takes only the height it needs, and buttons, charts and pictures
share the rest. The glass takes 13 pixels at the top and bottom, 9 with three lines in one grid row, and up to 24
at the sides. A card
whose rows use `top` is not changed.

## Composing layouts

Inside `ui.card`, `ui.grid {columns=2, gap=8, ...}` arranges up to seven items in row-major
order. Columns default to the number of items. `widths={3,1}` sets relative column widths from
0.1 to 10 instead. Use `ui.column {...}` in a cell for several rows. `ui.stack {...}` draws
layers in order in the same space. Children are clipped to their cells. `gap` allows 0–48
pixels, and defaults to 10 around buttons. Limit nesting to three levels and 32 layout nodes in
total.

`ui.badge("LIVE",{color="danger"})` draws a tinted pill. `ui.divider()`
draws a thin horizontal line centered in its row. `ui.lineChart(values,options)`
uses sparkline fractions. `ui.image("poster")` shows a
[configured image](networking.md) as large as its place allows, and
`ui.image("poster",{width=80,height=120})` fits it inside that rectangle. Luma scales images down
to 320×280, so a larger one gets softer.
