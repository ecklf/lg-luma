# Luma Widget SDK v1: Lua contract

Return one table from a UTF-8 Lua 5.4 source file:

```lua
return {
    name = "Weekend", size = {1, 1}, refresh = 3600,
    render = function(ctx)
        local days = math.max(0, 6 - ctx.time.weekday)
        return ui.card {
            ui.text(ctx.settings.title or "Days until the weekend"),
            ui.number(days)
        }
    end
}
```

- `name`: nonblank, single line, at most 28 characters.
- `size`: `{columns, rows}` with 1–4 columns and 1–2 rows.
- `refresh`: integer seconds, 60–86400, default 300. Home refreshes only
  while visible. Use minute precision or coarser for clocks and countdowns.
- `render(ctx)`: returns a [card](layout.md). Each run starts in a fresh VM.
  Keep the manifest independent of time, randomness and data.
- `ctx.time`: local `year`, `month`, `day`, `weekday` (Monday 1 through Sunday 7),
  `hour` (0–23), `minute` and `unix` (seconds since Unix epoch).
- `ctx.settings`: JSON object, default `{}`. Example: `{"title":"Weekend in"}`.
- `ctx.data`: provider data, parsed [feed](networking.md) or sample JSON. Arrays start at 1.
  Check types before indexing; JSON null need not behave like Lua `nil`.
- `ctx.feeds`: supplementary responses keyed by the owner's feed names. A
  missing reading may be absent. Keep provider content useful without it.
- `ctx.status.data`, `ctx.status.feeds[name]`, `ctx.status.images[name]`: optional `{stale, updated}` for each configured request. `updated` is the last successful refresh in Unix seconds, absent until success. Preview has no live timestamps.
- `ctx.state`: last saved object for this installation, or `{}`. A valid, fresh card can replace it by returning `ui.card {state={day=ctx.format.isoDate(), values={2,4}}, ui.text("Saved")}`. Omitting `state` keeps the old object. Use up to 16 identifier keys, each holding a boolean, finite number, string (128 characters) or a dense array of up to 32 such scalars. Total compact JSON limit: 4 KiB. Only save information appropriate to store on the TV. Deduplicate readings by timestamp or day; provider or named-feed updates can render again without a new primary reading. See [visitors.lua](../examples/visitors.lua).
- `ctx.locale.language`: Luma interface language code, e.g. `cs`.
  `ctx.format.isoDate()` and `ctx.format.monthDay()` return local `YYYY-MM-DD`
  and `MM-DD` strings for date-keyed data.

## Size variants and settings

Use `sizes={{1,1},{2,1},{2,2}}` instead of `size` to offer up to eight
unique footprints. The first is the default. Branch on `ctx.size.width` and
`ctx.size.height` in grid cells. Preview every size with the same settings.
See [adaptive-weather.lua](../examples/adaptive-weather.lua).

Declare `settings` as an array of 1–12 entries. Each needs a unique `key`
(ASCII letter, then letters, digits or underscores, 32 bytes total), a
single-line `label` (48 characters), `type` and a valid scalar `default`.
Read the current typed values from `ctx.settings`. Unset values use defaults.

| Type      | Example                          | TV interaction                                 |
| --------- | -------------------------------- | ---------------------------------------------- |
| `boolean` | `default=true`                   | Toggle                                         |
| `select`  | `options={"A","B"}, default="A"` | Cycle 1–16 distinct strings                    |
| `number`  | `min=1, max=7, default=3`        | Type a number within inclusive limits          |
| `text`    | `default="Kitchen"`              | Single line, up to 128 characters              |
| `color`   | `default="#60A5FA"`              | Enter six-digit hex with or without `#`        |
| `date`    | `default="2026-01-31"`           | Enter `YYYY-MM-DD` or clear                    |
| `url`     | `default=""`                     | Public HTTPS URL or empty, passed as text only |

Keep private details out of defaults. URL settings never initiate requests.
Feed and image destinations are configured separately by the owner.

## Connections

A script can use one service that needs a token or a sign-in. The owner enters the token or
sign-in details, and a LAN address, under **Configure → Connection** on the TV or a paired
device. Never ask for any of them in Lua, `settings` or a chat.

```lua
return {
    name = "Sensor", size = {1, 1}, refresh = 300,
    connection = {server = "lan", token = "bearer"},
    settings = {{key="entity", type="text", label="Entity ID", default="sensor.power"}},
    requests = function(ctx)
        return {sensor = {path = "/api/states/" .. ctx.settings.entity}}
    end,
    render = function(ctx)
        local sensor = ctx.feeds.sensor
        return ui.card {ui.text(type(sensor) == "table" and sensor.state or "No reading yet")}
    end
}
```

- `sdk`: the newest SDK version the script needs. Leave it out for version 1, which is all
  there is so far. Luma rejects a script that needs a newer one. Connections, `ui.button` and
  `widths` need Luma 3.29 or later, and 3.28 cannot say so.
- `connection.server`: `"lan"` for a private IPv4 address the owner enters, or a fixed
  `"https://api.example.org"` without a path.
- `connection.token`: `"bearer"`, `{header = "X-Api-Key"}` for one `X-` header, or
  `{authorization = "Token"}` for another word before the token in `Authorization`.
- `requests`: a table, or a function returning one. Declare up to 8 JSON and 6 image
  requests, each with a `path` and optional `method` (`"GET"`, `"POST"` or `"QUERY"`), `query`, `body`
  (a table, not with GET), `refresh` (60–2592000) and `image = true`. Put query values in
  `query`, which encodes them. Only request data here: these run without the viewer.
- The function can read `ctx.settings`, `ctx.time`, `ctx.size`, `ctx.state`, `ctx.history`,
  `ctx.live` and the replies so far in `ctx.feeds`. New replies call it again, up to three times per
  refresh, so a list can name the posters to fetch. See [plex.lua](../examples/plex.lua).
- Luma keeps a reply until its `refresh` is over, even while the script asks for something
  else, and forgets it when Luma restarts.
- A [button](layout.md#buttons) carries what it sends: `action = {path = "/toggle", body = {id = 1}}`
  takes the fields of a request without `refresh` or `image`. `method` is `"POST"` by default
  and can also be `"GET"`, `"HEAD"`, `"PUT"`, `"PATCH"`, `"DELETE"` or `"QUERY"`. Luma sends it
  only when the viewer presses OK, which is why requests that load data cannot use all of them.
  GET and HEAD have no `body`, and QUERY needs one. See
  [home-assistant-lights.lua](../examples/home-assistant-lights.lua). An action that is only a
  name is a binding of the owner, which never gets the token.
- Read JSON from `ctx.feeds[name]` and show images with `ui.image(name)`. Freshness is in
  `ctx.status`. Always handle a missing reply.
- `ctx.history`: `{year, month, yearly}` while the viewer browses an older month or the yearly
  view of a [calendar history](layout.md#calendar-history), otherwise absent. Load that
  period and always include the newest month.
- A connection excludes `provider`, feeds, images, inventory and LAN access from the
  editor.
- Luma shows its own card instead of calling `render` until the owner connects, once the
  token or session no longer works, and while nothing has ever arrived. It then
  gives the reason, such as `HTTP 404`. Never replace missing readings with made-up ones.
  Preview with `{"feeds":{"sensor":{"state":"42"}}}`.
- Any change to the script needs the owner's approval on the TV. Changing settings or size
  does not.

### Live connections

`live` keeps a connection open while Home is on screen, so the card changes as soon as
something happens. Use it for a WebSocket on the connected server:

```lua
connection = {server = "lan", token = "bearer", expired = {type = {"auth_invalid"}}},
live = {path = "/api/websocket", send = {
    {after = {type = "auth_required"}, message = {type = "auth", access_token = "{token}"}},
    {after = {type = "auth_ok"}, message = {id = 1, type = "subscribe_trigger",
        trigger = {trigger = "state", entity_id = "binary_sensor.door"}}}
}},
update = function(ctx, message)
    if message.success == false then return nil, message.error.message end
    if message.type ~= "event" then return nil end
    return {door = message.event.variables.trigger.to_state.state}
end,
render = function(ctx) return ui.card {ui.text(ctx.live.door or "No change yet")} end
```

Or for topics on an MQTT broker, which needs neither `token` nor `requests`:

```lua
connection = {server = "lan", protocol = "mqtt"},
live = {
    topics = {lamp = "zigbee2mqtt/lamp"},
    send = {{topic = "zigbee2mqtt/lamp/get", message = {state = ""}}}
},
render = function(ctx)
    local lamp = type(ctx.live.lamp) == "table" and ctx.live.lamp.state
    return ui.card {ui.button {
        label = "Lamp", icon = "lightbulb",
        state = lamp == "ON" and "on" or lamp == "OFF" and "off" or "unknown",
        action = {topic = "zigbee2mqtt/lamp/set", message = {state = "TOGGLE"}}
    }}
end
```

- `live`: a table, or a function returning one or `nil`. The function can read what `requests`
  can. A different result opens a new connection, so never put `ctx.time` in it.
- `path` and `query` work as in `requests`. Luma uses `wss://` for an `https://` server and sends
  the token in the same header as for requests.
- `reset = true` on a WebSocket starts each connection with an empty `ctx.live` and hides
  the previous card when Home closes. Use it when a subscription sends a full snapshot.
  By default Luma keeps the last readings for streams that only send changes.
- `topics`: 1–16 names with an MQTT topic each. `+` and `#` work as wildcards.
- `send`: up to 8 messages after connecting. `after` waits for a message with these fields,
  which `update` then does not see. `"{token}"` as a whole string stands for the token, only
  here. A table is sent as JSON, text as it is, and an empty table as `{}`.
- `update(ctx, message)`: optional. Return the new `ctx.live`, which is always a table and at
  most 64 KiB, or `nil` to ignore a message. Return `nil` and a reason to give up, for
  example on an unknown device. Luma shows the reason and tries again later. An MQTT message is
  `{name, topic, payload}`, with the payload decoded if it is JSON.
- Without `update`, `ctx.live` is the latest JSON object, or for MQTT the latest payload of
  every topic by name.
- `requests` run again after new messages, so a state can choose a picture. See
  [home-assistant-plan.lua](../examples/home-assistant-plan.lua).
- An action with a `message`, and a `topic` for MQTT, goes over the open connection. It fails
  if the connection is down or an MQTT broker does not confirm it within 5 seconds.
- `ctx.live` stays while the connection is down. `ctx.status.live` has `stale` and `updated`.
- A message can hold 64 KiB. A larger one ends a WebSocket and is passed over on MQTT, as are
  binary payloads. Cards redraw at most about twice a second.
- Preview the way messages arrive: `{"messages":[{"name":"lamp","payload":{"state":"ON"}}]}`.

### Sign-in

Use `login` when a service exchanges account details for a token. This one also asks which
of several plants to show:

```lua
connection = {
    server = "https://api.example.org", token = "bearer",
    login = {
        fields = {
            {key="email", type="email"}, {key="password", type="password"},
            {key="app_id", label="App ID"}
        },
        request = {path = "/token", query = {appId = "{app_id}"},
            body = {email = "{email}", password = "{password:sha256}"}},
        token = "access_token", expires = "expires_in", keep = {user = "uid"},
        accounts = {request = {path = "/plants", query = {user = "{user}"}},
            list = "data.plants", id = "id", name = "name"}
    },
    accept = {success = true}, expired = {code = {2101019}}, message = "msg"
}
```

- `fields`: 1–6 details with a `key`, a `type` (`text`, `email` or `password`) and a `label`.
  Luma translates the labels of `email` and `password` if you leave them out.
- `"{key}"` as a whole string stands for what was typed, and `"{key:sha256}"` for its lowercase
  hex SHA-256. Only `login.request` can use them. Lua never sees the values.
- `token`, `expires` (seconds from now) and `keep` name fields in the login reply. Use dots
  for nested fields. Without `expires`, a session lasts until the server refuses it.
- `accounts` lists up to 50 choices after signing in. One choice is taken without asking.
- Requests and the actions of buttons can use `"{account}"` and the names in `keep`. A field whose value
  is missing is left out.
- `accept` lists reply fields every successful reply must have. `expired` lists values that
  mean the session is over. `message` names the field that explains a refusal, which Luma
  shows to the viewer. Use them for services that answer errors with HTTP 200.

## Read-only providers## Read-only providers

Set `provider` alongside `name` and `size`. Leave the URL and preview sample
empty to use native data. `instance=0` is the primary card. Set `instance=1`
for a configured second Weather, Stocks or Crypto widget. A local copy shares
the original settings and service, including when the original is hidden.

- `greeting`: `greeting` (localized text) and `show_date`.
- `weather`: `style` (`one_line`, `compact`, `standard`, `no_icon`), `small`,
  `icons`, `show_location`, optional `location` label, `loading`, `failed`.
  A reading adds `temperature` (Celsius), `formatted`, `icon` and `condition`.
  Configured locations include `latitude`, `longitude`, `region` and `country`.
  The owner can enable a [forecast mirror](networking.md). Set `forecast=true`
  in the manifest to request additional data on visible Home. Keep the primary
  feed URL empty. Guard `ctx.data.forecast` and all optional values, including
  when previewing before a reading is cached. Use the location's local ISO time.
  - `current`: `temperature_2m` (°C), `weather_code`, `relative_humidity_2m`
    (%), `wind_speed_10m` (km/h), `uv_index`.
  - `hourly`: up to 24 rows with `time`, the current fields, `precipitation`
    (mm), `precipitation_probability` (%), `sunshine_duration` (0–3600 seconds),
    `is_day` (0 or 1) and `icon` when the code and day flag are available.
  - `daily`: up to seven rows with `time`, `weekday` (Monday 1 through Sunday 7),
    `temperature_2m_min`, `temperature_2m_max`, `weather_code`, `icon`,
    `precipitation_sum` (mm), `sunrise`, `sunset` and `uv_index_max`.
  - `minutely_15`: up to twelve rows with `time` and `precipitation` (mm).
    Resolution depends on regional forecast availability.
- `stocks` or `crypto`: `kind`, `symbol`, `configured`, `failed`. A quote adds
  `price`, `currency`, `formatted`, `age` and optionally `change` (percent).

Two additional providers require explicit **inventory** consent in the paired
editor and an empty main URL. They are read-only snapshots, not live device
controls. Preview with sample JSON, not the TV's actual inventory.

- `apps`: `ctx.data.apps`, up to 64 visible `{id, title}` entries, no placeholders or artwork.
- `inputs`: `ctx.data.inputs`, up to 32 visible `{id, title, port, connected}` entries, no USB storage. `connected` may be unknown.

Use `ctx.format.date()` for today's localized date, `ctx.format.temperature(celsius)`
for local units, `ctx.format.temperature(celsius, true)` for degrees without the
unit letter and `ctx.format.currency(price, "EUR")` for a price with code.
Prefer provider `formatted` when present. `ctx.i18n(key)` returns a localized
string or the key itself. Keys: `weather`, `weatherForecast`, `greeting`, `stocks`, `crypto`,
`notSet`, `lastReading`, `setWeatherLocation`, `loadingWeather`,
`weatherUnavailable`, `marketChangeUnavailable`, `configureInSettings`,
`marketUnavailable`, `marketLoading`.

## Sandbox

Use `assert`, `ipairs`, `pairs`, `next`, `tonumber`, `tostring`, `type`,
`math`, `table.insert` and basic string functions such as `string.format`,
`sub`, `len`, `byte`, `char`, `lower`, `upper` and `reverse`. Avoid pattern
matching, `string.rep`, `table.sort`, `pcall`, loaders, modules, coroutines,
OS, files, sockets and device APIs. Only the bounded `state` object can persist;
the Lua VM itself is always fresh. Reset in the paired editor to clear it.

Budget: 32 KiB source, 4 KiB settings, 2 MiB VM memory and approximately
200,000 instructions or 50 ms. Bound loops and avoid large temporary strings.
