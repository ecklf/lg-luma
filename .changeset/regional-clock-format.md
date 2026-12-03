---
"lg-luma": minor
---

Default the clock format to the TV's setting or region: webOS's 12/24-hour clock setting, else the region of its formatting or UI locale (for example, 24-hour for `en-GB` and 12-hour for `en-US`). When neither is available, English defaults to 12-hour and other interface languages default to 24-hour. On webOS Luma reads `/var/luna/preferences/localeInfo` before the first frame and on foreground returns (falling back to an async settings call without flashing the wrong format if the file is unavailable), keeping the TV default runtime-only until a format is chosen in Settings (`clock_hour_24`). Existing 24-hour preferences migrate automatically; legacy `"hour_24": false` (the old always-written default) now follows the TV unless 12-hour is chosen again in Settings.
