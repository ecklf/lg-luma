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

`ui.sparkline(values)` uses the same range and count as `ui.bars`. Charts and
progress are full lines. Use a horizontal row for up to six text, icon or spacer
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

`ui.badge("LIVE",{color="danger"})` draws a tinted pill. `ui.divider()`
draws a thin horizontal line centered in its row. `ui.lineChart(values,options)`
uses sparkline fractions. `ui.image("poster",{width=80,height=120})` fits
a [configured image](networking.md) inside the rectangle.
