---
"lg-luma": patch
---

Fade Recent apps and Settings subpages through offscreen layers only when text uses analytic anti-aliasing. With 4× MSAA the layers cost about 60 MiB of GPU memory and long stalls on first use without smoother frames, so MSAA keeps the per-command fade (`LUMA_LAYER_MSAA=1` opts in). `LUMA_LAYER=0` now also skips preparing the layers while idle.
