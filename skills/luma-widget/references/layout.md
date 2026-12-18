# Native card layout

`ui.card { ... }` takes a flat, dense list of lines, stacked vertically.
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

Use a 1×1 card for one reading and a 2×1 card for a wider forecast. Use two
rows for additional readings. There are no nested layouts, HTML, images,
buttons, arbitrary drawing commands or interaction callbacks in v1.
