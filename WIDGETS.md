# Luma Widget SDK v1

On a paired phone or computer open **Widgets → Lua widgets → Add widget**.
Choose a bundled example, paste your own Lua 5.4 source or open a `.lua` file.
**Preview** runs the script against sample JSON without contacting a server.
**Save** installs it locally and places it in the first free space if possible.
If the grid is full, free some space and add the installed widget from the grid.
Select its name in the editor to update or delete it. Removing it from the grid
only hides it. Share the Lua file separately from your URL and settings.

```lua
return {
    name = "Weekend", size = {1, 1}, refresh = 60,
    render = function(ctx)
        local days = math.max(0, 6 - ctx.time.weekday)
        return ui.card {
            ui.text(ctx.settings.title or "Days until Saturday"),
            ui.number(days)
        }
    end
}
```

Set **Settings · JSON** to `{"title":"Weekend in"}` to customize the label.
For AI-assisted writing, [install the luma-widget agent skill](readme.md#build-a-widget-with-a-coding-agent)
or copy the [SDK prompt](examples/widgets/prompt.txt) from the editor and describe
your widget. Review the result before saving.

## Weather Forecast

On the TV or a paired device, choose **Settings → Widgets → Add widget → Weather Forecast**
and pick a free spot on the grid. This built-in card shares the first Weather widget's city,
unit and icons without displaying the city name. You can use it without the Weather card.
On the TV, select Weather Forecast on the grid to configure it or change its size. On a
paired device, use **Weather → Weather Forecast · Size** below the grid.

To edit the [script](skills/luma-widget/examples/weather-timeline.lua), choose **Lua widgets →
Customize a copy → Weather Forecast** on a paired device. Preview uses sample data.
Leave **JSON · GET** empty to use the same forecast when you save your copy.

- [4×2](docs/weather-forecast.png) samples the next 24 hours in two-hour steps and shows six days below.
- [2×2](docs/weather-forecast-compact.png) shows 12 hours and three days.

Times are local to the forecast city. The outlined tile marks the current hour.
The first tile shows the temperature unit. Dots trace temperature. Amber fills down
with sunshine and blue fills up with rain or snow during the hour ending at the displayed
time. The daily row starts with today, with lows in blue and highs in amber. Missing
temperatures show a dash. A crossed-out Wi-Fi icon marks a failed refresh.

![Weather Forecast on Home with sample data, native desktop preview](docs/weather-forecast.png)

## Offer multiple sizes and controls

Try **Widgets → Lua widgets → Add widget → Weather · 1×1 / 2×1 / 2×2**.
Choose a size, change the controls, then preview. The [example](skills/luma-widget/examples/adaptive-weather.lua)
shows the current temperature at 1×1, adds today's range at 2×1, and includes
two more days at 2×2. Its sample data stays in the editor. Set the first
Weather widget's location to receive live forecasts.

```lua
return {
    name = "Clock", sizes = {{1, 1}, {2, 1}}, refresh = 60,
    settings = {
        {key="accent", type="color", label="Accent", default="#60A5FA"},
        {key="date", type="boolean", label="Show date", default=true}
    },
    render = function(ctx)
        local clock = ui.number(string.format("%02d:%02d", ctx.time.hour, ctx.time.minute),
                                {color=ctx.settings.accent})
        if ctx.size.width == 2 and ctx.settings.date then
            return ui.card {clock, ui.text(ctx.format.date())}
        end
        return ui.card {clock}
    end
}
```

The first size is the default. On TV, select an installed card under **Settings →
Widgets → Configure**. Press OK on Size to cycle through declared sizes that fit.
Luma keeps the current anchor if possible, otherwise moves the card to free space.
If no alternative fits, the layout stays unchanged. On the paired page, open the
installed widget by name, choose a size and save. Each installation keeps its own
selection and overrides. Export shares the supported sizes and defaults only.

The [settings reference](skills/luma-widget/references/api.md) covers text,
numbers, switches, lists, color, date and URL fields. Set `forecast=true` with
`provider="weather"` to get `ctx.data.forecast` while the widget is active.

## Customize a built-in widget

Under **Widgets → Lua widgets → Customize a copy**, select Greeting, Weather,
Stocks or Crypto. Edit the draft, preview it and save as a separate widget.
The copy shares provider settings but its Lua source is independent.

To share code, choose **Export .lua** and select a built-in or installed widget. The download
contains only the script, including any comments you wrote. Feed URL, LAN
permission, settings and sample JSON are not bundled.

Edit or share the file, then choose **Import .lua** to open a new draft.
Review the source, supply settings and any feed URL, preview and save. To
update an existing widget instead, open it first and import into its editor.
An imported provider script can still receive updates if the original is hidden.

For built-ins the manifest field `provider` selects `greeting`, `weather`, `stocks` or
`crypto`. `instance` defaults to 0 for the first widget, 1 for the second
and so on. Leave the URL and sample empty to use the provider. Preview reads
an existing snapshot without starting requests. See the [provider fields](skills/luma-widget/references/api.md)
and built-in [greeting](assets/widgets/greeting.lua), [weather](assets/widgets/weather.lua)
and [market](assets/widgets/markets.lua) sources.

### Bundle widgets with a webOS app

Give each widget its own directory under `luma-launcher/widgets/` in your IPK.
Its entry point is `default.lua`. For example:

```text
org.example.home/
├── appinfo.json
└── luma-launcher/
    └── widgets/
        ├── lights/
        │   └── default.lua
        └── status/
            └── default.lua
```

No manifest extension is needed. Keep directory names stable across updates.
Use up to 64 ASCII letters and digits with optional single dots, hyphens or
underscores between groups. Each app can ship up to eight widgets.

Only `luma-launcher/widgets/<name>/default.lua` is imported. It must be a
self-contained UTF-8 script of at most 32 KiB. Luma ignores loose scripts, links
and deeper directories. Sibling files and bundled assets are not loaded.
Keep credentials out of `default.lua`: a paired device can read its source.

On the TV, choose **Settings → Widgets → Add widget → Scan installed apps**.
The list shows the app name, ID and widget directory name. Scanning does not run scripts.
Select a widget to inspect it, choose **Import a copy**, then confirm its
position on Home. Back cancels before placement. On a paired device, use
**Widgets → Lua widgets → Scan installed apps** to open a draft and review its
source before saving. Use **Import .lua** if the package is inaccessible.

Configure connections and bindings separately. Scanning again marks imported
widgets with a check. If `default.lua` changes, **Update available** offers a fresh
copy with its own settings and permissions. Removing the app removes it from
future scans. Copies already saved in Luma remain available.

### Weather mirrors

To follow a selected city, enter a trusted public HTTPS forecast endpoint such as
`https://mirror.example.org/v1/forecast` under **JSON · GET**, then check
**Weather · mirror**. This shares the selected location's coordinates with that
server. Use a fixed path (no query, fragment or template). Luma supplies the
Open-Meteo parameters and parses the same bounded fields as native Weather,
including `forecast=true`. No location means no mirror request. Clear the URL
to return to the native provider. For a different city, configure another
Weather instance and select its `instance` in the script. The name, region
and country reflect the language used when choosing the place.

Without the mirror checkbox you can still use a fixed full URL like
`https://mirror.example.org/v1/forecast?latitude=52.52&longitude=13.41&current=temperature_2m,weather_code,is_day`.
Replace the host and coordinates. Preview with
`{"current":{"temperature_2m":14.2,"weather_code":2,"is_day":1}}`.
The widget uses the original unit, style and location label. Match the coordinates
to the label or edit the Lua. The URL replaces the imported widget's live data source.
Unconfigured originals still use the TV's normal setup action.

## Data sources

Leave **JSON · GET** empty for offline widgets or native providers. Otherwise enter a complete URL.
Luma fetches it when the widget is due on visible Home. Both bundled and custom
scripts receive the parsed response as `ctx.data`. Neither can select the URL,
change the request, or access other scripts. Use only trusted, read-only URLs.
Paired devices can read the stored source, settings and URL. Avoid secrets.

- [Clock](skills/luma-widget/examples/clock.lua): works offline.
- [Forecast](skills/luma-widget/examples/forecast.lua): for an Open-Meteo-compatible mirror,
  replace the host and coordinates in this example:
  `https://mirror.example.org/v1/forecast?latitude=52.52&longitude=13.41&daily=temperature_2m_min,temperature_2m_max&timezone=auto&forecast_days=3`.
  Set `{"city":"Berlin"}` in settings. This widget uses its own feed. Weather,
  Weather Forecast and location search keep their original servers.
- [Watchlist](skills/luma-widget/examples/watchlist.lua): serve
  `{"quotes":[{"symbol":"ACME","price":42,"history":[0.2,0.5,0.8]}]}`.
  Add quotes to rotate the selection each minute.
- For a home status dashboard, enable **LAN** and point to a private IPv4
  address like `http://192.168.1.10:8080/status`. For `{"lights":3}` use
  `ui.number(ctx.data.lights)` in a card. Keep Home Assistant credentials on
  your server. For explicit controls, bind named actions as described below.

### Solar production with SOLARMAN Smart

Solarman is an example you add yourself, not a built-in widget.

#### Add it and connect a plant

1. On a paired device, open **Widgets → Lua widgets → Add widget → solarman.lua** and
   press **Save**. It needs a free 3×2 space, or choose 2×2 or 4×2. The card asks for setup
   until you sign in. It never shows made-up readings.
2. With [international OpenAPI access](https://helpcenter.solarmanpv.com/portal/en/kb/articles/i-want-to-open-api-how-can-i-open-api),
   enter your SOLARMAN Smart **Email** and **Password** plus the approved **App ID** and
   **App Secret**. The paired page asks for them right after **Save**. On the TV they are under
   **Settings → Widgets → Solarman → Configure → Connection**.
   Press **Sign in**. No serial number or bridge is required.
3. If the account has multiple plants, pick one (up to 50 are listed). One plant is
   selected automatically. Return to Home to fetch its totals. Luma uses the TV's
   calendar, so set it to the plant's time zone. Check W, kWh and dates against the
   Smart app on first use. Desktop checks do not verify a physical TV.

The first refresh requests monthly totals for the current year and daily readings
for this month. Select an older year or open a month to fetch its missing details,
back to January two years ago. Luma keeps the results until it restarts. A monthly total
can appear before the daily chart fills in. A visible Home with Solarman enabled refreshes current
production about every five minutes. A dash means current power is unavailable or
was older than 15 minutes when fetched. If nothing can be loaded, the card says why, with
SOLARMAN's own message if it sent one. A failed sign-in does the same.
Requests count against your SOLARMAN API allowance.

**Privacy:** Only enter credentials under **Connection**, never in the script or a chat.
Between a paired device and the TV they are [not encrypted](#connect-a-service), so type them on
the TV if you do not trust your network. Solarman is an ordinary
[connected widget](#connect-a-service).
Luma saves the session token, its expiry and the plant and user IDs in an owner-only file
on the TV, not the password, password hash, email or App Secret. The file is not encrypted
against root access. The script receives readings, not credentials. Each Solarman widget has
its own sign-in. The paired editor preview uses the sample readings shown there. A paired remote can see the
chart on Home but not the sign-in or plant selection screen. Use **Solarman → Configure →
Connection → Disconnect** to erase the session. Removing a widget from the grid just
disables it. Sign in again after the session ends or to choose a different plant after
disconnecting.

#### Chart controls

- Set **Price per kWh** and **Currency** in the editor or on the TV under
  **Settings → Widgets → Solarman → Configure**. Enter the price in the selected
  currency, not cents. The default `{"pricePerKwh":0.28,"currency":"EUR"}` means
  28 euro cents per kWh. Enter `0` to hide the monetary value. If you installed an older
  copy, open it in the paired editor, import the updated script and save it to get the controls.
- Set **Chart style** to **Bars** (default) or **Curve** on the TV or in the paired
  editor. **Chart color** defaults to white (`#FFFFFF`). Pick a color in the editor
  or enter six hex digits on the TV, e.g. `60A5FA` for blue. The settings keys are
  `chartStyle` and `barColor` for both styles.
- Focus **‹**, the date or **›** with Left/Right, then press OK. The arrows step one
  month or year. The date switches between daily and monthly readings. The top right shows
  the selected period's production and its estimated value (e.g. `50.40 kWh | €14.11`).
  The same flat rate applies to all production, including past periods. This isn't a
  calculation of actual bill savings or export payments. Changing currency does not
  convert the price.
- Press **Up** from the controls, then Left/Right to inspect a day or month. In year
  view press **OK** on a month to open it. **Down** or **Back** returns to the date.
  A pointer can hover over dates and click months or controls directly.
- A missing reading breaks the curve and shows a baseline dot in either style.
  A measured zero reaches the baseline or shows a short bar. Future days have
  no target. `≥` marks a partial sum. See the [Lua example](skills/luma-widget/examples/solarman.lua),
  [test fixture](skills/luma-widget/examples/solarman.json) and
  [chart contract](skills/luma-widget/references/layout.md#calendar-history).

#### Current readings · separate microinverter example

This older, smaller card uses an external bridge for **one inverter**. It does not
provide plant history and is not required for the Solarman chart above.

On a paired device, open **Widgets → Lua widgets → Import .lua** and select
[solar.lua](skills/luma-widget/examples/solar.lua). Leave **Settings · JSON** at `{}`.
Paste [solar.json](skills/luma-widget/examples/solar.json) into **Sample JSON for preview**
and select **Preview**. Try `{}` for the empty state. The 1×1 card shows AC output
and today's energy. The 2×1 card adds lifetime production. Neither needs a launcher rebuild.

For live readings, Luma needs a read-only JSON GET. SOLARMAN uses authenticated POSTs,
so run the optional [bridge](examples/widgets/solarman.mjs) on a computer on the same
trusted network as the TV. The Android app does not have to stay open.

1. [Request OpenAPI access](https://helpcenter.solarmanpv.com/portal/en/kb/articles/i-want-to-open-api-how-can-i-open-api)
   for the SOLARMAN Smart account that can view the inverter. This example uses email login.
   In the app's **Device** list, use the **Micro Inverter MI** serial number, not the logger's.
2. On the computer, create a private file **outside this repository** (for example,
   `~/.luma-solar.env`, mode `0600`). Replace the placeholders and both sample addresses.
   `BRIDGE_IP` is the computer's private IPv4 address. Reserve both addresses on the router.
   Keep the password and app secret out of Lua, the paired page, screenshots and chat.

   ```dotenv
   BRIDGE_IP=192.168.1.10
   TV_IP=192.168.1.11
   SOLARMAN_APP_ID='your-app-id'
   SOLARMAN_APP_SECRET='your-app-secret'
   SOLARMAN_EMAIL='your-account-email'
   SOLARMAN_PASSWORD='your-account-password'
   SOLARMAN_SN='your-inverter-serial'
   ```

   The default is the international data center. Add `SOLARMAN_REGION=china` only for
   [accounts in the China data center](https://doc.solarmanpv.com/en/Documentation%20and%20Quick%20Guide).

3. With Node.js 24, run `node --env-file="$HOME/.luma-solar.env" examples/widgets/solarman.mjs`
   from the project root. Leave it running while you want readings. It accepts requests
   only from `TV_IP`. The LAN connection uses plain HTTP. Do not forward port 8787.
4. Enter the printed URL (for example, `http://192.168.1.10:8787/solar.json`) in
   **JSON · GET**, enable **LAN**, then **Save**. Check Home against SOLARMAN Smart.
   Preview uses only the sample, even after you set a URL.

The bridge reuses a [login token](https://doc.solarmanpv.com/en/Account%20Interface/2.1Obtain%20Token)
in memory and requests [device readings](https://doc.solarmanpv.com/en/Device%20interface/3.3Real-time%20device%20data)
on demand at most once every five minutes. It expects [these MI fields](https://github.com/norberttech/ha-solarman/pull/10):
`APo_t1` (W) and, when available, `Etdy_ge0` and `Et_ge0` (kWh). Other models may differ.
An existing home server can instead return the sample JSON shape with `updatedAt` set to
the measurement time in Unix seconds. Use `status` of `online`, `offline` or `alarm`.
The card hides power after a failed refresh, an alarm, an offline report or a reading
older than 15 minutes. Missing energy totals show a dash, not zero. The TV and inverter
should share a time zone so yesterday's production isn't shown as today's.

## Buttons, details and actions

Try **lights.lua** in the paired editor. [The sample](skills/luma-widget/examples/lights.json)
shows two lights. For live use, supply your bridge's status URL, turn on LAN
for a local address, then map names in **actions · JSON**. For example:

```json
{
  "living_room_on": { "url": "http://192.168.1.10/living/on", "lan": true, "method": "POST" },
  "living_room_off": { "url": "http://192.168.1.10/living/off", "lan": true, "method": "POST" },
  "open": { "app": "com.example.app" }
}
```

Replace these examples with your own destinations. Add `kitchen_on` and
`kitchen_off` for the second light. The [script](skills/luma-widget/examples/lights.lua)
chooses a name from the known state. It expects a recent `updatedAtMs` Unix
timestamp from the live bridge and shows unknown or old observations as unavailable.

```lua
return ui.card {
    ui.button {label="Living room", icon="lightbulb", state="on", action="living_room_off"},
    ui.button {label="Film night", icon="play", detail="Open the player", action="open"}
}
```

A button says what it is, and Luma draws it like its own controls. Put buttons below each
other, or inside `ui.grid` and `ui.column` next to text, charts and pictures. The remote
moves between them. OK or a click runs the action. With a `detail`, it opens that first,
and a second press there runs the action. If several buttons have details, use Up/Down or
the on-screen arrows to browse them. Back returns to the button you are viewing. Hover,
rendering and Preview never fire actions. See [all options](skills/luma-widget/references/layout.md#buttons).

`ui.item` is deprecated since Luma 3.29. Widgets that use it keep working, but new ones should use
`ui.button`. See [how to update them](skills/luma-widget/references/layout.md#uiitem-is-deprecated).

Try **media.lua** with its [sample queue](skills/luma-widget/examples/media.json)
to browse descriptions at 2×1 or 2×2. For live use, provide a JSON feed
in that shape with stable identifier keys and optionally bind `player` to
an app. [The example](skills/luma-widget/examples/media.lua) opens the player,
not a particular title. It doesn't implement a service-specific sign-in or deep link.

An installation can bind up to 12 names. Only visible installed apps or fixed
endpoints are supported, with GET, HEAD, POST, PUT, PATCH or DELETE and no body.
Endpoint addresses follow the feed rules. A successful request forces a fresh reading; failure keeps the last
card visible with an error. Missing bindings, stale readings and requests in
progress disable activation. No command response, URL or credential goes to
Lua. Review bindings before saving; **Export .lua** omits them.

### Read-only app and input data

With `provider="apps"` or `provider="inputs"`, explicitly enable **inventory**
in the paired editor. Leave the primary URL empty. Use [the provider fields](skills/luma-widget/references/api.md)
to display visible apps or inputs. Preview with `{"apps":[{"title":"Player","id":"com.example.app"}]}`
or `{"inputs":[{"title":"Console","port":"HDMI 1","connected":true}]}`. A listing
does not grant launch or switching privileges.

## Combine native data with named feeds

Leave the main URL empty to keep the provider. Under **ctx.feeds · JSON · GET**,
configure up to three additional feeds, for example:

```json
{ "calendar": { "url": "https://example.org/calendar.json" } }
```

Replace the example URL with your own. For a Greeting copy, try this sample
in **Sample JSON for preview**: `{"feeds":{"calendar":{"name_day":"Štěpán"}}}`.
Replace `ctx.format.date()` in the copied `ui.text` call with `date` and insert
these lines at the start of `render`:

```lua
local date = ctx.format.date()
local calendar = ctx.feeds.calendar
if type(calendar) == "table" and type(calendar.name_day) == "string" then
    date = date .. " · " .. calendar.name_day
end
```

For Weather, use a `rain` feed and read `ctx.feeds.rain` alongside
`ctx.data.formatted`. Feed URLs are fixed, so choose coordinates matching the
provider. To refresh a feed independently, add `"refresh":3600` beside its URL
(60–86400 seconds). This works for images too. Default: the widget interval.
`ctx.status.feeds.calendar` has `stale` and, after its first success, `updated`
(Unix seconds). The main URL uses `ctx.status.data`; images use
`ctx.status.images[name]`. Guard missing timestamps and preview status.
Only identical requests with matching LAN permission and response type can
share a refresh. See [feed options and previews](skills/luma-widget/references/networking.md).

Public feeds require HTTPS and public IPv4 addresses. LAN mode requires a
literal private IPv4 address and allows HTTP or HTTPS. No redirects, proxies
or arbitrary headers. JSON replies are limited to 64 KiB with a five-second
timeout. Failed refreshes keep the last successful reading and mark it stale.
This cache is in memory, not saved history.

### Connect a service

A script can name one server and its requests. You type a token or sign in on the TV or a
paired device, so there is no file to create and nothing secret in the script. Start with one
of these:

- [home-assistant.lua](skills/luma-widget/examples/home-assistant.lua): one sensor.
- [home-assistant-lights.lua](skills/luma-widget/examples/home-assistant-lights.lua): follow
  and toggle up to three lights or switches.
- [home-assistant-plan.lua](skills/luma-widget/examples/home-assistant-plan.lua): your own
  picture of two rooms for each combination of their lights, beside a button for each.
- [home-assistant-scenes.lua](skills/luma-widget/examples/home-assistant-scenes.lua): up to
  three scenes, each with a picture as its button.
- [zigbee2mqtt-lights.lua](skills/luma-widget/examples/zigbee2mqtt-lights.lua): lights on an
  MQTT broker, without Home Assistant.
- [plex.lua](skills/luma-widget/examples/plex.lua): posters of what to continue watching.
- [sonarr.lua](skills/luma-widget/examples/sonarr.lua): upcoming downloads.

1. On a paired device, import the script, preview it with its sample JSON and **Save**.
   The page then asks for the connection.
2. To connect or disconnect later, tap the widget on the page's grid and choose **Configure**.
   On the TV, open **Settings → Widgets**, select the widget, then **Configure → Connection**.
3. Enter the server address if asked, for example `192.168.1.10:8123`, and the access
   token or sign-in details. Press **Connect** or **Sign in**. If the account has several
   entries to choose from, pick one.

```lua
connection = {server = "lan", token = {header = "X-Api-Key"}},
requests = {queue = {path = "/api/v3/queue", query = {pageSize = 2}}},
```

Read the reply from `ctx.feeds.queue`. The
[API reference](skills/luma-widget/references/api.md#connections) lists every option.

Luma sends the token only to that server and only for this widget. It is saved in an
owner-only file on the TV, not encrypted against root access. Lua, exports, previews
and paired devices never receive it. If the script changes, requests stop until you
choose **Allow changed script**. Only the TV offers that, so a paired device cannot give a saved
token to another script. It can enter the details again. A script that asks for another server or
header needs a new token. **Disconnect** erases the token and the widget's saved state,
and deleting the widget erases both too.

Some widgets keep a connection open and change as soon as something happens. Luma opens it
while Home is on screen and closes it when you leave. If it drops, the card keeps the last
state, marks it as such and tries again after 5 seconds, then less often, up to every
5 minutes.

An MQTT broker asks for a username and password every time, so the TV saves both in the
same kind of file as a token. They are sent only to that broker, without encryption. Create a
separate login for the TV and limit it to the topics it needs. Leave both fields empty for a
broker without a login. Luma does not support encrypted MQTT.

The paired page reaches the TV over `http://`, so what you type there crosses your home network
unencrypted. The TV accepts it but never shows it again. Type it on the TV instead if others
use your network. An unfinished sign-in on a page ends after five minutes without it.

A sign-in sends your details once and forgets them when you leave the screen. The TV
saves the session it gets back, its expiry and identifiers the script needs, such as the
chosen account. When the session ends, the card asks you to sign in again.

Use a token with the least access the service offers. An approved script can send it with
any request to that server, including ones that change something. Replies can appear on
Home. Over `http://` the token and sign-in details cross your network unencrypted.
Self-signed HTTPS certificates are not accepted.

### Authenticated feeds

This is the manual alternative for a feed you configure in the editor.

For a read-only **named JSON feed**, an owner with local filesystem access can
provision a grant. Prefer a bridge if you cannot securely manage a private file.
Do not put the token into a field of the editor.

1. Beside `preferences.json`, create `preferences.widget-auth.json` as the
   same owner, mode `0600` (Unix, max 16 KiB). Example shape only:
   `{"analytics":{"url":"https://example.org/daily","bearer":"REPLACE-LOCALLY"}}`.
2. In **ctx.feeds · JSON · GET** enter only the alias and the exact approved URL:
   `{"site":{"url":"https://example.org/daily","auth":"analytics"}}`.
3. Use `ctx.feeds.site` for the returned data. Preview with synthetic data.

`bearer` sends `Authorization: Bearer`. For a service that expects its own
header, use `header` and `token` instead, for example `"header":"X-Api-Key"`.
The name must start with `X-` and contain only ASCII letters, digits and hyphens.

For a service on your network, add `"lan":true` to both the grant and the feed.
The URL must use a literal private IPv4 address. Over plain `http://` the token
crosses your network unencrypted, so use it only on a network you trust. For
example, a Plex Media Server grant:

```json
{
  "plex": {
    "url": "http://192.168.1.10:32400/hubs/continueWatching?X-Plex-Container-Size=6&excludeFields=summary&excludeElements=Genre,Role,Director,Writer,Country,Media,Guid,Image",
    "header": "X-Plex-Token",
    "token": "REPLACE-LOCALLY",
    "lan": true
  }
}
```

The feed then names the same URL with `"lan":true,"auth":"plex"`. The query drops
summaries and cast lists to stay within the 64 KiB reply limit.

The URL including the query must match exactly. No credentials for images,
mirrors or actions. Authenticated requests are never shared. Remove the grant
to stop future access. Use a narrowly scoped token and a trusted server: paired
editors can bind that alias to that URL, and the response can appear on Home
or in saved state. Removing a grant does not erase previous readings.

## Saved history and selections

Try [visitors.lua](skills/luma-widget/examples/visitors.lua) and its
[sample](skills/luma-widget/examples/visitors.json). Supply a `visitors` number
and optionally a daily `history` array. Without an array, the widget retains
one observation per local day, up to 30. This is an example schema, not a
specific analytics service's API.

Read `ctx.state` (initially `{}`) and return a replacement with the card, for
example `ui.card {state={symbol="ACME"}, ui.text("ACME")}`. Omitting `state`
keeps it. Use at most 16 identifier keys and 4 KiB in total; values may be
booleans, finite numbers, strings up to 128 characters or dense arrays of up
to 32 such values. Only fresh successful renders save. Preview never reads or
writes history. Hidden widgets keep it. **Reset · ctx.state**, deletion or a
new installation revision (including saving edits or changing widget settings)
starts fresh. Existing SDK v1 scripts do not need to change.

## Sharing examples

The [example directory](skills/luma-widget/examples/) is the source collection,
not an automatic installer. Contribute a standalone `.lua`, a synthetic `.json`
fixture for any feed, and setup notes describing optional permissions and empty
states. Keep owner URLs, credentials and local values out of both files. Add a
sandboxed test in `widget-runtime/tests/` covering each supported size and run
`cargo test -p luma-widget-runtime`.

## Contract

Return a table with a stable `name` (1–28 characters), `size` (1–4 columns
by 1–2 rows), optional `refresh` (60–86400 seconds, default 300), and
`render(ctx)`. Each refresh starts fresh. JSON arrays start at index 1.
`ctx.settings` is a JSON object; `ctx.time` contains `year`, `month`, `day`,
`weekday` (Monday = 1), `hour`, `minute` and Unix seconds as `unix`.
`ctx.locale.language` is Luma's language code. `ctx.format.date()` uses the
configured date format, `ctx.format.isoDate()` returns `YYYY-MM-DD` and
`ctx.format.monthDay()` returns `MM-DD` for recurring events.

Return `ui.card { ... }` with one to three lines per grid row:

- `ui.text(value)` or `ui.text(value, {style="caption"})`
- `ui.number(value)` for a headline, including formatted strings
- `ui.progress(fraction)` or `ui.bars({0.1, 0.6, 1})` (1–32 values from 0 to 1)
- `ui.sparkline({0.1, 0.6, 1})` for a trend
- `ui.row {ui.icon("heart"), ui.text("Favorites", {size=22, weight=600})}`
- `ui.row {equal=true, ui.band {upper=0.5, point=0.7}, ui.band {lower=0.3, point=0.4}}`
  for up to 12 aligned columns, as in [Weather Forecast](#weather-forecast)
- `ui.button {label="Kitchen", icon="lightbulb", state="on", action="kitchen_off"}` for a
  [button](#buttons-details-and-actions)
- `ui.grid {columns=2, ui.text("Left"), ui.badge("LIVE")}` for equal-width cells, or
  `ui.grid {widths={3,1}, ui.image("plan"), ui.column {...}}` for different ones
- `ui.stack {ui.image("poster"), ui.badge("NEW")}` to layer content in order
- `ui.divider({color="#FFFFFF40"})` and `ui.lineChart({0, 0.4, 1})`
- `ui.curveChart({0, 0.8, 0.4, 1}, {color="#60A5FA"})` for a smooth, shaded
  curve with 1–32 evenly spaced fractions. For interactive daily and monthly
  charts with gaps, use [`ui.history {style="curve", ...}`](skills/luma-widget/references/layout.md#calendar-history).

Use the **ui.image · JSON · GET** field for up to two owner-selected image
URLs, e.g. `{"poster":{"url":"https://example.org/poster.jpg"}}`.
The preview displays names without downloading images. See the [limits](skills/luma-widget/references/networking.md).

Text, numbers, icons and charts accept `{color="#RGB"}`, `#RRGGBB` or
`#RRGGBBAA` in addition to the theme colors. For example, `ui.progress(0.7, {color="#60A5FA"})`.

`ui.column` is an alias for `ui.card`. See [layout options](skills/luma-widget/references/layout.md)
for named colors, weather icons, positioned rows and font fitting.

Use short single-line labels (96 characters maximum). Luma fits text to the
available width. The preview shows content; final typography comes from the TV.

Installed widgets share 1 MiB of storage, including metadata and hidden widgets.
Source is limited to 32 KiB and settings to 4 KiB per widget.
The in-process Lua VM has a 2 MiB allocation limit and checks instruction and
elapsed-time budgets every 1,000 instructions (about 200,000 instructions or
50 ms). These are cooperative limits, not process isolation. Available functions:
`assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`, `math`,
`table.insert` and basic string operations including `string.format`.
No loaders, bytecode, file access, sockets, OS, debug or TV APIs.
