---
"lg-luma": major
---

Remove the experimental `--resolution` and `--capture-scale` options and the `--4k` wallpaper build path. Omit these flags from scripts. Screenshots now always use 1920×1080. Use the `drawable` dimensions in diagnostics instead of `drawable_is_4k`.

The desktop state dump no longer includes the retired drawer `query`, `filter` or inventory `category` fields. Scripted `type:` actions now require a text field.
