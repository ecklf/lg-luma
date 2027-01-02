---
name: luma-widget
description: Create, adapt, or debug Lua 5.4 Home widgets for Luma on LG webOS TVs. Use for Luma Widget SDK v1 scripts, native card layouts, JSON feeds, offline previews, and paired-device installation.
---

# Author a Luma Home widget

Produce a single importable `.lua` file for the paired-device editor. Work in the
user's project. The installed skill directory contains the references and examples
below; resolve links relative to this file.

1. Identify what the viewer needs to see from across the room. Choose one main
   value, short supporting labels and the smallest useful grid size. Read the
   [API](references/api.md) and [layout rules](references/layout.md).
2. To customize a built-in, ask for the file from **Export .lua**
   in the paired editor. Preserve the `provider` and `instance` unless changing
   the data source. Otherwise choose a starting point: [offline clock](examples/clock.lua),
   [three-day forecast](examples/forecast.lua) or [rotating watchlist](examples/watchlist.lua).
   Adapt it to the request. Keep the manifest constant. Offer `sizes` and
   typed `settings` when useful. [Adaptive weather](examples/adaptive-weather.lua)
   shows three footprints, native forecast data and user-selectable options.
   [Weather Forecast](examples/weather-timeline.lua) and its [sample](examples/weather-timeline.json)
   show aligned hourly chart bands and a six-day outlook.
   For controls, start with [lights](examples/lights.lua) and its [sample](examples/lights.json).
   For a browsable queue, try [media](examples/media.lua) and its [sample](examples/media.json).
   For bounded local history, see [visitors](examples/visitors.lua) and its [sample](examples/visitors.json).
   For interactive day/month charts, see [solar history](examples/solarman.lua)
   and its [sample plant readings](examples/solarman.json).
   Give buttons a constant label and pass `state="unknown"` for unknown or stale values.
   Use `ui.button`, never the deprecated `ui.item`.
   Describe bindings separately; never put real credentials or action URLs in scripts.
3. Use `ctx.time` and `ctx.settings` alone when possible. Prefer an existing
   read-only provider when it has the needed data. For external data, read
   [networking](references/networking.md). Use a supplied JSON sample or a
   documented response schema. If neither exists, ask for a redacted sample or
   explicitly label the proposed schema. Never invent a working endpoint.
   If the service needs a token, declare a
   [connection](references/api.md#connections) and start from
   [home-assistant.lua](examples/home-assistant.lua),
   [home-assistant-lights.lua](examples/home-assistant-lights.lua) for actions or
   [plex.lua](examples/plex.lua) for images named by a list. For a service with an
   account, declare a [sign-in](references/api.md#sign-in). To react to changes at once,
   follow a WebSocket or MQTT topics with [`live`](references/api.md#live-connections) and
   start from [home-assistant-lights.lua](examples/home-assistant-lights.lua),
   [home-assistant-plan.lua](examples/home-assistant-plan.lua) for pictures that follow a
   state, or [zigbee2mqtt-lights.lua](examples/zigbee2mqtt-lights.lua). For pictures that are
   buttons, start from [home-assistant-scenes.lua](examples/home-assistant-scenes.lua).
   The owner enters the token or details under **Configure → Connection**. Never ask for them.
4. Write the file. Guard optional fields, empty arrays and division by zero.
   For unusable feed data, fail with `assert` so Luma can keep the last good
   result. Use an explicit empty-state card for valid empty results.
5. Check every declared size against the row, text and numeric limits. Supply
   preview data for normal and empty states. If working in the Luma repository,
   exercise changed bundled examples with `cargo test -p luma-widget-runtime`.
   That suite does not automatically test arbitrary new files. Never run
   imported scripts in unrestricted system Lua.
6. Deliver the `.lua` file, **Settings · JSON** object, **Sample JSON for preview**
   and, if needed, **JSON · GET** URL and LAN toggle value separately. If the
   user asks for paste-only Lua, put setup values in leading Lua comments.
   Keep credentials and private values out of shared files.

## Preview and install

On the paired device, open **Widgets → Lua widgets → Import .lua** or use
**Customize a copy** to start a separate widget from bundled source.
Configure supplementary URLs separately in **ctx.feeds · JSON · GET**.
Fill in settings and sample data, then select **Preview**.
Preview uses the TV's restricted VM and sample data without fetching the URL.
Check the output and any errors before saving. Enter the live feed separately,
select **Save**, then check the native layout on Home. If the grid is full,
free space and add the installed widget from the grid.

When debugging, distinguish a preview failure (source, settings or sample data)
from a live-only failure (feed policy, response shape or availability). Report
which checks actually ran.
