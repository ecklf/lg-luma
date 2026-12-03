---
"lg-luma": minor
---

Default the clock format to the TV's setting or region: webOS's 12/24-hour clock setting, else the region of its formatting or UI locale (for example, 24-hour for `en-GB` and 12-hour for `en-US`). When neither is available, English defaults to 12-hour and other interface languages default to 24-hour. The TV default is kept runtime-only and refreshed on startup and foreground returns while unset, so TV setting changes take effect automatically until a format is explicitly chosen in Settings.
