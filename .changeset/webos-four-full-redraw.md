---
"lg-luma": patch
---

Default to full redraw on webOS 4 to work around reported UI flashing on older drivers. Add a persistent partial_redraw override for normal app launches, while preserving the LUMA_PARTIAL=0 diagnostic switch.
