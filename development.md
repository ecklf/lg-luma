# Luma development

## Layout

```text
Cargo.toml / Cargo.lock       Rust workspace and pinned dependencies
src/                         Rust launcher, platform adapter and GLES2 shaders
assets/                      Editable SVGs, fonts, wallpapers, translations and artwork metadata
vector-geometry/             Shared fill tessellation and vector boundary coverage
tools/vector-assets/         Host-only SVG compiler
tools/                       Asset preparation, SDK/runtime setup, packaging and release feed
tests/                       Desktop rendering and mocked HTTP smoke scripts
tv/autostart.sh              Optional cold-boot launch hook
tv/home.sh / luma-helper         Optional root-only native Home integration
dist/                        Generated ARM IPK, checksum and Homebrew feed
.build/                      Generated assets, SDK/runtime caches and rendering diagnostics
```

The launcher is rendered natively, without React, JSX, Vite or a browser runtime. Node/pnpm
remain build/deployment tools for Sharp, the webOS CLI and formatting/linting. The installed app
is the Rust executable `luma`, with app ID `com.ecklf.luma`. The companion pages in
`assets/wallpaper-upload/` and `assets/tile-editor/` are plain HTML/CSS/JavaScript, embedded in the
native executable and served temporarily to the owner's phone or computer; they do not render the
TV interface.
The paired-device page uses solid dark surfaces, never the configured TV wallpaper as a backdrop.
The floating preview does not use liquidGL, WebGL effects or an ambient background.
Its dedicated Remote page uses a compact handset layout with a large directional pad, a row of
Options, App Switcher, Back and Home buttons, audio and playback controls. Four clipped ring sectors
with chevrons provide clear directional segments and hit boundaries. The dark, textless center retains
its enlarged size and localized Select name. Focus and pressed states distinguish the selected sector
without moving controls. Playback uses equal-sized SVG glyphs. The navigation row centers each icon
with flex layout. Navigation and utility buttons are icon-only with localized
accessible names and tooltips. Inputs use an icon-triggered dropdown menu with arrow/Home/End
navigation, Escape/Tab dismissal, outside-click dismissal and focus return. Polling does not
rebuild an unchanged open menu. Keyboard, sleep and power
actions open separate native dialogs, with Escape/Done dismissal and focus return. Power off
still requires two taps, and closing its dialog resets confirmation. On wide screens
(at least 900px wide and 541px high), the paired Remote page shows the existing 16:9
JPEG preview in a second column by default, including when reopening a remembered Remote
page. Closing it leaves a button in the same space to resume without moving the handset.
Narrow or short windows start with the preview off. The monitor button toggles either layout.
The default follows viewport changes until an explicit choice, which lasts until reload or unpairing.
Settings and pairing never start a preview. Hiding the preview, leaving Remote, unpairing
or hiding the document without active system PiP aborts the pending request and discards
late frames. Already started TV capture work may finish. Launcher navigation works without video.

On smaller screens the preview is a non-modal, fixed in-page PiP. `pip.js` handles dragging
from its title handle, arrow-key movement (Shift for larger steps), Home to reset,
compact/expanded sizing and close/Escape. Its position is session-local and bounded to the visual
viewport after movement, zoom or resize. Docking stops dragging and hides the floating-only
controls. Closing returns focus to the monitor button. Neither mode adds audio or higher
capture rates. Dragging uses the titlebar, not the tappable Luma picture.
On iOS and iPadOS, `iosPreview` draws the same decoded frames to a 1024×576 canvas and feeds
its captured stream to a muted inline video. A separate button requests system PiP from a user
gesture after playback starts. Only confirmed entry hides the in-page preview. Unsupported or
rejected requests leave the in-page controls available. While native PiP is active the same
poll may continue when the document is hidden, subject to browser suspension. Exiting system
PiP stops preview, and pagehide tears down polling and tracks. Safari behavior needs device testing.
The mobile remote uses a safe-area-aware `100dvh` grid with an auto-sized header. Portrait
rows share spare height through flexible margins that collapse on short screens.
Short landscape layouts put the D-pad beside the controls
to fit without scrolling. Desktop scales the handset, buttons and D-pad to the available height.
The floating preview has a compact 32px toolbar and defaults above
the D-pad on portrait phones. Status messages are fixed toasts so
they cannot wrap the header and move the controls.
The top row holds Power, Inputs, Quick Settings (two switches), Advanced Settings (gear) and Preview.
Playback, sleep and keyboard sit below it, followed by volume. The directional pad and
navigation row occupy the lower part of the handset for one-handed use.
Page selection is remembered locally, with Settings as the default. Both views share header
spacing, and the toggle reserves room for the longer of its two localized labels. Settings
uses a category sidebar at 900px and above and a native select below that breakpoint, sharing one
persisted category. The sidebar and settings rows align with the header edges. The Settings
label is accessible but visually hidden. Reserve root scrollbar
space so short/long category changes do not move the shell, sidebar or content column horizontally.
Status toasts are subdued, but errors remain visible. Keyboard
shortcuts work without an on-screen instructional label. A top-right information button opens a
native modal dialog with the current device's pairing name, the trusted-network warning and its
own unpair action. Keep device controls grouped in the dialog, not in a persistent footer.
The dialog closes when pairing ends, and failed unpair requests show an inline error with retry.
Use visible native selects for configuration choices, including widget options, input visibility
and shortcut request methods. Preserve typed values when serializing choices. The remote's
sleep-timer dialog retains quick segmented presets. Show a header reconnect action on network
failure, not a positive connected/live label. Normal preview long-poll deadlines are not failures.

## Toolchain and commands

```sh
nix develop
pnpm install --frozen-lockfile
pnpm assets
pnpm dev
```

The flake supplies Rust 1.93, Cargo/rustfmt/Clippy, Node.js 24, pnpm 10.34.5, SDL2, pkg-config,
woff2, Python/fontTools, CMake and Git. Linux includes Mesa and Xvfb. Supported Nix hosts are
Apple Silicon macOS and ARM64/x86-64 Linux. Without Nix, supply those tools and Rust 1.89+,
including `armv7-unknown-linux-gnueabi` for TV builds. No browser installation is needed.

| Command                   | Purpose                                                    |
| ------------------------- | ---------------------------------------------------------- |
| `pnpm dev [--options]`    | Run the desktop preview                                    |
| `pnpm assets`             | Prepare fonts, vector artwork and raster backgrounds       |
| `pnpm screenshots`        | Capture native Home, Apps, General and Inputs into `docs/` |
| `pnpm assets:vector`      | Recompile bundled SVG icon/logo meshes                     |
| `pnpm assets:fonts`       | Restore checksum-pinned Noto font source if needed         |
| `pnpm sdk`                | Download/relocate a pinned host webOS SDK                  |
| `pnpm runtime`            | Prepare checksum-pinned SDL-webOS                          |
| `pnpm build`              | Release ARM cross-build using the webOS SDK                |
| `pnpm run package`        | Assets, cross-build, IPK verification and Homebrew feed    |
| `pnpm package:switcher`   | Alias for `pnpm run package`                               |
| `pnpm deploy --device tv` | Build/install/launch through an ares device profile        |
| `pnpm check`              | Oxlint and workspace Clippy, without executing tests       |
| `pnpm format:check`       | Rust and tooling/document formatting checks                |
| `pnpm test`               | Release-tooling and Rust workspace unit tests              |
| `pnpm test:icons`         | Mocked runtime icon reads and bundled vector checks        |
| `pnpm test:smoke`         | Desktop rendering, mocked weather and localization checks  |
| `pnpm test:visual`        | Compare native 1920×1080 screenshots with checked goldens  |
| `pnpm changeset`          | Add a release note and requested version bump to a PR      |
| `pnpm version:check`      | Check synchronized app release versions                    |

For TV builds, run `pnpm sdk` once per checkout. `nix develop` exports `WEBOS_NDK` when it
finds the local compiler. The build also checks `.build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot`
itself, so installing the SDK does not require restarting the shell. An explicit `WEBOS_NDK`
takes precedence in both cases.

The TV target is ARMv7 **soft-float calling convention**, `gnueabi`, not `gnueabihf`. Codegen
uses the NDK's Cortex-A9/VFP baseline with NEON disabled for Rust code. Hardware floating point
is enabled without changing the calling convention; the pinned compiler emits unstable-feature
warnings for those target switches. `src/webos-compat.rs` implements `getauxval` for the SDK's
older libc by reading real kernel auxiliary values, used by Rust startup and TLS CPU detection.

The NDK's SDL is a link-time stub with Wayland disabled. `tools/webos-runtime.mjs` instead pins
SDL-webOS `release-2.30.12-webos.5`, standard SDL ABI, with archive/library SHA-256 verification.
The linker uses that release. `pnpm build` also cross-compiles the overlay-capable
SDL-webOS revision pinned in `tools/switcher-sdl.sh` with CMake and gawk. The package
loads this ABI-compatible `libSDL2-2.0.so.0` from `$ORIGIN/lib`.
Desktop pkg-config paths are isolated from the ARM build. `WEBOS_NATIVE_LIBS` can point to
explicitly selected ARM webOS shared libraries; SDL overrides must have a real webOS/Wayland
backend. Avoid copying the whole SDK library directory or the TV's graphics drivers/libc.

### Release binary size

Release builds use full link-time optimization, one codegen unit and stripped symbols.
`pnpm build` selects Thumb-2 instructions on Cortex-A9 and defaults to `opt-level = "z"`
for webOS. The gnueabi calling convention and VFP baseline are unchanged. The font parser,
glyph tessellator and fast preview JPEG encoder retain level 3. Desktop releases keep the
default speed optimization. Full LTO can increase release link time and memory use.
Panic unwinding is retained because Luna subscription callbacks recover from handler panics.

`build.rs` compresses the translation catalog and companion HTML, CSS and JavaScript into
Cargo's output directory. Translations decode once on first use; the companion workers
decode individual assets on demand and send the original bytes. When adding a page asset,
update both the build list and the explicit routes in `src/bundle.rs`.

The runtime font parser enables only `std` and `variable-fonts`. Character maps, metrics,
legacy `kern` tables and glyph outlines remain available, including variable-font outlines.
The renderer does not use glyph names or the optional OpenType/Apple shaping tables.

Compare sizes using the same pinned toolchain, target, features and build environment on
both revisions. For TV measurements, run `pnpm build`, then measure
`target/armv7-unknown-linux-gnueabi/release/luma` and its siblings `luma-helper` and `luma-early` in bytes.
For a speed comparison on TV, rebuild with `CARGO_PROFILE_RELEASE_OPT_LEVEL=3 pnpm build`
and compare frame pacing, first use of new glyphs and companion preview latency.
Desktop measurements use `cargo build --locked --release --package luma --package luma-tv-helper`
and `target/release/`. Desktop results do not establish TV size or performance.

## Controls and navigation

Settings → Control Center, directly below General, groups Device Pairing and Guest Wi-Fi.
The top-right menu retains launcher/TV settings and shows icon-only link/person-with-Wi-Fi tiles only for enabled
features. Its four-column grid uses the rightmost two columns for circular, icon-only 1×1
controls: TV settings/Luma settings above Guest Wi-Fi/Device Pairing. A partial bottom row aligns right.
Luma settings opens focused in the top right. Its logo is black when focused and white otherwise.
Remote Up/Down follows rows and Left/Right moves between tiles without wrapping
through empty cells. Guest Wi-Fi shares a manually configured network, not a hotspot or TV network change.
`guest_wifi`, `guest_wifi_ssid` and `guest_wifi_password` persist locally; SSIDs are limited to
32 UTF-8 bytes and WPA/WPA2 passwords to 8–63 printable ASCII characters. Empty passwords
represent open networks. Settings contains configuration only. The Guest Wi-Fi tile opens the
shared dark QR dialog with inverted modules, a Luma center mark, high error correction and a
four-module quiet zone. QR payloads escape Wi-Fi delimiters.
Guest Wi-Fi credentials, editing and QR screens are private to the TV and excluded from companion
live previews/settings. The paired web UI has a Control Center tab for web access, whole-TV control
and the Guest Wi-Fi sharing switch only. Pairing new devices and managing other trusted devices
remain TV-only. All three switches require explicit `api/settings?change=<key>` requests so stale
or older pages cannot overwrite them. Disabling web access asks for confirmation and shows how to
re-enable it on the TV, without deleting pairings. Disabling sharing hides its shortcut and code
without deleting credentials.
`pnpm screenshots --control-center` captures the category, enabled shortcut tiles, configuration
and a sample guest Wi-Fi QR dialog using isolated, non-production credentials.

Mouse and Magic Remote wheel input uses SDL's precise floating-point deltas, with
integer-tick fallback and flipped-direction normalization. Never add both representations
of the same event. Horizontal wheel input over overflowing favorites scrolls their strip.
When more than six favorites fill the strip, a vertical wheel over a favorite card on the
resting rail scrolls the strip horizontally and consumes the event instead of opening Apps.
Otherwise vertical wheel over Home opens `Page::Apps` when Jellyfin rows or drawer apps exist,
focusing the first row card/Retry when present else the first drawer app (or first dock app
when all visible apps are favorites). On `Page::Apps` vertical wheel scrolls the Jellyfin rows
and original app grid inside the Apps viewport and re-hit-tests pointer hover/focus/backdrop
preview at the last pointer position; scrolling up at the top returns Home. Settings retain
their viewport bounds and values while scrolling.
On webOS, missing keycodes for standard arrow and OK scancodes fall back to their
navigation keycodes. Desktop keymaps and existing nonzero TV keycodes are preserved.
These paths have automated desktop coverage; verify physical remote and mouse behavior
on the target TV before claiming a hardware fix.

Left/right navigation wraps between the first and last visible app in the favorites dock
(on Home and in the drawer) and the app drawer grid. This is always enabled, with no preference.
Drawer navigation still crosses row boundaries in list order; Up/Down keeps its six-column
behavior. App management and favorite reordering retain their existing non-wrapping behavior.

Focused settings rows, sidebar pills and corner-menu actions retain bright glass with dark
labels/icons. Text tint is applied in the fragment shader, separately from glyph coverage.
Desktop GL/GLES checks do not replace webOS hardware verification of label contrast.

For #350, the source already requested dark text on bright actions while TV photos
showed faint labels beside correctly dark icons. Applying the per-draw text tint in
the fragment stage avoids the constant-color varying path, but this is a candidate
driver workaround, not a confirmed diagnosis. Before merging, verify focused and
unfocused settings rows/sidebar pills, both clock-menu actions, and the wallpaper
selection action on the affected webOS 25 TV. Check both MSAA and Analytic text modes,
including moving focus away and back so cached glyph geometry is exercised.

SDL-mapped game controllers (including PS5 DualSense when recognized by the TV's SDL
backend) use D-pad or left stick to navigate, Cross / A for OK, Circle / B for Back,
and Options / Start for the context menu. Holding OK or Back uses the same behavior
as the remote. Controllers connected before startup and hot-plugged controllers are
opened automatically. Input is ignored while Luma is unfocused or hidden; disconnecting
cancels pending holds. USB/Bluetooth availability depends on the TV firmware and SDL
backend; verify both on hardware before claiming support for a specific TV.

The native Settings columns align with the header at 84 px from either edge. A 560 px category
column leaves room for nested paths, with a 72 px gap before the 1120 px detail column.
General orders Clock, Language, UI sounds, App Drawer, App Switcher and Reduced motion.
App Drawer uses distinct layout and text-field icons for Style and App names. System's
Attributions action uses a copyright icon without a trailing chevron.

Home returns select the first favorite, including TV focus restoration from Home or the drawer
without a lifecycle relaunch. Focus-only restoration preserves settings and overlays. Stationary
SDL mouse-motion notifications do not replace remote focus. On webOS, the first pointer-position
report after startup or a Home return establishes a baseline, even if SDL supplies a nonzero
relative delta. Hover is also suppressed for 750 ms during the foreground handoff while position
tracking continues; remote navigation and explicit pointer clicks remain immediate. Afterward,
only fresh position changes can replace remote focus. Remote keys arriving
before the window-focus event also trigger Home recovery. Verify
returning from an app and an HDMI input, and dismissing the system keyboard, on a TV.

General → App Drawer → App names is off by default, preserving the compact, unlabeled drawer.
When enabled, the app drawer shows a centered, single-line name beneath the focused grid card
in both styles, with wider row spacing and scroll padding for the name. Long names are ellipsized
to the card width. Favorites, Home previews and app-management cards stay unlabeled; labels do not
change card sizes or hit regions. Focus reveal includes the label height so the focused app name stays inside the
viewport. The preference is stored as `show_drawer_app_names`.

### Lua Home widgets

See [Widget SDK v1](WIDGETS.md) for the contract and examples. `widget-runtime` embeds
vendored Lua 5.4 through mlua. It owns the restricted environment, feed policy and row
validation. `src/widgets.rs` budgets 1 MiB of compact JSON for installed widgets in preferences,
checks edit revisions and schedules up to four concurrent Home refreshes off SDL.
`src/view/widget_layout.rs` consumes only
validated rows. Greeting, Weather (including style previews), Weather Forecast, Stocks and Crypto use
the same sandbox and layout primitives as installed scripts. `assets/widgets/markets.lua`
is shared between both quote types. `src/widgets/providers.rs` captures provider state,
formats localized data and caches results by input. A separate bounded queue for bundled
scripts keeps custom HTTP latency out of built-in rendering. The launcher owns placement,
weather setup focus and actions. An enabled imported widget subscribes to its source provider
even if the original card is hidden. A primary URL replaces the provider. Up to three
supplementary GETs preserve the provider. Named feeds and images can override the
widget interval; provider-only changes reuse cached responses. `src/widgets/scheduler.rs`
tracks monotonic deadlines and per-source last successful timestamps. Workers started
in one tick share identical unauthenticated requests by exact URL, LAN grant and media
kind. Authenticated requests, actions and later batches are never coalesced.
`src/widgets/requests.rs` reads optional private, exact-URL grants for named feeds. A
grant sends either a bearer token or one owner-named `X-` header, and reaches a literal
private IPv4 address only when both the grant and the feed allow LAN. The
[owner setup](WIDGETS.md#authenticated-feeds) is deliberately
outside the paired HTTP UI. [Connections](#widget-connections) let a script declare its own requests. A Weather mirror uses the selected instance's coordinates,
the host's fixed query and the same bounded forecast parser. Apps/Inputs snapshots
are separately opt-in and exclude hidden apps, placeholders, storage and artwork.

The paired editor can open bundled source as a draft and save it as a separate widget.
The paired editor exports only Lua source, using a revision for installed scripts and
a widget ID for built-ins. Imports stay in the browser until preview or save.
`/api/lua` uses the existing paired-device authorization and write header. Authoring is
companion-only; the TV can move, hide and restore installed widgets. Preview uses sample
JSON or an existing provider snapshot and the companion renders the rows approximately.
Scripted and capture runs disable custom
feed and endpoint requests and do not load or write saved script state. Run
`cargo test -p luma-widget-runtime` for the offline SDK fixtures.

`ui.button` describes a control and is no event handler. `src/view/widget_layout/button.rs` picks
its shape from the room it gets and draws the state, focus and waiting. Cards with buttons or
charts share the glass of a history card. `src/state/lua_items.rs` tracks focus by installation,
ID, position among the card's buttons and rendered action. The runtime keys an action the script
wrote on a button by what it sends, so a press never runs what a later render put there. Only an
explicit activation of a current, fresh button can send it or resolve an owner binding. Apps must still be
visible in inventory. Endpoint requests run once on a worker; success invalidates
feed deadlines, failure leaves the last reading visible. No action response goes
to Lua. Private `preferences.widget-<slot>.json` files hold up to 4 KiB of validated
`ctx.state` per installation revision. Replacement, deletion or reset revokes old
writers; hiding keeps the file. Preview and export exclude saved state. Reset is a
revision-checked authoring command on `/api/lua`, not a new global TV setting.

When a saved Lua widget cannot be decoded, Luma skips that slot and preserves its JSON
across saves. The slot stays reserved so another installation cannot take over its private
state or credentials. A compatible build reads it again on startup. Invalid JSON or an
unreadable preferences container still fails the load.

`widget-runtime/src/config.rs` validates size lists and typed settings. The TV
edits the persisted manifest's values and selected footprint without evaluating
Lua on SDL. The paired editor inspects source on its HTTP worker. Widget revisions
invalidate stale edits and renders. The native weather worker requests bounded
forecast intervals only for active subscribers to that location. Extended fields
stay in memory while the regular Celsius reading retains its existing disk cache.
The built-in [Weather Forecast](WIDGETS.md#weather-forecast) uses the primary Weather
provider even when the current-conditions card is hidden. It shares the city, unit and icons,
not placement or size. `show_weather_forecast` defaults to false; `weather_forecast_position`
and `weather_forecast_small` persist its footprint. The paired page sets size through
`/api/widgets` with `{"action":"weather_forecast","small":true}`. Its bundled script
uses `forecast=true` to receive up to 24 local hours and seven calendar days. It displays
six days at 4×2 or three at 2×2, each centered under two hourly tiles. The provider
validates timestamps, maps condition icons and supplies numeric weekdays independently
of the TV clock. `ui.row {equal=true, ...}` aligns the chart, readings, icons and times.
Run `pnpm screenshots --weather-forecast` to capture both sizes with the same offline
sample served over loopback by the screenshot tool.

The widget worker decodes owner-configured images and shares thumbnails with
the renderer for upload. `widget-runtime/build.rs` derives allowed icon names
from the SVG source directory.

For manual hardware verification, use a test installation and synthetic data:

- With inventory consent off, verify Apps/Inputs samples in Preview. After opting
  in, compare visible entries with the launcher, then hide an app and an input
  and verify they disappear on refresh. Check unplugged HDMI and attached USB.
- With **media.lua**, browse details by D-pad and pointer. Back must restore the
  displayed row. Bind a harmless installed app and confirm that browsing does
  not launch it. Hide the app and confirm that activation no longer launches it.
- With **lights.lua**, use a disposable bridge that logs dummy actions. Verify
  one request per OK, no repeats on hold, a refresh on success, and preserved
  readings with an error on failure. Test an old timestamp and a disconnected
  bridge. Neither stale state should be actionable.

These widgets reuse launcher inventory, not new TV services. Tuner access,
programme guides and firmware-specific deep links need separate device support,
maintainer ownership and hardware verification.

### Widget connections

`widget-runtime/src/connection.rs` parses `sdk`, `connection`, `requests` and what buttons send. Raise its
`SDK` constant with a manifest field that scripts may depend on, once per release. 3.29 is the
first release that checks the number and calls everything so far 1, the default. A request holds a path, query
and body in which `"{name}"` stands for a value only the host knows. `Request::send` prepends the
approved origin, fills in the values and checks the URL again, then `feed::Call` applies the same
resolver, redirect, timeout, size and reflected-token rules as other feeds.

`widget-runtime/src/login.rs` runs a sign-in from the script's description. Typed details exist only
in the open form and in that one exchange. Only `login.request` may name them, so no later request
can send a password or its hash. Lua sees neither the login reply nor the list of accounts.

`src/connections.rs` stores the server, header, token, expiry, kept identifiers and the script's
SHA-256 in `preferences.connection-<slot>.json` (0600). `Connections::ready` returns them only for
the exact script the owner allowed. A changed script waits for approval, and one that names another
server or header loses the token. Deleting the widget erases the file before its slot is reused.
Any change to a connection starts a new scheduler job, so cached and in-flight replies are dropped.
Disconnecting also clears `ctx.state`. A session ends at its expiry or when the server refuses it.
Its token is erased, but the file stays so the card keeps asking for a new sign-in after a restart.

`src/widgets/scheduler/replies.rs` keeps up to 48 replies or 1 MiB per widget by what was requested,
not by name, in memory only. A pass plans, fetches and plans again while new JSON arrives, up to
three times. It stops at the first unreachable request and after 15 seconds, so one server cannot
hold the four shared workers. The token counts as refused if a request that worked before gets HTTP
401 (or a reply listed in `expired`), or if nothing on the card is current. Without a single JSON
reply, Luma shows its own card with the reason: no connection, the HTTP status or the text the script
names in `message`. That text is cut to 80 plain characters and never repeats a typed password.

#### Live connections

`widget-runtime/src/live.rs` parses `live` and runs one `luma-live` thread per card on visible Home.
`live/stream.rs` connects with the address rules of `CheckedResolver` and the same certificate roots,
`live/websocket.rs` and `live/mqtt.rs` hold the two protocols as incremental decoders without I/O.
The thread wakes every 100 ms to look for something to send or a reason to stop, pings every 30
seconds and gives up after 75 seconds of silence. A greeting has 10 seconds. At most 64 messages or
256 KiB wait for the card. Beyond that the thread stops reading, so the server has to wait.

`src/widgets/scheduler/live.rs` opens the connection from a worker once the script's plan asks for it,
closes it when Home is hidden, and retries after 5 seconds, doubling to 5 minutes. A refused login
waits 5 minutes at once. New messages make the card due at most every 400 ms. One worker pass folds them
into `ctx.live`, plans requests and renders. Such a pass does not lock the card's rows, so it
cannot swallow a press.

An MQTT password has to be kept, unlike a sign-in's. `connections.rs` stores it as the token next to
`username`, and a broker that refuses it does not erase it: Home Assistant's broker also refuses
logins while Home Assistant restarts. Subscriptions use QoS 0, actions QoS 1. There is no TLS for
MQTT, because brokers on a private address cannot have a publicly trusted certificate.

The protocols were checked by hand against Home Assistant 2026.12.4 and Mosquitto 2.1.4. Tests use
loopback servers and never contact either.

`src/connections/web.rs` offers the same steps to paired devices through `POST /api/connection`. Each
request names the widget by revision, so an open page cannot act on a script that replaced it. A
reply holds the state, the server, field labels and account names, never a typed or saved value.
The page and the TV share one form. While the TV shows its own, a page gets `Busy`. A page's form is
dropped after five minutes without a request or when the script changes. **Allow changed script** is
the TV-only exception to the paired settings rule. With it, a paired device could hand a saved token
to a script of its own. The page can only enter the details again.

The TV's Connection screen is hidden from live previews and refuses paired remote input. Scripted captures and desktop demo runs keep connections in
memory, never submit a sign-in and never read or write these files.

### Calendar history and SOLARMAN Smart

Run `pnpm dev:solar` after `pnpm assets` for an interactive native preview with
isolated preferences. `--width=2`, `--width=3` (default) and `--width=4` select the
footprint. `pnpm dev:solar --capture` uses a fixed date and saves the month, year
and inspection views in `.build/solar-*.png`. Add `--curve` to preview the smooth
curve instead of bars and save to `.build/solar-curve-*.png`. These are not hardware captures.
The preview reads the script's manifest through the widget runtime's `inspect` example,
so its price, currency, style and color controls match a paired install.
The optional unit price is applied once to each unrounded period total, not to individual
bars. It does not affect wattage or the chart scale.

The [Solarman widget](WIDGETS.md#solar-production-with-solarman-smart) is an example in the paired
editor, not in the TV's catalog, and an ordinary [connection](#widget-connections) without native code.
It describes the sign-in, plant list and requests of the [international Smart API](https://doc.solarmanpv.com/en/Documentation%20and%20Quick%20Guide),
not a device serial or the single-inverter bridge: [authentication](https://doc.solarmanpv.com/en/Account%20Interface/2.1Obtain%20Token),
[station list](https://doc.solarmanpv.com/en/Power%20Station%20Interface/4.4Obtain%20Power%20Station%20List%20Under%20Account),
[generation](https://doc.solarmanpv.com/en/Power%20Station%20Interface/4.3Obtain%20Power%20Station%20Historical%20Data)
and [plant power](https://doc.solarmanpv.com/en/Power%20Station%20Interface/4.5Obtain%20Power%20Station%20Real-Time%20Data).
The script has no made-up readings. `pnpm dev:solar`, its captures and the chart tests wrap it in
`tools/solar-sample.lua`, which Luma never bundles, and never contact SOLARMAN.

With Solarman enabled on visible Home, the first pass requests this year's months (`timeType=3`), this
month's days (`timeType=2`, at most 30 days per request) and plant power. The five-minute poll repeats
power and the page with today. The current year is read again once a day, and complete daily readings
overtake its total for this month sooner. Browsing to another period requests its year and days. Only
the current and two previous calendar years are shown. The token is sent as lowercase `bearer`, as the
API documents. `widget-runtime/tests/solar_history.rs` checks the requests and chart, and the login
tests check the exchange, both without a network. W/kWh, TV-local calendar boundaries, partial days
and TV keyboard behavior still need verification with a real authorized plant.

Test builds of 3.29 had a native `solarman` provider. Unmodified Solar widgets from those builds are
converted on load, become Solarman and need a new sign-in. Edited copies keep their code and report an
unknown provider.
An unknown provider name never prevents other preferences from loading.

`widget-runtime/src/history.rs` validates `ui.history` on a worker. `src/state/history.rs`
keeps a calendar cursor per installed card, separate from the Lua VM and persisted
preferences. `src/view/widget_layout/history.rs` shares the same scale and fixed hit
regions between bars and curves. Missing dates split the plot into separate runs.
`src/renderer/curve.rs` draws each run and standalone `ui.curveChart` series as
bounded cubic segments with a shaded fill. The companion shows a static preview. On hardware, verify focus and hit positions for
both remote and pointer, including Up/Back and opening a month in year view.

### Market price widgets

`crypto` and `stocks` preferences hold `enabled`, `symbol`, `currency`, and `position`.
Both default off and occupy 1×1 cells. The existing add/configure/move/remove workflow
supports them, and Reset restores the original Greeting/Weather membership without
discarding configured symbols. Crypto quote currency is selectable; Stocks uses the
provider's listing currency, preserving minor-unit currency codes such as `GBp`.
Stocks also accepts Yahoo Finance index symbols such as `^GSPC` (S&P 500).
Symbol fields show the live draft while the TV keyboard is open.
Stock settings normalize known aliases (`BRK.A`, `BRK.B`, and `SXXP`) on load and edit.
Other listings retain their exchange suffixes.

The TV and paired page submit a name or symbol to a separate Yahoo Finance search worker.
The paired page posts `{"query":"Berkshire"}` to `/api/stocks` and saves a selection through
`/api/widgets`. The worker accepts up to 40 characters and requests the fixed
`/v1/finance/search` endpoint with the same network limits as quotes. The eight-second
deadline includes queue time. It returns up to six unique equity, ETF, or index listings
with validated symbols. A new search or leaving the editor discards old results. A request
already sent to Yahoo Finance can finish. Search text stays out of preferences.

Additional instances persist in `extra_crypto`, `extra_stocks`, and `extra_weather`,
with stable per-type indices and independent settings, positions and request generations.
Legacy primary preferences remain compatible. Weather instances have separate workers and
cache files; market instances share one bounded worker. Reset disables extra instances
without discarding their configuration. Placement and resizing account for every instance.
Move mode uses the same preview geometry as browsing, with non-interactive instructions above:
arrows to move, OK to confirm and a backspace icon for Back to cancel.
Unconfigured prices show “Not set” and “Configure in Settings”; market settings use a compact
provider info card instead of an unstructured description block.

`src/markets.rs` owns a bounded HTTP worker and per-widget request generations. Prices
come from Coinbase's unauthenticated spot-price endpoint and Yahoo Finance's unofficial
public chart endpoint. No API credentials are used. Requests use fixed HTTPS origins,
no proxy or redirects, an eight-second deadline, and a 64 KiB reply limit. Symbols are
strictly validated before URL construction, and quote identity, units, finite positive
prices, and timestamps are validated before rendering. Crypto fetches the previous UTC
day's historic spot price within the same eight-second job budget for daily comparison.
Stocks use `chartPreviousClose` with `previousClose` as a fallback. Invalid/missing
baselines never produce fabricated zero changes. Direction arrows and signed percentages
use green/red, with rounded zeroes remaining neutral.
Refresh is five minutes while Home is visible. Relative ages use the original quote time
and advance through minutes, hours and days, rather than resetting when stock data refreshes.
Failed refreshes show the last in-memory quote with its age and
an explicit warning. There is no persistent price cache or trading capability.

Scripts, fixed-time captures, and frame-limited previews disable public market requests.
`--market-test-server http://127.0.0.1:PORT` enables loopback-only mock requests on desktop
and is rejected on TV. `xvfb-run -a pnpm test:markets` checks both widgets, editing,
currency, persistence, delayed timestamps, failures, bounded replies and redirect refusal.
CI runs this as its own isolated smoke suite. Tests never call public market feeds.

`greeting_name` is a locally saved, trimmed, control-free name limited to 40 characters.
Greeting settings reuse the native/desktop keyboard paths and commit typed replacements on
Done, Back, keyboard dismissal or a system Home return. An empty edit preserves the old name;
Clear name explicitly removes it. Existing saved names are restored. From midnight until 5 a.m. the widget
says “Welcome back.” or “Welcome back, Ana.” in the selected language.

`weather_small` defaults to false. When enabled, Weather uses a true 1×1 footprint
for rendering, placement, collision checks and sanitization. The size toggle preserves
the city, unit, cache and saved large-widget style. Expanding relocates Weather only
when its current anchor cannot fit the 2×2 footprint.
Weather's widget popup also exposes Size with the current dimensions. Resizing keeps
the popup attached to the saved anchor, including when shrinking from a non-anchor
cell or relocating an expanded widget at a grid edge. Greeting has no size action.

Older preference files may contain `recent_apps_behavior`. Luma ignores this field
and omits it on save. The mapper owns the switcher shortcut.

### Startup profiling

See [startup measurements](docs/startup.md) for the Liquid Glass startup regression and
the benchmark procedure. `xvfb-run -a pnpm benchmark:startup` builds a release desktop
binary and alternates five process starts with runtime-filtered and precomputed glass.
It records `.build/startup-benchmark.json`, without contacting TV or public HTTP services.
Use `LUMA_STARTUP_RUNS=10` to change the sample count. These are process starts with warm
filesystem/driver caches, not TV cold-boot measurements.

`--diagnostics PATH` includes `startup.stages_ms` and `startup.first_frame`, separate from
steady-state frame pacing. The glass counters distinguish prepared atlas loads from legacy
runtime filtering. TV startup logs also report this breakdown after the first presentation.
Inventory completion and the first successfully populated frame are timed separately, so a
quick loading frame cannot conceal slow TV inventory responses.
`LUMA_GLASS_PRECOMPUTED=0` forces the original filtering path for diagnostic comparison.

`pnpm assets` prepares lossless `wallpapers/*.glass.png` atlases from the final 1080p JPEGs,
including unshaded variants. The host and legacy renderer share the exact Rust resize/blur
implementation. New uploads prepare both atlases on the wallpaper worker before publishing
the immutable directory. Older uploads or missing/corrupt atlases fall back to the original
renderer. Shader sampling, glass appearance, GPU cache budgets and lazy text are unchanged.
`xvfb-run -a pnpm test:startup` verifies desktop GL/GLES framebuffer equality and fallback.

Before SDL starts, Luma composes the first scene once and decodes its images (wallpaper, glass
atlas, surfaces) on up to three `luma-preload` workers while SDL, the window and the shaders
start. The renderer takes a decoded image, waits only for an image still decoding, and decodes
anything else itself; images the first frames did not use are dropped after the first populated
frame. On webOS, linked shader programs are kept in `shader-cache` beside preferences, keyed by
the GL vendor, renderer and version strings and the shader sources, and loaded with
`glProgramBinary`. A mismatch or failed load compiles from source and replaces the file; deleting
the folder is always safe. On an LG 49UN71006LB (webOS 5.6.2), both together moved the first
frame from ~1370 ms to ~800 ms after launch: renderer creation fell from ~245 ms to ~4 ms.

The first inventory queues the dock's surfaces on the same workers. Decoded images of 512×512
pixels or more (wallpapers, glass atlases) are kept in `image-cache` beside preferences as raw
RGBA, keyed by path, file size and modification time, at most four files. On the same TV this
moved a cold boot's first frame from ~1060 ms to ~910 ms.

### Documentation screenshots

`pnpm screenshots` generates `docs/home.png`, `docs/apps.png`, `docs/settings.png` and
`docs/inputs.png`, plus `docs/clock-menu.png`, `docs/manage-apps.png`, `docs/app-actions.png`,
`docs/weather-setup.png` and `docs/update-card.png`,
linked by the README or PR.
It builds the desktop executable without the TV feature, uses isolated temporary preferences,
sample inventory, cached sample weather and a fixed date/time, and captures actual 1920×1080
OpenGL framebuffers. The weather origin is loopback-only, so no real weather APIs are contacted.
The update-card preview uses simulated version `99.0.0`, without a network request or installation.
It does not execute the test suites. A desktop display is required; on headless Linux use
`xvfb-run -a pnpm screenshots`. These images document the native design, not TV hardware behavior.
`docs/home.png` was regenerated with offscreen SDL for the restored original Home/Apps drawer flow
and shows the resting Home dashboard with widgets and the bottom Favourites rail. The Jellyfin rows
above the original app grid live in Page::Apps.

### Input

General → UI sounds stores `ui_sounds` (default `false`, also for existing preferences).
The SDL queue opens lazily on the first audible interaction, plays short original synthesized
navigation/select/back cues at a fixed quiet level, and closes when disabled or the window loses
focus/visibility. Navigation repeats are rate-limited and queued audio cannot accumulate.
Unchanged navigation, worker responses, redraws, and scripted captures stay silent. Audio errors
are logged once per enabled session and never prevent navigation; toggling off/on retries.
No sound recordings or extra audio libraries are packaged. TV routing/volume and behavior alongside
other apps need manual hardware verification. A desktop-only backend check is available with
`SDL_AUDIODRIVER=dummy cargo test --locked --bin luma dummy_audio_ -- --ignored --test-threads=1`.
The unavailable-backend check runs with
`SDL_AUDIODRIVER=luma-unavailable cargo test --locked --bin luma unavailable_audio_ -- --ignored --test-threads=1`.

Weather → Widget style persists `weather_style` (`standard`, `compact`, or `one_line`, the default).
Unset weather positions default to column 0, row 1 below Greeting. Saved styles and positions
remain unchanged. Home and Settings use the same native layout and painting functions.
The picker shows all three designs with offline sample weather, using the saved
temperature unit and location visibility. Browsing does not change preferences or fetch a forecast. OK/click
saves a style and returns to Weather, while Back/Left cancels without changing the style.
The Show icon toggle reclaims the icon column when off. Compact uses two lines, with a small icon,
condition and optional location on the second. All styles and sizes use one “City · Condition”
detail line when a reading is available, without a separate city heading. With location names
hidden the line contains only the condition. Cached-reading warnings and setup/error states
remain visible. `xvfb-run -a pnpm screenshots --weather-styles` captures all designs and
the settings preview using the native renderer and loopback-only cached sample weather.

General → App sorting stores `app_sorting` (`alphabetical`, the default, or `usage`).
`app_launch_counts` maps app IDs to saturating launch counts, saved after successful TV
launch responses, including Recent apps. Failed launches, desktop simulations, inputs,
and webhook shortcuts do not count. Counting continues in Alphabetically mode. Non-favorites sort
by descending count in usage mode, then case-insensitive title and app ID. Favorites
retain their manual order. The same order fills empty dock slots and the app drawer.
`xvfb-run -a pnpm screenshots --sorting` captures the sorting settings, both app orders,
and the generic disc input icon from the native desktop renderer using seeded local counts.

Home uses a 6×4 widget placement grid in logical 1920×1080 space at the top of the resting
dashboard: fixed header → existing widgets → bottom-docked Favourites glass rail with the
decorative tvOS descriptor-driven content-row peek underneath (Minimal has no peek): the top
24px slice of cards with cached home-art paths in the first enabled non-empty row slot using that
provider-neutral descriptor's geometry; empty/error-only leading rows are skipped to the first
non-empty row. Cards with a cached path draw a quiet per-item procedural base (no placeholder
title or badge) before overlaying the image once decoded. If that row has no cached home-art
path, the existing app-grid peek remains and later non-empty rows are not searched; when art
arrives the content peek swaps quietly. The rail follows
`dock_y`/`dock_viewport_for` for the selected `AppDrawerStyle`, keeps 24px inner padding and stays
clear of widgets. Compact/setup weather highlights only its icon, action label and caption with
~11px padding instead of the whole cell. Down (or wheel down at the rail's end) opens `Page::Apps`
with the original `drawer_visibility` animation: fixed header, pinned Favourites dock near the
top, enabled non-empty Jellyfin rows first, then the original six-column Apps grid, all scrolling
inside `apps_viewport` and clipping under the pinned dock. Back returns to the resting Home
dashboard via the reset Home view (`home_scroll = 0`, first visible app focused).
Greeting combines weekday/date and greeting in 4 columns × 1 row; Weather spans 2 columns × 2 rows.
Greeting uses 90.4px text with 1.05 leading and an 18.4px date in a 32.8px band,
keeping both lines inside the 128px-tall row; long translations fit to the available width.
Their anchors persist as `greeting_position` and `weather_position` (`column`, `row`, zero-based).
Defaults are Greeting (0,0), Weather (4,0). The separate-Date draft's untouched defaults migrate
to this arrangement only when a legacy `date_position` field is present; it is omitted on save.
Custom Greeting/Weather anchors are preserved, including new layouts matching that old arrangement.
Sanitization repairs out-of-bounds anchors and overlaps deterministically.
Settings → Widgets opens the scaled Home grid by default. Each occupied cell opens an app-style
Configure/Move/Remove popup. A fixed, right-aligned toolbar above the preview contains Reset to defaults on the
left and Add widget on the right, using the Backgrounds pill style. Empty cells also open the
Add catalog directly; it excludes installed widgets. Reset restores the default membership and
positions, preserving date/weather configuration and the app dock; an already-default reset does not save.
The preview shows only widget placements over the wallpaper, without a gray dock placeholder.
Shortcuts uses a fixed pill at the top left of the preview toolbar. Inputs is a separate sidebar section directly
below Apps, not a widget. Its list and individual input/icon settings retain focus on return.
The input icon picker includes Steam. Automatic detection recognizes the word Steam in labels such
as Steam Deck, Steam Link and Steam Machine, ahead of generic computer/streaming-device fallbacks.
Move and Add open a placement preview; arrows browse
all twenty-four anchors, OK/click saves a valid placement, and Back cancels without changing preferences.
Invalid positions are red and cannot be committed. Removing a widget frees its cells while keeping
its settings. Adding is atomic: browsing/cancelling placement does not install or save a widget.
The legacy `show_greeting` and `show_weather` fields now store whether each widget is installed;
old hidden widgets start removed. Configuration menus have no widget visibility or position rows.
`show_date` optionally hides the combined Greeting's date line. Removed Weather only requests forecasts
when Weather Forecast or an enabled Lua widget still subscribes to that location.
Greeting settings contain the date toggle, format picker, Name and Clear name actions,
with no separate Date widget or position.
The date uses 18.4px/600/+0.12 tracking at 72% opacity; Greeting uses
90.4px/500/−0.065 tracking and 1.05 leading, fitting shorter for long translations.
The 32.8px date band keeps both lines inside one grid row.
Weather content is top-aligned within its 2×2 footprint in every style.
Names personalize every time-of-day greeting and remain saved when the widget is removed.
All three weather styles reflow inside the same fixed footprint. `pnpm screenshots --widgets`
captures the default arrangement, an alternate arrangement, the grid manager, actions and Add catalog.

| Input                     | Action                                                                       |
| ------------------------- | ---------------------------------------------------------------------------- |
| Arrows                    | Move focus. Down from favorites opens the drawer, Up reaches corner controls |
| OK / Enter                | Activate on release                                                          |
| Hold OK for 600 ms        | Open app options, including Move for saved favorites                         |
| OK or Back in move mode   | Finish reordering without launching                                          |
| Escape / Back / Backspace | Parent navigation or overlay dismissal                                       |
| F8 (desktop)              | Preview the app switcher                                                     |
| Menu / M / right-click    | App or background options side popup                                         |
| Pointer / wheel           | Hover, click, hold and scrolling                                             |
| F5                        | Refresh inventory                                                            |

Backspace deletes while editing. Native Back uses SDL's webOS-specific keycode. Back dismisses
the keyboard first; Weather Location then returns to its parent Location row, HDMI choices to
that HDMI row, and the Background gallery to Background in the sidebar. Back from the sidebar
returns directly Home; there is no Home header button. **System** in the sidebar groups **Refresh apps & inputs**
and the vector power-icon **Quit app** action separately from General preferences.
**Reset icon cache** clears persisted and decoded app icons, then reloads artwork on its
worker without changing preferences. An active icon read finishes before disk entries are
removed, so it cannot restore stale artwork after the reset.
Home, the app drawer, Inputs and Recent apps launch directly on OK/click. **Settings → Apps** uses
a three-column artwork gallery like Backgrounds, including hidden apps, and opens the action popup with **Open**, favorite, hide/show and
**Delete app** actions. On Home, hold OK on a favorite to open its options. Select **Move**
and press Left or Right to reorder it, then press OK or Back to finish.
Background cards open the same side popup with **Use background** first and **Delete background**
only for inactive backgrounds. Deletion requires confirmation with **Cancel** focused by default.
Uploaded images are deleted on the wallpaper worker; bundled assets remain in the package, with
their gallery removal persisted in preferences. The active background is protected in both the
UI and deletion worker. Back restores the gallery card by identity even after catalog changes.
LG's Settings and More buttons retain their system menus, with no custom key interception.
Deletion opens a separate confirmation with **Cancel** focused by default. Cancel or Back returns
to the side popup. Once deletion is sent, dismissal does not cancel the platform operation.
The popup has action icons on the far right, without a title, close button or embedded shortcut hints. The
confirmation has no heading and identifies the app in its warning text.
Luma (including former app IDs and the Home identity), Homebrew Channel, test-preview cards and
all apps in the `com.webos.*`, `com.palm.*` and `com.lge.*` namespaces cannot be deleted. This
conservative vendor protection includes Live TV, Web Browser, Settings and potentially removable
LG apps, rather than relying on firmware to reject unsafe removals. The worker calls
`org.webosbrew.hbchannel.service/exec` once to run the packaged native Rust
`luma-helper uninstall-app` command. It sends one `com.webos.appInstallService/remove` subscription with
`{"id":"APP_ID","subscribe":true}` and waits for status 31, not the initial acceptance reply.
The normal endpoint was manually verified removing Content Store DAZN on webOS 26, whereas
Homebrew's `uninstall` endpoint (`dev/remove`) returned `FAILED_REMOVE` for that app. The helper
rechecks protected IDs, bounds output to 64 KiB/64 replies, terminates luna-send after completion
or a 15-second deadline and has a separate 20-second native transport budget. Luma refreshes inventory after
success. After a failed or timed-out request the worker makes up to three bounded, read-only
inventory checks. An app absent from a complete inventory confirms removal even if its completion
reply was lost. Otherwise the error closes the popup and refreshes inventory without deleting
preferences. Uninstall mutations are never automatically retried. Desktop deletion changes only
in-memory sample inventory. Verify app opening, real deletion, denial and focus restoration
manually on a TV, including Home-takeover mode.
The **Clock** subpage contains **Clock format** (Auto, 12-hour or 24-hour; explicit choices
use `clock_hour_24`, omitted for Auto) and **Time format** (`HH:MM` or `HH:MM:SS`, defaulting to
`HH:MM`). While `clock_hour_24` is unset, Luma follows the TV's runtime format (`localeInfo.clock`,
else the region of `localeInfo.locales.FMT` or `UI`, else 12-hour for English and 24-hour for other
languages) without writing the TV default into preferences. The paired page uses the same
three choices (`hour_24`: null, false or true) and only changes the override through
`/api/settings?change=hour_24`. On webOS a dedicated worker reads
`/var/luna/preferences/localeInfo` (bounded to 64 KiB) at startup, on foreground return and
when switching back to Auto. If the file yields no format, the worker tries `getSystemSettings`
and then Homebrew if necessary. Only the initial clock text waits for a result, for up to
two seconds. Legacy `hour_24` is read-only
for migration and never written back: `true` migrates to `clock_hour_24: true`, while `false`
migrates to unset because earlier versions always wrote `"hour_24": false` as the default (a user
who deliberately chose 12-hour on a 24-hour-region TV before this version must choose 12-hour once
more). Choosing a format returns to its row in Clock, and Back from Clock restores its General row.
With seconds shown, the header clock redraws once per second instead of once per minute. Existing
saved seconds preferences are retained.
App cards on Home, in the drawer, and in Settings → Apps are artwork-only, with no name captions
or App names setting. Legacy `show_names`, `show_home_names`, and `show_app_names` preferences
are ignored and are not written back. App titles remain available in the management popup.
**Settings → Widgets** opens the placement manager. Select Weather and choose Configure for its
settings. **Settings → Inputs** is directly below Apps
in the sidebar. Weather location and temperature choices return to Weather; Back from a widget
returns to its grid cell. Input visibility/naming choices return to the Inputs list, then its sidebar entry.
Existing greeting, weather, shortcut and input preferences are unchanged. Scrollable Settings lists
reserve 64 logical pixels below their last item for both remote focus and wheel scrolling,
with a tighter 48-pixel spacing for Languages and Backgrounds.
The weekday/date is part of the combined Greeting, not a standalone widget. Weather uses its
own fixed footprint with a condition icon, temperature, condition and optional location.
Standard, Compact and One line are independent of Icon style. Show icon uses the same rounded
On/Off settings row as Show location name. It hides artwork and closes its gap in every layout
and size without changing the selected icon set.
Legacy No icon layouts and icon choices migrate to Show icon off with Kuankuan selected.
The One line style places the icon, temperature and “City · Condition” side by side in both
sizes, with uniform 26-pixel text and a 32-pixel icon matching Compact's bottom line
(18-pixel text and a 24-pixel icon when small). Long labels fit with a shared text size.
Saved-reading warnings stay below the row.
One line occupies a 2×1 grid footprint (1×1 in small size). Switching back to a taller
style relocates the widget if necessary, or keeps the previous style if no space is available.
Kuankuan is the default icon style. Weather → Widget style → Icon style offers Kuankuan first,
followed by Breezy, Lucide and Kickstand, with offline condition samples in 200-pixel picker rows
matching the layout previews, with centered 64-pixel icons. Both weather pickers use 20-pixel preview insets with 28-pixel
inner corner radii to match the rows' 48-pixel outer corners. Selected previews have 28-pixel white
checkmarks on subtle circular badges, with 24-pixel top/right padding inside the preview.
Sidebar breadcrumbs show at most the last three levels, retaining the current page and its closest parents. `weather_icons` stores the primary
choice; additional instances use `icons`. Lucide, Kickstand and Kuankuan compile to vector meshes;
Breezy retains its original PNGs. No icons are fetched at runtime. Sources, licenses, adaptations
and mappings are documented in `assets/weather/README.md`; Kuankuan's preferred editable `.ai`
sources remain in the public repository, linked from the packaged notices alongside the SVGs.
`pnpm assets:weather` optionally restores pinned original files.
Weather → Widget style → Show location name defaults on. Both appearance controls sit above the
layout previews in Widget style, not on the Weather configuration page. Returning from the icon
picker restores its row in Widget style. Turning off the location name hides the city in every style and size,
including loading and error states, without changing the forecast location or cache. The primary
widget persists `weather_show_location`; additional instances persist their own `show_location`.
Style previews follow the active widget's setting. Location settings still show the selected city.

System → Attributions opens `assets/attributions.txt` as a read-only text field. Up/Down scrolls
with the remote, the mouse wheel scrolls only over the field, and Back/Left returns to the System
button. The viewport and scrollbar stay fixed while text scrolls, with drawing and pointer hits
clipped to the field. The body includes author credits, source URLs and references to full license
texts in the package; legal notices retain their original English text. No keyboard, network request
or preference save is involved. `ATTRIBUTIONS.txt` also ships beside `ASSETS.md` in the package.
`xvfb-run -a pnpm screenshots --weather-icons` refreshes every weather documentation image:
all Home variants, setup, layout and icon pickers, public/private/no-icon previews, and Attributions.
Both weather capture modes share configuration so removed layouts cannot persist in older previews.
Disabled weather
is hidden. Enabled weather without a location uses the same large 144px artwork and a prominent setup action.
Settings lists render behind fixed controls. The drawer grid is clipped below its fixed dock so
offscreen cards cannot capture pointer events there. Input name removal uses **Clear name**.
Choice checkmarks identify saved values, while the bright row fill identifies only the current focus.
Input connection dots are amber when a connected cable explicitly reports no signal, green for
other connected inputs, and gray for disconnected or unknown cable states. An unknown signal
report alone does not imply no signal, and signal reports never override cable-based visibility.

EIM-reported AV sources (`com.webos.app.externalinput.av1`, `av2`, etc.) appear alongside
HDMI inputs, with the same custom names, icon picker and Auto/On/Off visibility controls.
Only sources returned by the TV are listed, not synthetic AV ports. Auto uses the reported
`connected` state for AV, without interpreting HDMI-only cable/signal fields. If the TV
does not report AV connection status, select **On** in Settings → Inputs to show the port.
AV switching launches the reported app ID through the existing native launch path.
Verify discovery and switching on an AV-equipped TV before claiming hardware compatibility.

Input icon picker: **Settings → Inputs → select input → Icon** opens a
native picker for bundled input SVG icons. Its choices are **Automatic** (default label detection),
**HDMI**, **USB**, **Apple TV**, **Computer**, **Console**, **PlayStation**, **NVIDIA Shield**,
**Streaming device**, **Nintendo Switch**, **Nintendo Switch 2**, **Sony**, **DVD**, **Blu-ray**,
**Disk**, and **Xbox**. Sony, DVD, Blu-ray, and Disk use sourced trademark artwork (Disk uses
the Compact Disc wordmark), with provenance in `assets/licenses/input-trademarks.md`.
Sony and media-player names are detected automatically; more specific
PlayStation or DVD/Blu-ray names take precedence over Sony. An explicit choice
is persisted per input across restarts; choosing **Automatic** clears only that input's
icon override and restores label-based detection. Existing inputs without an override continue
using Automatic. This is a backward-compatible feature and does not change input names or visibility.

Home favorites form one horizontal glass dock. General → App Drawer groups Style, Sorting,
and Show app names. Style selects `tvos` (default) or
`minimal`, persisted as `app_drawer_style`. tvOS leaves 57.6 logical pixels below the glass and shows
a clipped, non-interactive 24-logical-pixel peek of the first enabled content row slot's cards
using the shared provider-neutral row descriptors/geometry: empty/error-only leading rows are
skipped to the first non-empty row, and only its cards with cached home-art paths draw (quiet
per-item procedural base with no title or badge while decoding). If that row has no cached path,
the existing app-grid peek remains without searching later non-empty rows; when art becomes ready
the content peek swaps quietly. Opening transition offsets anchor to the first non-empty row's cards
including skipped leading error rows, so the peek stays continuous at progress 0 and settles
normally. Minimal lowers the dock to leave 48 logical pixels below its glass at the 1920×1080
layout size, without the peek. Both styles share the same open drawer position and navigation.
Left/Right follows saved order, including reorder mode, and reveals complete cards. Up reaches
Inputs or the clock/settings control.
Up from the drawer’s first app row dismisses the drawer immediately while preserving the
corresponding dock app as the selected Home favorite. Up within later grid rows stays in the drawer.
Down lifts the dock to the top and reveals a six-column app grid beneath it. Favorites stay in the
dock instead of appearing twice in the grid. Enabled, non-empty Jellyfin rows (Continue Watching,
Next Up, Recently Added) appear before the app grid and scroll with it inside `apps_viewport`,
clipping under the pinned dock; there is no floating Discover pill or unconfigured Discovery
screen. Jellyfin setup and Home row toggles live in Settings → Content → Jellyfin, which appears in
the sidebar after Inputs. Opening the drawer expands the content row from its peek position to its
normal settled layout without a backdrop, focus or modal side effect. Down from the Home dock or
vertical wheel when an overflowing rail does not consume it opens `Page::Apps` with the original
`drawer_visibility` animation, pinning the dock near the top (`dock_y`) and focusing the first
enabled Jellyfin row card (or its Retry action for an empty error row) when rows exist, else the
first drawer app (or first dock app when all visible apps are favorites). There is no custom
expanded/collapsed Home dashboard or separate inline app grid/header/action. Up from the first Apps
grid row moves to the last Jellyfin row nearest column; Up from the first row returns Home to the
corresponding dock app; Down after the last row enters the first Apps grid row. Back closes the
drawer and returns Home through the reset Home view (`home_scroll = 0`, first visible app focused);
closing item details keeps the Apps drawer open and returns focus to the selected card (or the
nearest visible target if removed). Row focus reveal and wheel use the Apps viewport; reveal
includes the 42px row header above focused row cards/Retry so it clears the pinned dock; the pinned
dock blocks pointer hits to scrolled content behind its glass/padding; wheel scrolling refreshes
pointer hover/focus/backdrop preview at the last pointer position; pointer hover/click never alters
row anchors or scroll; per-row horizontal anchors (`home_row_starts`/`home_row_focus`) and the
art-only partial next-card peek are retained.
The Home dock follows saved pinned order, with no Apps button or Move apps label above it.
With one to five visible cards, the glass fits the cards with 24 logical pixels of padding on each
side and stays centered on Home and in the open drawer. Six or more cards use the full-width dock.
Unused slots (up to six cards) backfill with visible apps in alphabetical order without changing
favorites. These backfilled apps are excluded from the drawer to avoid duplicates and cannot be
reordered. In Settings → Apps, a visible favorite's action popup includes **Move**, which opens
the Home dock in reorder mode; Left/Right changes saved favorite order and OK/Back finishes.
The dock itself is decorative, not a focus/click target. Down opens the drawer; Back closes it.
Its glass is drawn without the narrower content clip, while scrolling app cards retain their own clipping.
The drawer leaves 24 logical pixels between the glass dock and its first card row, matching
the 24px bottom padding when the list is scrolled to its end.
When scrolled, grid cards continue behind the floating dock and clip at the pinned cards' top edge.
Remote focus still reveals grid cards below the dock, keeping the selected card unobscured.
Back closes the drawer and resets focus and horizontal scroll to the first favorite. Wheel movement
over either favorites dock scrolls horizontally. Pointer hover/down never initiates reveal scrolling.
Grid Up/Down follows six-column indices, including offscreen rows, with the first row leading to
the pinned dock (or corner controls if it is empty). Up from the pinned row closes the drawer and
focuses the inputs or clock.

Each row remembers its last focused card; empty/disabled rows are omitted without dead headers.
Connected Jellyfin rows load real library metadata/artwork off the SDL thread with bounded
paging and cache; Home cards prefer 16:9 Jellyfin Thumb, then Backdrop, then Primary poster only
when no landscape art exists/loads (grouped season cards source Thumb from the resolved
newest-episode/parent owner and Backdrop from the resolved series/parent backdrop owner; details
keep Backdrop then Primary poster, and persisted `ImageTags`/`BackdropImageTags`/inherited
`ParentBackdrop*`/`ParentThumb*` hints suppress unconditional requests across cache reloads).
Row errors show a compact inline **Try again** action and hidden/disabled/empty rows are omitted.
Highlighting/hovering a focused Jellyfin row card in Page::Apps can show its Backdrop as the
full-screen background with a restrained readability scrim; resting Home and other pages never
preview it, and losing row focus/page/overlay returns wallpaper. Background changes (appear,
card A->B, leave/return wallpaper) crossfade background and scrim over ~350 ms once the renderer
reports the desired image and its glass atlas ready, retarget mid-fade without snapping, and keep
the committed layer when decoding fails or is evicted. Reduced motion switches instantly and
stops scheduling frames. Selecting a Jellyfin card opens a full-screen backdrop detail and
playback-app chooser: an installed preferred playback app launches directly regardless of
handoff, and a sole Item-handoff app also launches directly; otherwise details/chooser shows,
with the saved default focused when installed. Choosing any app launches it immediately and
saves it as the default; there is no app-only confirmation, and zero compatible apps shows the
no-compatible panel with no launch. Chooser rows retain their handoff explanation and show
localized **Direct play** (32px chip, 15.5px label, blue with 18px play icon) or **App only**
(32px quiet neutral chip with 18px app-window icon), with a 24px separate Preferred badge
(12.5px label) only on the saved app; names stay ≥18px and subtitles ≥13px without overlap,
and each row stays one focus target. Details use smooth full-width base/top/lower reading
shades (no hard half-screen seam) and an optional adaptive glass underlay followed by an
always-present `#0B1017` alpha-0.66 neutral veil/rim/sheen, solid `#E5EBF0` focused and
`#1C232D` unfocused rows, and a fixed dark/focused-light Close pill. The panel starts at y=212
with 26px padding, a 21.5px/600 header and 80px rows with 10px gaps; 8 compatible apps end at
y≤1020 and focus rings stay inside rows so the gap remains clear. Real launches pass
validated adapter `params` to the platform worker. Playback compatibility always uses real
installed inventory: Litefin is the Item-handoff baseline; installed Moonfin (`org.moonfin.webos`),
Jellyfin-Multiuser (`nl.timsas.jellyfin.multiuser`), Native Jelly (`com.sostk.nativejelly`,
0.13.0 app-only; 0.14 deep link unreleased), OcenFin (`com.ocenfin.app`) and Pelagica
(`app.pelagica.pelagica`) are app-only choices with empty `{}` params. Installed Breezyfin
(`com.breezyfin.app`) is Item handoff only for Movie/Episode/Season items when its manifest declares
top-level JSON number `breezyfinLaunchVersion: 1` (read from listApps or bounded validated
`appinfo.json`/`luma-helper read-app-meta`), the connected session has valid normalized Jellyfin
server/user GUIDs and server URL, and the item reference is a Jellyfin GUID (grouped season cards
use the newest-episode reference); it sends exactly
`{"breezyfinHome":{"version":1,"action":"play","requestId":"<fresh opaque id>","itemId":"<GUID>","serverId":"<GUID>","serverUrl":"<url>","userId":"<GUID>"}}`
with fresh valid `luma-<hex>` request IDs per resolve/launch/retry and no tokens/credentials.
Missing/invalid marker, session metadata, URL, reference, or Photo/Album/Video kinds keep Breezyfin
available as AppOnly with `{}` and never a partial payload. Effective Item handoffs sort first by
app name/id then AppOnly; valid Breezyfin therefore sorts before Litefin for fresh defaults while
saved preferences (including Litefin or Breezyfin) remain honored, and Breezyfin TV launch was included in the Phase 9 pass reported by the user on 2026-12-20. TV Settings → Content → Jellyfin handles real sign-in (bare hosts default to
HTTP port 8096; webOS builds discover Jellyfin via UDP 7359 then local port 8096 scan; loopback test
origin validates only the saved test server): server URL validation, a per-flow plain-HTTP warning
before Quick Connect or password credentials, Quick Connect with waiting/expired/new-code states
and password fallback, masked password entry that is cleared after each attempt, and confirmation
dialogs for sign out and change server that wait for the provider worker to delete credentials and
clear cached content before updating preferences. Credentials stay in `credentials/jellyfin.json`;
preferences store only normalized server metadata (including persisted `jellyfin_server_id` from
connected/restored session events, cleared with account metadata on sign-out/expiry/account changes
and redacted from state dumps), the display account name, playback/Home-row choices and
signed-out/session-expired flags (account/server IDs and transient codes/passwords are redacted from
state dumps; request IDs stay in memory only and paired web never receives account/server IDs,
server URLs, request IDs or secrets). Session expiry keeps playback/row preferences and offers Sign
in again.

Top-left inputs are direct 48px-high, content-sized pills with vertically
centered icons, names and connection dots, respecting Auto/On/Off visibility; no input button/dropdown is needed.
Connection dots appear only while hovering, pressing, or remotely focusing an input. Idle pills
have 14px right padding; the 18px status slot expands/collapses over 160ms with a smooth fade.
Labels keep their fitted size throughout, and reduced motion switches immediately.
Input meshes trim transparent source bounds; per-mark optical widths give wide wordmarks more
room without stretching their aspect ratio. Header pills preserve a 10px icon-to-label gap.
The time-only clock opens two compact 72px-high, right-aligned, floating Control Center-style controls for
Launcher settings (Luma logo) and Device settings (settings icon). Device settings opens LG's native settings UI.
App and Device settings launches are silent on TV; desktop previews show a notice instead of calling TV services.

### Liquid Glass renderer

`Draw::Glass` is a GLES2 rounded-distance-field material inspired by
[OverShifted/LiquidGlass](https://github.com/OverShifted/LiquidGlass). The implementation is original,
not a vendored copy of that shader. It caches sharp and blurred 960×540 wallpaper levels in one
960×1080 atlas, with rounded-box normals, narrow edge lensing, adaptive neutral absorption and
directional hairline highlights. The rim retains more detail than the interior. Surfaces share the backdrop rather than each creating
an FBO or sampling the framebuffer. Text and app artwork are separate, sharp draws. Wallpaper
crossfades blend both glass backdrops. Home backdrop crossfades draw the previous/current full-screen
layers and scrims for ~350 ms (opaque at rest for folding/`last_backdrop`) and participate in
full-screen damage redraws. Wallpaper changes already invalidate the full scene, while ordinary
glass changes participate in damage tracking.

Modal cards (wallpaper upload, shortcut editing, app/background actions, deletion confirmations,
and the keyboard) use opaque gray gradients rather than wallpaper-sampling glass to keep their
content readable. The dock and regular controls retain their glass treatment.
Wallpaper-upload and shortcut-editor panels use the same solid dark gray as the QR quiet zone
and logo plate, avoiding a contrasting square behind the QR code without reducing its contrast.

See [the research notes](docs/liquid-glass-research.md) for sources, visual decisions and limitations.

For bounded GLES2 cost, refraction samples the wallpaper, not other UI controls behind a menu.
Cached backdrop textures and their 960×1080 glass atlases use the existing texture budget and
eviction under `glass:{path}` keys, with stale large textures evicted before smaller card/app
textures so scrolling retains thumbnails. Cached Jellyfin Home backdrops request both the image and its
glass atlas asynchronously on the existing decode worker; the State fade waits for renderer
readiness and details may request the atlas on draw with a brief flat fallback. No synchronous
decode, resize or blur runs on SDL. `LUMA_GLASS=0` disables backdrop sampling for a tinted-surface
fallback, also selected on fragment-mediump-only hardware.
Desktop captures verify rendering, not older TV GPU speed. Manually verify performance, remote
behavior, input switching and native LG settings before release.
`LUMA_GLES=1` requests a desktop GLES context and the GLSL ES 1.00 shader path without enabling TV
services. Smoke coverage renders both this path and the `LUMA_GLASS=0` fallback. Diagnostics report
the glass surface count and whether backdrop sampling was active.

Remote editing uses the system keyboard through SDL-webOS on TV and the custom panel on desktop.
Connected keyboards can type directly while a weather city, name or symbol field is focused.
Hardware editing stays inline: arrows and Home/End move the cursor, Shift selects,
Backspace/Delete remove text, and Ctrl+A selects all. Enter finishes an edit and submits
weather city searches; Tab finishes and moves focus. Up/Down, Back, Home and pointer selection
finish edits using the existing save behavior.

SDL text-event listening is separate from activating LG's on-screen panel. A worker polls
keyboard presence in `/proc/bus/input/devices` every two seconds; connected Bluetooth/USB
keyboards open inline editing through keyboard navigation. Clicking a field explicitly opens
the on-screen keyboard, including while a hardware keyboard is connected.
Virtual TV remotes and media/mouse interfaces do not
count as keyboards. No input devices are opened or grabbed.

Native SDL text commits are the default, preserving Unicode and composition even when commits
arrive in a later event-loop batch. Queue timing cannot establish that a keyboard is key-down-only,
so printable keycodes never synthesize text by default.

Some webOS seats deliver printable key-down events without text commits. For those TVs only,
fully close Luma, set `"keyboard_keycode_text": true` in its existing `preferences.json`, and
restart. This is a saved compatibility option, not a Settings row. It uses mapped keycodes with
case and standard US shifted punctuation instead of native physical-key commits, so it cannot
provide native IME/composition or reliable non-US layouts. Set it back to `false` to restore native
text. The on-screen keyboard still accepts native commits in either mode, and desktop text input
is unchanged. Back and TV system navigation are never interpreted as printable text.

When LG's panel disappears without an explicit completion key, keep the draft and field active
for hardware typing instead of moving focus to Search. Back/Return still complete edits.
Malformed fixed-size SDL text events are discarded before rust-sdl2's UTF-8 conversion.
Tests cover delayed commits, composition, explicit key-down-only mode, panel dismissal,
legacy Back, saved compatibility preferences, keyboard detection and editing. Physical
verification of both text-input modes on affected TVs remains necessary.

HDMI status refreshes every two seconds while the TV's header input pills are visible and
focused. Only inputs are read on the existing platform worker; installed apps, artwork and saved
preferences are not reloaded. At most one input read is queued, errors retain the last valid data
and retry after ten seconds, and an unchanged snapshot does not redraw. Holds, reordering, other overlays,
loading and hidden/unfocused pages pause polling and defer pending snapshots, keeping pointer
targets stationary through release. A later complete inventory supersedes deferred input data.
Pauses preserve the deadline, so repeated short interactions cannot postpone refresh forever.
A native EIM `getAllInputStatus` subscription coalesces change notifications into an immediate
worker refresh. Subscription refusal leaves polling available. The subscription does not query
CEC power or switch inputs. Firmware may still return cached `hdmiSignalExist` values. Verify
PS5 wake/rest transitions while remaining on Home, plus unplug/replug and keyboard dismissal,
on hardware before treating signal freshness or focus restoration as confirmed.
Auto visibility remains cable-based: boolean `hdmiPlugIn` takes priority over `connected`, with
the existing fallback when unavailable or malformed. Optional boolean `hdmiSignalExist` changes
only the detail to **No signal** when a cable is present. A stale positive signal cannot override
an unplugged cable. A powered dongle stays visible in Auto even without signal; On/Off overrides
and older firmware without signal information retain their behavior.

The same worker refresh also reads USB storage using
`com.webos.service.attachedstoragemanager/listDevices` with `{"deviceType":["usb"]}`.
This is a TV-specific API, not an assumption that OSE's PDM schema applies to TVs.
Only USB entries with unambiguous device IDs are included. Bounded SHA-256-derived storage
identities keep names/visibility/icons separate from application and HDMI IDs. Device names
are shown by default, with a USB icon; existing input overrides remain available. Identities
remain stable only while webOS reports the same device ID.
USB service errors are logged and retain the last valid storage snapshot (empty initially),
with a ten-second retry backoff, without failing an otherwise valid HDMI refresh. A successful
empty read removes disconnected storage. The existing interaction deferral/focus restoration
also applies to storage snapshots. F5/System refresh reads storage as part of inventory.

Selecting USB storage first rechecks its presence, then reads the unfiltered installed app list
and opens the first available LG media browser: `com.webos.app.mediadiscovery`,
`com.webos.app.photovideo`, or `com.webos.app.smartshare`. It opens the browser's normal entry
screen, not a verified device-specific deep link; choose the device there. A missing browser,
disconnected device, or denied read/launch uses the existing launch-error notice. Launch is
sent once and never retried automatically. Storage launches do not increment app usage counts.
There is no filesystem browsing, media indexing, formatting, ejecting, or non-storage USB
peripheral support in Luma. No USB devices are fabricated in the desktop inventory.

Discovery references: [TV storage API inventory](https://github.com/ohmybahgosh/WEBOS-LUNA-SEND-ATLAS/blob/main/docs/services/com.webos.service.attachedstoragemanager.md)
and [LG media app identities](https://gist.github.com/aabytt/bddbb1bcf031a050d89a89aeee3a6737).
These establish candidate TV APIs, not hardware verification of this implementation. Manually
check normal-tile and Home-takeover launches with no drive, one/two drives, hot-plug/removal,
renaming/hiding, removal while focused/pressed, service denial, and media-app availability.
Confirm the media browser lets the user select the intended storage on each firmware before
claiming verified USB support.

System text events update app/location queries; Done/Back stops editing and restores focus.

### Recent apps

Configure **Remote → Open App Switcher with** on the TV or paired device.
Fresh mapper installations default to a long Back press. Existing mappings remain intact.
Single Back navigates or dismisses the active overlay. The launcher has no local hold timer.
See the [single-IPK overlay](docs/integrated-switcher.md) for launch parameters and TV checks.
While recent apps load, three fixed-size rounded bars pulse in brightness at the center of the shelf.
Fast reads skip the indicator, and Reduced motion keeps it static. Empty and unavailable histories
retain their localized messages.
The switcher focuses the first recent app. In all three styles,
the front card matches the 270×154.4 px tiles on Home and in the app drawer. Its focus ring
sits 50 px above the bottom edge. The optional clock sits on the right and follows the launcher's
format and seconds preference. Equal side margins keep the app row centered on the screen with or
without the clock. Longer shelves scroll to keep the focused card visible. A transparent gradient
behind the shelf does not sample the app underneath.

In **General → App Switcher** on the TV or paired device, choose **Animation** for recent apps:
tvOS (default), Wings or Cover Flow. **Show time and date** defaults off, so the switcher skips
TV clock-format requests and time-based redraws until enabled. The paired page sends explicit
changes to `switcher_style` (`tvos`, `wings`, `cover_flow`) and `switcher_clock` so older pages
preserve both choices.

| App shelf control        | Action                                                     |
| ------------------------ | ---------------------------------------------------------- |
| Left / Right or wheel    | Browse recent apps                                         |
| OK or pointer click      | Open the selected app                                      |
| Down                     | Open Quick Settings from any card or an empty shelf        |
| Up                       | Remove from history after webOS confirms, ignoring repeats |
| Back                     | Dismiss and restore the previous page and focus            |
| Red/1, Green/2, Yellow/3 | Choose tvOS, Wings or Cover Flow for recents this session  |

On the paired Remote, `POST /api/key` with `{"key":"switcher"}`, `{"key":"quick"}` or
`{"key":"advanced"}` requires connected Full Control. Quick Settings and Advanced Settings
reuse an existing dock. Advanced opens Picture and preserves any edit already in progress.
A panel opened directly by launch parameter, mapper shortcut or paired key is the root for Back.
Leaving that panel dismisses the dock without showing skipped panels. A repeated request that
leaves the current panel in place does not change its Back path.
The launcher rechecks the device, Full Control and screen privacy before using its existing
foreground or warm switcher. This is a local request, not an SSAP button or mapper gesture.
While the dock owns SDL, it consumes authorized D-pad, OK and Back presses and keeps volume
polling and the sleep timer running. A second switcher press does not open another dock. Foreground
previews use the dock scene and support taps. Over another app, the existing display capture rules
apply. A launcher-only request returns to the main loop with its original device grant.

**Down** opens Quick Settings from the shelf. The shelf and clock fade out together.
The vertical input list sits above brightness in the same panel. It honors saved visibility,
custom names and icon overrides. Each port has a connection dot in the Home colors. Up to five
inputs are visible at once; longer lists scroll.

Use **Up**, **Down** or the wheel to move through inputs and into the controls. **OK** or a click
selects an input or applies a choice. On an input, **Left** or **Right** exits Quick Settings
like **Back**. On the brightness row, these keys adjust the level. **Back** or an outside click
closes one layer at a time. When returning to the shelf, the same app stays focused.

From the first input, press **Up** to focus **Advanced**, then **OK** to open it. Clicking
**Advanced** or moving down from **Screen off** opens it directly. Key repeats stop at Picture.
**Information → Open LG Settings** launches LG’s app without parameters.
**Network → Open LG Network Settings** requests `com.palm.app.settings` with
`params.target` set to `network`. LG handles network selection and credentials.
Only recent app launches show “Opening”. Failed actions still show an error.

`src/switcher/advanced.rs` defines the ten sections and their focus and edit states.
Rows have stable bounds, including when data arrives or a control is unavailable. The wheel
moves through the current column or list. A single OK or click toggles a switch in place.
Directional navigation never changes a switch. For sliders and lists, OK opens the editor and
confirms a draft. Back cancels the draft first, then returns from the row to the section list.
From there, Back restores the originating quick control only if you navigated in from Quick Settings.
Quick Settings and Advanced share a fixed bottom edge throughout the resize.
Reduced motion skips the resize. Pointer hits wait for the transition to finish. The idle timeout
is 120 seconds in Advanced Settings and 20 seconds elsewhere. Menu edits the existing switcher
animation, clock and reduced-motion preferences also available on the paired General page.
Cold, warm and foreground sessions merge only these fields on exit. Color-key previews are
still temporary.

Other adjustments are commands for the current TV source, not Luma preferences. The native switcher
keeps privileged settings-service access off the paired HTTP API. The paired Remote retains
its own screen control and session-owned sleep timer. Quick Settings uses the TV's independent
sleep timer, which does not depend on Luma staying open. A worker reads current values
and descriptions for `picture.backlight` (not black level), `picture.pictureMode` and
`sound.soundMode`. Missing, hidden or inactive choices are not writable.

webOS stores `time.sleepTimer` but never acts on it, so only its description is read, for the
presets. The countdown belongs to `com.webos.service.tvReservationAgent`. `timer/sleep/add`
takes `{"sleepTimeMinute":N}`, with `0` to cancel, and `timer/sleep/getRemainTime` returns the
minutes and seconds left. The row shows the minutes left and reads them back after a change.
TVs without that service leave the control unavailable.

Only **Information** requests `videooutput/getStatus`. Its Video signal row shows resolution,
refresh rate and format for the connected MAIN video output. Quick Settings and the other
sections make no signal request. The Dolby Atmos mark labels the Sound control only. No TV
settings are cached on disk.

`src/platform/quick/` groups settings reads by category and app scope. Only the visible section
loads. Rapid category changes coalesce behind one pending job. Partial results are accepted
only on reads with valid per-key values and descriptions. The TV’s range, step, active options
and wire type constrain each write. Game Optimizer uses its own picture keys. Two-point gains
and offsets are enabled only when the TV reports that method. Mode changes refresh the page.
Network keeps the LG shortcut available even when connection details or Wake on LAN are unavailable.
Network and device details stay in the native session and are not added to the companion API.

After webOS confirms removal, the card shrinks in place behind its neighbors in all three styles.
Focus moves to the next app, or to the previous one if the removed card was last.

Reduced motion skips transitions. Projected pointer hits use the frontmost visible app card, and
hover does not shift the stack. The cold desktop preview uses the same GL profile as the launcher.

The platform worker uses the stock-Home operations captured on webOS 26:

| Operation | Luna endpoint                                 | Payload                                                                                            |
| --------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| History   | `com.webos.service.recent/listRecents`        | `{}`                                                                                               |
| Close one | `com.webos.service.recent/removeRecent`       | `{"appId":"APP_ID"}`                                                                               |
| Launch    | `com.webos.service.applicationmanager/launch` | `{"id":"APP_ID","params":{},"reason":"recent","checkUpdateOnLaunch":true,"autoInstallation":true}` |

Service-name capitalization is significant. These fixed calls go through the native process's
authenticated Homebrew Channel `exec` connection, using bounded root `luna-send` commands and no
application impersonation. Mutations are sent once and checked for `returnValue: true`.
Each opening owns its worker response channels so late replies cannot update a later session.
Reopen the switcher to refresh history after a read failure.

History order is preserved. Luma/Home identities and duplicates are excluded, and physical HDMI
and AV entries appear only in the input list. The native integration still needs manual verification
in both normal-tile and Home-takeover modes, including app/input launching, closing individual apps,
short/long Back, focus restoration and service-denial handling.

Cards share the Home/Apps face renderer: the same exact-ID curated vectors, surfaces, relative logo
proportions, installed icons and generic fallbacks. Recent splash/snapshot artwork is not loaded.
Installed icons keep the existing artwork worker and bounded caches. No TV images or recent history
are bundled or saved into preferences. System and OTNCABI installation roots are supported by the
bounded reader.

Run `LUMA_SWITCHER=1 pnpm dev` for sample history and simulated actions or
`LUMA_SWITCHER=quick pnpm dev` or `LUMA_SWITCHER=advanced pnpm dev` to open either panel directly. The desktop smoke
test uses `PROBE_SCREENSHOT` to capture the shelf and panels. By default, `PROBE_FOCUS` is
the zero-based app index.

- `PROBE_INPUTS=1` opens Quick Settings with `PROBE_FOCUS` as the zero-based input index.
  `PROBE_APP_FOCUS` sets the zero-based app index to restore on dismissal.
- `PROBE_QUICK=1` opens the same panel on brightness. `PROBE_FOCUS` counts Down presses from
  brightness (4 for Screen off, 5 for Advanced). `PROBE_CHOICES=1` presses OK on the selected row.
- `PROBE_ADVANCED=0` through `9` selects an advanced section. `PROBE_FOCUS` is the zero-based
  detail row and `PROBE_CHOICES=1` toggles a switch or opens an editor. Use `PROBE_HDR=dolbyvision` or
  `PROBE_HDR=hdr10+` to preview signal marks in Information (`PROBE_ADVANCED=9`, default: HDR10).

## Custom wallpaper uploads

**Settings → Background → Add a background** opens a native modal with a QR code and a
temporary HTTP URL. On a phone or computer on the same network, choose a JPEG, PNG or WebP,
enter a name, then drag the preview or use the zoom/position sliders to compose a 16:9 crop.
**Add to TV** adds the named image to the gallery without selecting it. Close the TV modal
and choose its thumbnail to use it. The upload page is currently English; the TV modal is localized.

The phone accepts files up to 16 MiB and 32 megapixels, applies image orientation, and exports
only the selected 1920×1080 JPEG crop. The native worker independently verifies the image format,
exact output dimensions, a 12 MiB transport cap and a 32 MiB decoder allocation limit. It strips
source metadata by re-encoding, generates a 480×270 thumbnail, and applies the same base opacity
and readability gradients as bundled wallpapers. Processing and discovery run off the SDL thread;
GPU uploads remain on SDL. Nothing is fetched from external services.

Midnight is the only bundled wallpaper and the default for new installations. Saved selections of
removed bundled wallpapers fall back to Midnight during preference sanitization. Uploaded wallpaper
IDs are preserved, and missing uploads render Midnight without overwriting the saved selection.
Asset generation clears old generated wallpapers and thumbnails, and packaging rejects other bundled
wallpaper IDs even when called directly with an older cache. Rotation stays idle with Midnight alone
and cycles normally after custom images are uploaded.

The gallery holds up to 30 uploaded images under `wallpapers/custom-<random-id>/` beside the
selected preferences file. The phone page shows this resolved absolute directory path. Names are
trimmed, control-free and limited to 40 characters; they
never become file paths. Files and metadata are committed in a new directory by atomic rename,
with immutable paths so existing GPU texture caches cannot show an older upload. Root Home
preserves the app storage owner's UID/GID for new directories and files. Preferences retain only
the generated selected ID. Invalid metadata and entries with missing files are skipped; an unavailable selected image
renders the bundled default without destroying the saved selection. These files survive app
updates, and normal/takeover launches using the shared preferences location use the same gallery.
The launch splash is a static Luma logo and does not depend on bundled or custom wallpapers.

The fixed actions are **Upload**, **Gradient**, and **Rotation**, from left to right.
**Gradient** toggles readability shading immediately without moving the controls. Its
`wallpaper_gradient` preference defaults to On for new and existing installations. Bundled assets
include full-resolution `-plain` variants; new uploads retain a metadata-stripped `original.jpg`
alongside the shaded image. Discovery checks for originals on the worker, not the SDL thread.
Older uploads keep their full-resolution shaded image when Off if no unshaded original exists.
The setting does not affect gallery thumbnails or LG's static launch splash.

The fixed **Rotation** button and paired-device picker offer Off (default), 1, 5, 15 or 30 minutes,
and 1, 3, 6 or 24 hours. Existing enabled installations default to 15 minutes. Older paired pages
can still toggle `wallpaper_cycle` without changing `wallpaper_interval_minutes`.
All available images participate in gallery order; deleted and pending-deletion entries are excluded.
The timer uses a persisted Unix timestamp; manual selection, enabling cycling or changing the
interval restarts it, and a clock behind the last
change waits. On process start, rotation advances once after the gallery catalog loads, or after
three seconds if the catalog is delayed. Changes wait until Luma is focused, visible, idle, and outside overlays. Automatic
changes use a 1.6-second fade (instant with reduced motion) and save without affecting the static splash.
The obsolete `splash_background` preference is ignored. Old duration preferences load as On,
while former per-image exclusions are ignored.

The native process binds an ephemeral port on one private/link-local IPv4 interface only while
the upload modal is open and visible, with a fixed ten-minute session lifetime. Closing the modal,
hiding Luma or exiting invalidates the session. On TV, losing focus also closes the modal and
invalidates the session; desktop previews keep it alive when switching to a browser. An unpredictable 128-bit capability
URL, exact Host/Origin checks, a custom upload header, no CORS, and restrictive browser security
headers limit access. The 8-character case-sensitive base-58 token has about 47 bits of entropy;
each session accepts at most 64 local requests and expires after ten minutes. HTTP is **not
encrypted**; use a trusted local network. The URL is not logged.
The branded code follows the small center-logo approach shown in
[Vercel's QR example](https://github.com/vercel/examples/tree/main/container-images/demo/apps/qr):
Luma uses high error correction, light modules on the modal's dark background, and a compact center
mark. QR readers vary in their support for inverted polarity; the URL remains visible as a manual
fallback.
Requests are serialized and bounded by header/body sizes and a deadline, with cancellation checks
while reading and before committing. No user-controlled path is opened by the server. No privileged
helper or permanent system service is installed. Networks with client isolation, IPv6-only access
or an inbound firewall may prevent the phone reaching the server; this needs manual TV verification.

`pnpm test:wallpapers` checks browser crop/name math. Rust wallpaper tests use generated images,
isolated temporary storage and loopback HTTP only. Scripted desktop runs bind the upload server
to loopback rather than the real LAN; `await-upload` waits for the modal's link or error state.
Verify the QR code, phone drag/zoom, upload,
TV selection/restart, normal/takeover access, cancellation and timeout on real hardware; desktop
checks do not establish webOS jail networking permissions or TV/browser behavior.

## Shortcut editing on a phone or computer

**Edit on phone or computer** inside **Invoke Endpoint** opens the same QR modal as the wallpaper
upload, served by its own worker (`src/tile-editor.rs`). Both share `src/companion.rs`: interface
choice, token, QR code, request parsing, Host/Origin checks and security headers are identical,
including the ten-minute lifetime and invalidation on close, focus loss, hiding or exit. A page load
needs about six requests, so a session accepts up to 256 instead of 64. The page is English, like
the upload page.

When the modal opens, the worker takes a copy of the saved tiles and serves `tiles.json` (tiles,
choosable icons with their bundled SVG markup, and the limit). `POST save`, `remove` and `send`
need the session token in `X-Luma-Token` and a JSON body of at most 4 KiB. Saves are validated with
the preference validation rules (`clean_input_name`, `valid_tile_url`, `TILE_ICONS`, `TILE_LIMIT`,
`new_tile_id`).
Creation and editing are available on this page, in the paired Widgets editor and
on the TV through **Add widget → Invoke Endpoint** or a placed widget's **Configure** action.
The TV's **Configure** screen for an existing endpoint includes a popup with
**Test shortcut** and **Remove shortcut**. Back returns to the same row.
Each shortcut has a native 1×1 Home widget. Its stable slot references the shortcut ID,
so changing its title or URL preserves placement. Focus never sends a request. OK on a
focused shortcut dispatches the webhook off the SDL thread. Lua cannot run or export it.
`endpoints` and `endpoint_positions` replace the old `custom_tiles` preferences.
Legacy entries are ignored and their IDs are removed from favorites and hidden apps.
Hidden endpoints and those without space stay under **Invoke Endpoint** in the
widget catalog. Removing a widget keeps its configuration, while deleting the shortcut
also deletes its placement. No synthetic app enters the inventory.
Each accepted companion change sends the complete list back to the launcher.
Accepted changes are revisioned and queued before replying to the page;
reopening retains the worker's latest list until the launcher acknowledges every pending revision.
Changes are applied even if the modal closed meanwhile, since the page was already told they were
saved. The TV modal blocks other input, so the two editors never interleave.
`send` makes the request from the TV with the same client as a tile press (five-second timeout, no
redirects or proxy) without saving, and reports the result to the page.

`pnpm test:tiles` checks the page helpers. Rust tests cover validation, the routes, header checks
and session rotation over loopback; `await-tile-editor` waits for the modal's link in scripted runs.
Verify scanning, editing and a test request against a real webhook on TV hardware.

## Splash images

`pnpm assets` renders one 1920×1080 PNG at `.build/assets/splash.png`, using the bundled Luma SVG
logo centered at 192×192 on the dark-gray UI base colour (`#17191c`). `tools/package.mjs` ships only
the root `splash.png`, named by `appinfo.json` as `splashBackground`. The legacy per-wallpaper splash
cache is removed during asset generation and excluded from packaging.

There are no runtime splash requests, preference-dependent image copies, or elevated splash commands.
Manifest-based Home staging copies the package's static image on apply, including when refreshing an
active stage after a package update. Executable-based Home does not stage a splash. Legacy
`splash_background` preferences are ignored. `pnpm test:home` checks static staging and mounted refreshes
with a mocked filesystem and no TV calls. Verify the system-rendered splash and cold-launch transition
on a real TV, since desktop checks cannot establish SAM/compositor image caching behavior.

## Vector rendering

`assets/ui-icons/` holds standalone SVGs exported from the original Lucide/control artwork,
including the supplied PlayStation/Apple TV marks. `assets/logos/` holds original bundled logos.
`tools/vector-assets/` parses SVGs with usvg, resolves stroke outlines and transforms, and uses
the shared lyon tessellator to emit `.lvec` geometry. The format contains positions, edge offsets,
vertex colors and coverage; holes, round strokes and the bundled gradients are preserved.
Gradient colors are adaptively sampled at build time. The TV uploads each mesh lazily once and
draws with a texture-free GLES2 shader. No SVG parser runs on the TV. The shared tessellator also
handles font outlines. Installed app PNG/JPEG/WebP artwork, wallpaper photos, tile-background
images and the webOS installation icon remain raster assets. See [assets.md](assets.md) for licenses.

TV and desktop windows default to 4× MSAA with 2×/single-sample fallbacks and no text
emboldening, restoring the text treatment used in v2.8.0. **Settings → System → Text rendering**
offers **MSAA (default)** and **Analytic**. The `text_rendering` preference (`msaa` or `analytic`)
is saved immediately and applies when Luma next starts because SDL selects MSAA when it creates
the window. Missing or invalid preferences use MSAA. The setting shows a restart reminder.

Analytic mode uses a single-sample window and analytic text/logo edge filters. Text up to 16
physical pixels is emboldened by 0.25 px per edge, fading out by 28 px. The choice is visual:
analytic rendering was preferred on a contributor's webOS 5 TV, while MSAA was preferred in
manual Mali-G52 TV comparisons. `LUMA_MSAA=4` or `0` overrides the saved mode and its default
emboldening. `LUMA_EMBOLDEN` overrides the strength independently. Diagnostics report the
startup `text_rendering` configuration, and `last_presented.multisample_samples` reports the
actual window's samples. Offscreen captures can still be single-sample.

Shape edges use a one-drawable-pixel box filter centred on the edge, and rectangles (and logo
placement) snap to whole drawable pixels. A straight edge is then a single step, and a one-pixel
border is fully opaque. On TVs that scale a 1080p graphics plane up to the panel, half-covered
edge pixels would otherwise become soft two-pixel bands. `LUMA_SNAP=0` keeps logical positions
for comparison.

### Installed app artwork

TV inventory retains each app's `folderPath`, `largeIcon` and `icon`. Visible cards resolve artwork
from that metadata and the installed `appinfo.json`, preferring large icons and falling back to
the regular icon or `icon.png`. Developer, store and system application directories are supported,
including absolute/`file://` paths and relative resource paths. Curated vector brand logos retain
their existing display treatment; other apps use their own installed artwork and an automatically
sampled card colour. Missing, corrupt or unsupported artwork uses the existing generic treatment.

Discovery, bounded file reads, decoding and colour sampling run on a dedicated worker. If the
jailed app cannot read an asset directly, the native process calls Homebrew Channel's elevated
`exec` service with the packaged native `luma-helper read-app-icon` command. It returns bounded
image bytes without changing filesystem permissions. Elevated icon reads are cached in
`icon-cache` beside preferences, keyed by app ID, version and icon paths. PNG, JPEG and WebP
are supported; runtime SVG parsing is not required. Source files are limited to 512 KiB and
2048×2048 pixels; decoded icons are at most 256×256 with a 16 MiB/256-entry CPU cache. GPU uploads
stay on the SDL thread and share the existing 48 MiB texture cache. Pending/unavailable icons do
not block input, and failures are cached until inventory is refreshed.

Inventory also refreshes at startup and whenever the window becomes visible. Decoded icons are
keyed by app ID, version and icon paths, so those refreshes keep them and retry only previous
failures; an updated app has a new version and is read again. **Refresh apps** (or desktop F5)
invalidates decoded artwork, including previous failures, while reusing matching disk entries.
Use **Settings → System → Reset icon cache** to discard disk entries too. Request tokens discard
stale replies. Check newly installed/updated apps and both normal tile and Home-takeover
launches on a real TV to verify sandbox access. These paths are covered with mocked filesystem
and worker tests, not live-TV calls in automated checks.

Dumped TV artwork, collected icon/colour maps, and their collection tools have been removed.
Desktop previews use curated vector logos or generic/category artwork for other demo apps.
Asset generation clears retired dumped-artwork outputs from older build caches, and packaging
continues rejecting those legacy files. Adding support for an installed TV app's icon does not
require collecting artwork or changing JSON.

### Curated brand cards and the desktop demo

`src/branding.rs` contains the exact app-ID allowlist for 38 curated brand and utility cards. Titles and
partial ID matches do not select vector overrides. In particular, Amazon Alexa retains its own
installed icon rather than receiving Prime Video branding. NOW / Now TV recognizes `now.tv`
and `nowtv`; WOW, Sky Q and the separate Hong Kong Now TV service are not treated as aliases.
Unknown regional IDs continue using their installed artwork. Verify additional aliases against
that TV's inventory before adding them to the allowlist.

The aliases include developer fixtures and community webOS inventories, including
[FHEM's LGTV app IDs](https://github.com/fhem/LGTV_WebOS/blob/master/lib/FHEM/Devices/LGTV/LGTVWebOS.pm),
[a UK webOS inventory](https://github.com/chrispab/AutoHome/blob/master/items/CT_LGWebOS_TV.items),
and the [UK streaming catalogue](https://github.com/tjeffree/webOS-Streaming-Aggregator/blob/main/frontend/src/services/appCatalog.js).
These sources do not establish that every alias is available on every region/firmware combination.

Every curated logo has an app in `demo_inventory()`, including all 27 expanded streaming/music
brands. Open them with `pnpm dev --script apps`, then scroll the Apps grid. A unit check
keeps the SVG directory, curated catalogue and demo inventory aligned. `pnpm test:brands` renders
every card through the actual desktop renderer and writes `.build/brands-gallery.png` for visual
review. Like the other smoke scripts, it uses isolated preferences and no TV or real weather API.
The gallery also runs as part of `pnpm test:smoke`. Asset source/licence details are in [assets.md](assets.md).

Live TV (`com.webos.app.livetv`) and Web Browser (`com.webos.app.browser`) also have dedicated
SVG-backed demo cards: a blue/cyan TV display with a live indicator, and a matching globe with a
navigation pointer. Both are original Luma vector artwork. `Brand::artwork_size()` sets optical sizing per brand, keeping heavy wordmarks
such as Hulu, Joyn and Plex closer to the visual weight of Apple TV, YouTube, Das Erste and ARTE.

Text reads the bundled TTF's advances, kerning and line metrics lazily. Only needed glyph outlines
are tessellated in font-em coordinates. Complete text runs are cached in static GPU buffers,
independent of position/color, avoiding a draw call per letter. Font em sizes round down to whole
physical pixels before computing metrics, wrapping and outline scaling; the effective logical
size keys the run cache, including across drawable-density changes. Rounding down preserves
the view's fitted text bounds; optical-font selection remains unchanged. `LUMA_FONT_SIZE_SNAP=0`
restores fractional sizes for comparison; diagnostics expose `font_size_snapping`. CJK fonts open
only when needed. Each Chinese and Korean weight is a checksummed Zstandard frame containing
the static TTF. The renderer inflates the selected weight once, with a 16 MiB output limit.
There are no glyph bitmap atlases or full-font mesh exports.

The vector compiler stores exact vertex attributes once and writes byte planes and delta-coded
16-bit indices (`LUMAVEC2`). It verifies the triangle stream bit-for-bit with the runtime decoder.
Meshes too large for 16-bit indices or smaller without indexing retain `LUMAVEC1`.

MSAA mode requests 4× MSAA, with 2×/single-sample fallbacks if EGL rejects a configuration.
Analytic mode requests a single-sample window. Multisampled text draws
intact glyph fills without inward offsets/fringe triangles, which can cross on very thin
small-text strokes. Single-sample targets use a narrower half-pixel boundary fringe. Glyph
origins/baselines are pixel-aligned per drawable axis. There is no LCD subpixel rendering, font
hinting or complex-script shaping. Inspect `multisample_samples` and `font_antialiasing`:
offscreen captures can be single-sample while the actual window uses MSAA.

For issue #139, compare default sizing with `LUMA_FONT_SIZE_SNAP=0` on the same TV at
1920×1080, with identical preferences, time, background and text-rendering mode. Restart
between runs, retain diagnostics (Luma version, drawable size and actual
`last_presented.multisample_samples`), and use compositor captures or matched panel photos.
Inspect the greeting stems and small date at native size and nearest-neighbour enlargement.
Whole-pixel em sizing is not stem hinting and does not guarantee integer-width stems or
resolve icon filtering; desktop renders do not establish a TV sharpness improvement.

Glyph geometry has an 8 MiB/4096-entry CPU cache target and text runs a 32 MiB/512-entry GPU
target. Eviction preserves the current frame, which can temporarily exceed those targets.
Raster artwork has a 48 MiB cache budget. Under pressure the renderer evicts stale large textures
(full-screen backdrops and 960×1080 glass atlases, 3 MiB and above) before smaller card thumbnails
and app icons, then falls back to oldest-frame order; the current frame is never evicted.
Diagnostics include geometry bytes, triangles, draw calls and missing/failed artwork/glyphs. Idle
screens draw on demand; VSync paces animation.

## Resolution and profiling

### Rendering requests and captures

The TV uses SDL desktop fullscreen with a 1920×1080 logical layout. The resizable desktop
preview starts at 1280×720. Vector coverage and glyph snapping follow the actual drawable
pixel density. `--screenshot` renders a separate 1920×1080 PNG regardless of window size.

```sh
pnpm dev --profile-frames 180 --diagnostics .build/profile.json
pnpm dev --script 'home,down' --frames 90 --screenshot .build/home.png
```

### 4K TV investigation

Manual testing on 2026-10-23 used an **LG OLED55C57LA (C5), webOS 26, chip `O22A3`, driver
`lg1kdrm`**. A contributor reported similar corruption on a C3 in
[#25](https://github.com/ecklf/lg-luma/issues/25). Usable native 4K UI presentation has not been
established on these tested TVs.

The C5's default EGLFS JSON reported `1920x1080`, and the active DRM state independently confirmed
a 1080p compositor framebuffer and output mode. The connector advertised `3840x2160`, and
`/proc/lg/fbdev/drm-helper/check_mode` reported `3840x2160: ok` (`7680x4320: err`). FB0 reported
`cfg.max_xres = 1920`, `cfg.max_yres = 1080` and virtual size `1920,2160`, consistent with two
stacked 1080p buffers rather than a 4K framebuffer.

The startup script uses Weston-style arguments and a `weston.ini` with `backend=drm-backend.so`
and `override-output-from-env=true`. Its product environment also generates the EGLFS JSON.
Inspect the actual startup path and DRM state; the JSON alone does not establish which output
configuration is active.

A temporary compositor-level test bind-mounted patched copies of `surface-manager.sh` and
`eglfs_starfish.env`, requesting matching 3840×2160 compositor and primary output geometry, then
restarted `surface-manager-daemon.service`. Systemd scheduled restoration after 90 seconds.

| Observation                  | Default            | Forced 4K test                  |
| ---------------------------- | ------------------ | ------------------------------- |
| Compositor framebuffer       | 1920×1080          | 3840×2160                       |
| Format                       | ABGR8888 with AFBC | ABGR8888 with AFBC              |
| Pitch                        | 7680 bytes         | 15360 bytes                     |
| Plane source and destination | 1920×1080          | 3840×2160                       |
| Active DRM mode              | 1920×1080 at 60 Hz | 3840×2160 at 60 Hz              |
| Visible picture              | Normal             | Flickering lines and corruption |

Restoring the original configuration returned the picture to normal. This was a system compositor
experiment, not a supported Luma setting or installation procedure.

**Mode acceptance, a 4K drawable or screenshot, and even matching 4K framebuffer/plane/CRTC
dimensions do not prove correct panel presentation.** Check the visible output and use a
pixel-resolution test pattern before claiming 1:1 presentation. The corruption's exact cause is
unresolved: FB0's configured maximum and compatibility metadata alone do not establish a physical
hardware limit or explain the failure. These results do not prove that 4K graphics are impossible
on every LG TV; they establish that the tested override does not produce a usable picture on this C5.
An app-side resolution request alone does not resolve that display-path failure.

For read-only inspection in the TV's root SSH shell (paths depend on firmware):

```sh
cat /sys/kernel/debug/dri/0/state
cat /proc/lg/fbdev/status
cat /proc/lg/fbdev/drm-helper/status
cat /proc/lg/fbdev/drm-helper/check_mode
```

**4K video playback is a separate capability.** LG's
[app resolution specifications](https://webostv.developer.lge.com/develop/specifications/app-resolution)
distinguish 1080p graphics from 4K video on UHD TVs. Native media players can route decoded video
through a separate video plane while drawing their UI at 1080p. For example,
[PlxNative documents its default 1080p UI drawable](https://github.com/GLinnik21/plx-native/blob/13bed25004df4c89f8bcba9558b571b8ed962bd0/rust-modules/base/src/surface.rs#L10-L25)
alongside 4K video support. That media path does not demonstrate a usable 4K OpenGL graphics path
for Luma; bypassing the browser does not by itself reconfigure LG's graphics output pipeline.

### Frame profiling

`--profile-frames N` forces redraws and measures swap-to-swap intervals after ten warmup
presentations. Hidden windows pause profiling. Capture stalls are excluded. CPU submission is
not a GPU timestamp, and `--frames` counts event-loop iterations, not presentation rate.
Inspect `window`, `drawable`, `last_presented`, `capture` and `profile` in JSON.
Do not infer 60 fps from a successful VSync request; measure actual TV pacing and transitions.
`LUMA_PROFILE_SKIP=wallpaper,image,app,shape,gradient,shadow,text` (or `all`) leaves those draws
out, to find which part of a scene costs GPU time. On an LG webOS 5 TV (Mali-TDVX) the cost
tracks covered area: a full-screen layer takes about 7 ms at 1080p, and MSAA costs nothing
measurable.

### Partial redraw

Each frame redraws only what changed since the frame its back buffer holds. `src/damage.rs`
compares consecutive scenes command by command, realigning after inserted or removed commands
such as a focus ring; the union of changes since the buffer's frame (EGL buffer age) is the only
area cleared and drawn, with a scissor intersected with each clip, and commands entirely outside
it are not laid out. `EGL_KHR_partial_update` also tells the driver which tiles to keep (webOS
Mali); `EGL_EXT_buffer_age` alone still allows the smaller redraw. The EGL entry points come from
the libEGL SDL loaded, and only with a current EGL context, so GLX/CGL/WGL contexts always draw in
full. Unknown buffer ages, changed clip or fade state, a new drawable and screenshot captures draw
the whole frame, as does `LUMA_PARTIAL=0`. The startup log names the mode
(`Luma partial redraw: …`).

On webOS 4, partial redraw defaults off as a conservative workaround for flashing/stale tiles
reported on the LG 32LM6300PLA (#140) and confirmed to disappear with full redraw on the
32LM625BPSB (#438). This is a platform fallback, not a confirmed diagnosis for every webOS 4 TV.
For automatic selection a worker reads `/etc/starfish-release`. A SAM or Home Chooser jail
can hide that file, so a missing or unrecognized release triggers one bounded read of the host
copy via Homebrew Channel. Luma draws full frames while waiting and if detection fails. Only
webOS 5 or newer enables automatic partial redraw. Desktop previews keep the enabled default.

The saved `partial_redraw` preference is `null` (automatic) by default. To force full redraw on any
TV, fully close Luma, set `"partial_redraw": false` in its existing `preferences.json`, then reopen
it normally. Find the active directory in the `Luma persistent storage:` startup log (see
[persistent storage](#storage-weather-and-languages)). Keep the other preferences intact. The choice survives
normal SAM/Home Chooser launches and reboot, without a shell wrapper. Set it to `true` to opt an
unaffected webOS 4 TV back into partial redraw, or `null` to restore automatic selection.
`LUMA_PARTIAL=0` always disables partial redraw, even with an explicit `true` preference.
There is no Settings toggle. The workaround does not change resolution or text rendering.
Verify the automatic fallback and normal relaunch on affected hardware before claiming a TV fix.

`LUMA_DAMAGE_VERIFY=1` compares every frame with the same scene drawn in full offscreen at the
window's sample count and reports differing pixels in the diagnostics (`damage_verify`, with the
full frames as baseline). `--profile-frames` diagnostics include `redrawn_fraction_mean` and a
per-frame `timeline` of interval, compose, render and swap time and redrawn share.

Full-screen translucent fills drawn straight over the wallpaper
each map a pixel p to p * (1 - a) + c * a, so together they are p * m + k. The renderer
draws the wallpaper once with m and k per vertex (16 strips keep gradients' colour-alpha products
exact) instead of one full-screen pass per fill.

### Demand-driven page preparation

Hidden Apps and Settings pages are prepared only when opened. Their first visit pays for text
layout, new glyph outlines, logo meshes and GPU uploads; subsequent visits reuse bounded caches.
Installed icon decoding still runs on its artwork worker, prioritizing visible cards. Inventory
refreshes no longer schedule hidden-page rendering on the SDL thread, where that work could block
Home relaunches and input even while Luma was behind another app. System Home relaunches also
close the drawer immediately instead of replaying its closing animation.

The explicit diagnostic script action `prewarm` still builds hidden scenes without drawing them
(`Renderer::prepare`); the TV log reports each (`Luma prewarm: …`). The profiling timeline records
first-use work per frame (`glyph_ms`, `vector_ms`, `image_ms`).

On webOS, after the first populated frame, Luma composes the Apps page and each Settings section
once. Their images (drawer surfaces, wallpaper thumbnails) decode on one background worker. Each
visible, non-animating loop pass then spends up to 4 ms uploading decoded images, loading logo
meshes and tessellating text a few runs at a time, and the loop wakes every 16 ms while such
work remains. Shared image paths decode once. The result queue holds at most one decoded image,
with at most one more held by the worker, so hiding Luma or animating cannot accumulate all
drawer surfaces in CPU memory. On an LG 49UN71006LB (webOS 5.6.2) the first Settings opening
fell from a 74 ms to a 46 ms frame and the first Background section from 184 ms to 50 ms, with
no first-use loading left in either. `LUMA_IDLE_PREPARE=0` turns this idle
preparation off for comparisons.

## TV startup diagnostics

SAM passes launch metadata as a JSON object in `argv[1]`. The CLI skips that object while leaving
the original process arguments available to SDL/libhelpers. To expose the actual developer-mode
sandbox's stdout/stderr, close Luma and run in the TV's root SSH shell:

```sh
APP=/media/developer/apps/usr/palm/applications/com.ecklf.luma
XDG_RUNTIME_DIR=/tmp/xdg RUST_BACKTRACE=1 /usr/bin/jailer \
  -t native_devmode -i com.ecklf.luma -p "$APP" \
  "$APP/luma" '{"@system_native_app":true,"nid":"com.ecklf.luma"}'
```

Startup prints accepted launch parameters, SDL driver, actual sample count, cumulative stage
timings, first-frame latency and vector-text cache size. Timings begin inside the executable and
exclude SAM/jailer process-launch overhead. The IPK is unpacked at install, not every launch.
A previous vector-font startup on the development TV presented its first frame in 399 ms;
new rendering paths still need their own hardware comparisons. SDL helper `getAppInfo` or
`getSystemSettings` registration calls can report permission warnings; they have not blocked
the verified interface/inventory runs. Normal launch/relaunch behavior should be checked too.

The native adapter registers LS2 connections from the executable and calls `LSCallOneReply`.
Anonymous names avoid collisions with SDL's registration; the hub still applies the executable's
role. `luna-send-pub -a` app impersonation is rejected on the development webOS 26 TV and is not
used; the only `-a` use is the root system-bus `luna-send` that holds a staged Home's lifecycle
registration (see [Home lifecycle on webOS 10/11](#home-lifecycle-on-webos-1011)). Native requests run on one worker's private GLib context with a 6.5-second budget and 2 MiB
reply limit. Errors include URI and the bus refusal. Fixed inventory commands run via elevated
Homebrew Channel `exec`, parsing complete multi-line `luna-send -n 1` JSON replies. Input-read
failures preserve the last valid inputs. No failed inventory read substitutes demo apps on TV.

### Home Chooser integration

On native webOS, Luma requests `SDL_WEBOS_ACCESS_POLICY_KEYS_HOME` before video initialization
for every launch, not just legacy Home takeover. When the compositor delivers Home to Luma's
foreground surface, it returns directly to the Home tab through `State::return_home`, dismissing
overlays and saving in-progress keyboard edits. Repeated Home stays at the root, without exiting
or opening Recents. Ordinary tile launches receive the same behavior, even when Luma is not the
selected launcher. Desktop key handling is unchanged.

This is a native window policy, not a global key filter or a Home Chooser API call. It adds no
installation permission and works independently of the inventory/icon API integration.
TV verification is pending: check Home from Apps, Settings, overlays and the root, repeated presses
and holds, opening Luma from its tile without selecting it as Home, launching another app and
pressing Home, and changing the selected launcher. A platform relaunch after the key is safe for
navigation, but actual compositor delivery and background routing must be verified on hardware.

The installed `appinfo.json` declares `appCategory: ["home"]`, so
[Home Chooser](https://github.com/webosbrew/home-chooser/blob/main/docs/launcher-api.md) can select
Luma under `com.ecklf.luma`. Keep the window full-screen (no `defaultWindowType: "overlay"`):
Home Chooser uses this distinction for its empty-screen policy. Back must not exit the root Home.

`handlesRelaunch: true` and `nativeLifeCycleInterfaceVersion: 2` match Luma's explicit
`registerApp` subscription under `com.ecklf.luma`, submitted through SDL/libhelpers' existing
app-named LS2 connection. Disabling SDL automatic lifecycle registration does not release that
bus name, so Luma must not open a second connection claiming it. SDL automatic lifecycle
registration is disabled before video initialization to avoid competing subscriptions.
For normal launches, submit registration as soon as SDL's event queue is ready, before assets,
widgets and graphics initialization. On webOS 6–9, Home Chooser 0.3.0's
[home gate](https://github.com/webosbrew/home-chooser/blob/v0.3.0/docs/home-gate.md) falls back
to LG Home if the launch fails or takes over three seconds. Test Back from the last app both
with Luma still running and after webOS has reclaimed it, separately from pressing Home.
On `relaunch`, Luma returns to its Home scene, restores/shows/raises the existing window and
refreshes inventory; on `close` it exits. Submission is nonblocking, and a submission failure is
logged rather than aborting before the first frame. Every reply is logged with
`Luma lifecycle (shared libhelpers)`. This needs neither root nor app-ID impersonation.
`noSplashOnLaunch: true` avoids SAM splash surfaces for the native launcher. Home Chooser
launches retain `APPID=com.ecklf.luma`; do not classify them as `options.webos_home`, which
is reserved for the unchanged legacy takeover paths. On a TV, verify that background Home
presses deliver relaunch events, preserve Luma's PID and actually focus the existing window;
desktop tests do not establish SAM or compositor behavior.

Only the `home` category is required for selection. The optional
`org.webosbrew.homechooser.applications` permission is not declared, so Luma can still install
without Home Chooser. Existing inventory/artwork and privileged app-management paths remain
unchanged. A separate follow-up will introduce API calls through SDL/libhelpers' app-named
handle rather than Luma's anonymous platform connections.

Disable the legacy takeover, autostart and any Input Hook Home mapping before selecting Luma.
Home Chooser owns stock-Home suppression and boot recovery; do not run both integrations.
For manual TV verification: select Luma, launch an app/input and press Home repeatedly, check
Back at the root and within settings, cold-boot, switch back to LG Home, and test removal of the
selected launcher. Check SAM's running list for LG Home after selection and after a reboot;
Home Chooser documents that webOS 5 keeps it loaded until restart. Host metadata tests do not
verify compositor behavior or memory savings on hardware.

### Optional native Home integration

`tv/home.sh` and the native Rust `luma-helper` executable are packaged beside `luma`. They are a root-only, explicit integration
for webOS 10/25 and 11/26 (and webOS 5/6 and 9/24, see below). `enable` stages a native manifest with ID `com.webos.app.home` and
symlinks to the installed executable, libraries and assets under `/var/lib/luma-home/app`, then
bind-mounts it over `/usr/palm/applications/com.webos.app.home`. SAM rereads that one app through
`blockSystemApp` followed by `releaseBlockSystemApp`, including `forceBlockSystemApp: false` when
the TV schema requires it. The script verifies the reported manifest before stopping the previous
Home process. It attempts to restore LG Home if applying the mount or refreshing SAM fails.

Before staging, `enable` closes the normal Luma instance with `closeByAppId` and waits up to five
seconds for it to leave the running list. The TV's `close` endpoint identifies a process, so passing
the package ID there can return `no app matched by pid`. If closing reports an error, the script
rechecks the running list and proceeds only if the normal instance has already exited.

Root-shell calls use `luna-send -n 1` on both firmware versions, with bounded stdout/stderr
capture and operation-specific diagnostics for empty or invalid replies. `-t 1` is timing mode:
it logs the payload to stderr and writes timing summaries to stdout, not a JSON response.

The `enable` shell entry point prints the change summary and requires a `y`/`n` confirmation
before creating the state directory, acquiring the lock or invoking the installer. Only `y`/`Y`
proceeds. `n`/`N` or end-of-input cancels, and other input repeats the prompt. The boot hook and
`apply` remain non-interactive, and `disable`/`restore` remain available without confirmation.

The native CLI accepts SAM's Home `nid` and gives SDL the matching Home surface identity. The
executable itself stays at its installed path for LS2 authentication, `$ORIGIN/lib`, asset discovery
and preference selection. Opening Luma's normal tile while the Home mount is active redirects to
the Home instance. The scripts do not create a browser wrapper or change the package's app ID.

`64-luma-home` reapplies the mount from a detached boot hook. The existing TV Home Auto Launch
and Quick Start+ settings determine whether power-on opens Home. Until the hook applies, LG Home
can still appear. This integration does not change those settings or install a remote-key filter.
`disable` (also `restore`) removes the mount, refreshes LG's manifest, stops the native Home
instance and removes the boot hook. The copied restore scripts remain in `/var/lib/luma-home`
even if the installed package is removed. Disable the standalone `65-luma` cold-boot hook before
enabling this integration.

Build and script checks cannot establish native Home compatibility. Manually verify Home, Back
out of the last app, standby wake with the TV's chosen Quick Start+ setting, a full cold boot,
saved preferences and restoring LG Home. The broader webOS 6+ app compatibility statement does
not establish Home-replacement support on older firmware.

### Running in place of LG's Home executable (webOS 5/6/24)

On webOS 5 the manifest takeover above does not apply: SAM restarts a v1 native Home on every
Home launch. A root integration can instead bind-mount the installed `luma` executable over LG's
`/usr/bin/com.webos.app.home`. SAM then starts it with LG's own Home manifest and LS2 role, which
is bound to that executable path. Luma detects this (`platform::runs_as_lg_home`) and:

- disables SDL's own app registration, which cannot reach the bus under LG's Home role, and
  registers with SAM itself through `registerApp` (lifecycle v2) on its own LS2 connection.
  `luna::subscribe` waits up to 10 s for SAM's first reply (`registered`); a failed connection,
  call or refused registration is a startup error, so Luma exits and SAM starts Home afresh.
  Home-replacement mode also claims SDL-webOS's Home key, returning directly to the Home tab
  when SAM does not relaunch an already-foreground Home. Normal app-tile launches do not claim it.
  `relaunch` returns to Luma's Home tab, dismisses overlays, raises the window and refreshes
  the inventory. Keyboard edits are saved before leaving their subpage. `close` and a later
  `returnValue: false` (registration lost) quit. SAM keeps the process across Home launches and
  standby (`pause`, reason `keepAlive`) instead of restarting it;
- resolves `assets/`, `lib/` (extra RPATH) and the static splash from the installed package,
  since `current_exe()` names LG's path. Production Homebrew Channel installs under
  `/media/cryptofs`, developer installs under `/media/developer` and system installs under
  `/usr/palm/applications` share the lookup list in `tv/install-directories.txt`. Library search
  retains `$ORIGIN/lib` first and includes all three locations before Rust startup. Native
  discovery validates the package manifest and matches the executable by device/inode, so assets
  and static Home splash staging use the source package even when developer and production copies both exist.
  A missing or unrelated source package is an explicit startup error;
- writes its stderr to `/tmp/luma-home.log`, because SAM discards a system app's output;
- skips the per-icon elevated-service fallback for installed artwork: as root every file is
  readable, so that fallback would only spend seconds per icon to fail the same way.

`tv/home.sh` chooses this method (`"method": "executable"` in `state.json`) on webOS 5/6 and 24 (9.x) when LG
Home's manifest is native, starts `file:///usr/bin/com.webos.app.home` and declares
`nativeLifeCycleInterfaceVersion: 2`. `enable` and the boot hook bind-mount the installed
executable over that path, stop the previous Home process and open Home if it was in front (or
on `enable`). Luma in front within about 15 s is the success condition, with one repeated launch
after 6 s, because SAM can accept the first launch right after the old process stopped without
starting anything; otherwise the mount is removed again. A mount whose source is Luma's executable
counts as its own also after a package update (`//deleted`) and is replaced; any other mount over
LG's executable is refused. `disable` unmounts (lazily while Home runs), stops Luma and reopens LG
Home if Home was in front. While mounted, `/var/run/luma-home` names Luma, so tile and TV Input
launches can redirect to the Home instance. If the jail cannot see a local marker, Luma asks
Homebrew Channel to check the host's runtime marker and target, with an 800 ms timeout.
Only LG's Home and Full Home IDs are accepted. LG's file stays underneath, and a cold boot
without the hook gives LG's Home back. Verified on an LG 49UN7100
(webOS 5): Home key to Luma in about 0.4 s instead of a restart of about 2 s.

webOS 24 (9.x) also uses this method because its SAM has no `releaseBlockSystemApp` to reread a
mounted Home manifest. The author verified takeover, same-process Home-key relaunch and cold-boot
reapplication on one LG OLED65G46LA (2024 G4), running `9.2.4-48`. A
[community report](https://github.com/ecklf/lg-luma/issues/225) also confirms executable takeover,
cold-boot reapplication and repeated Home-key activation on an LG 50QNED816RE running `9.2.2-61`
with Luma 2.18.0. The reporter initially saw LG Home on the first startup after enabling Quick
Start+, with subsequent startups and wakes behaving as expected. This does not verify
same-process relaunch or early-boot timing on that model; treat this path as experimental rather
than a claim of support for every webOS 24 TV.

### Home lifecycle on webOS 10/11

With the staged manifest (see [Optional native Home integration](#optional-native-home-integration)), SAM starts Luma's own executable for `com.webos.app.home`, but
never as a registered app: on every Home key it kills Luma and starts it again. Running in place
of LG's executable is not an option here, because LG Home's role
(`/usr/share/luna-service2/roles.d/com.webos.app.home.app.json`) is app-ID based
(`"appId": "com.webos.app.home"`, names `com.webos.app.home-*`), not bound to a path, and Luma's
role only allows `com.ecklf.luma` or an anonymous name.

The staged Home runs as root, and as root the system-bus `luna-send -a` may act for an app ID.
So when `options.webos_home` is set outside LG's executable path and the effective user is root,
Luma calls `luna::subscribe_as_app`, which runs `app_subscription::subscribe` with a child
`luna-send -a com.webos.app.home -i` that holds
`registerNativeApp`. SAM expects lifecycle v1 for this manifest and refuses `registerApp` with
"unmatched method with nativeLifeCycleInterfaceVersion". v1 names its events in `message` rather
than `event`; `platform::Lifecycle::from_reply` reads both and feeds the same `relaunch`/`close`
handling as v2. The staged manifest does not copy `nativeLifeCycleInterfaceVersion` from
`appinfo.json`: with version 2 in the manifest, SAM refuses `registerNativeApp` with the same
error, and Luma starts again for each Home key.

- Startup does not wait for SAM. Until it answers, Home is simply unregistered.
- When SAM starts Home with a nonempty `preload` launch parameter, Luma creates its window
  hidden and starts unfocused, without presenting frames. A later lifecycle `relaunch` uses
  the existing restore/show/raise path. This applies to both Home identities and integration
  methods, independently of registration success; normal Luma tile launches are unchanged.
  Manually verify that preload leaves an active app or HDMI input in front, Home reveals Luma,
  and Home still works with registration refused or `/var/lib/luma-home/no-lifecycle` present
  (SAM's restart fallback). Hidden-window behavior requires TV verification.
- No answer within 10 s, a refused answer or the child ending before an answer kills and reaps
  the child and leaves Home unregistered, as before this integration: SAM restarts it per Home
  key. Once SAM has accepted the registration, losing it (a later `returnValue: false` or the
  child ending) quits Luma, as on the v2 path, so SAM starts Home afresh.
- The child gets `SIGKILL` when the thread that started it (Luma's main thread) ends
  (`PR_SET_PDEATHSIG`, re-checked against the parent PID after arming). A registration left with
  nobody handling its events leaves the Home key dead and a black screen after leaving an app.
- On `relaunch` Luma restores, shows and raises its window (on both lifecycle paths). If a
  relaunch arrives while Luma is not both focused and visible, `platform::ForegroundCheck` waits
  3 s for `FocusGained` or a remote key, which only reach the focused surface. `Shown` and
  `Restored` do not count, because `SDL_ShowWindow` emits `Shown` itself whether or not the raise
  reached the screen. Without confirmation, Luma assumes it cannot bring itself forward on this
  firmware: it creates `/var/lib/luma-home/no-lifecycle` and ends the registration, which quits
  it, so SAM starts Home afresh. While that file exists, Luma does not register and Home behaves
  as before. Delete it to try again.
- A setup error after the child started (e.g. a thread cannot be created) kills and reaps the
  child before returning the error, so no registration is left behind while Luma keeps running.
- stderr goes to `/tmp/luma-home.log` in this mode too. Replies are logged as
  `Luma lifecycle: …`, the helper's end as `Luma app subscription ended (was registered: …)`,
  and window visibility and focus changes as `Luma window: …`.
- `app_subscription` has no LS2 dependency, so its host tests run it against fake `luna-send`
  scripts: replies and noise, refusal, silence, an early exit, a registration lost later, and
  failed thread starts. `ForegroundCheck` has its own tests, including relaunch → `Shown` without
  focus.
- SDL's own app registration (`SDL_WEBOS_REGISTER_APP`) is left as it was for the staged
  manifest. It does not register Home there (SAM restarted Luma per Home key with it enabled),
  and disabling it would change startup on a path without a reason seen on a TV.

Verified on an LG OLED65C36LC (webOS 26, 11.2.0-3701): without registration the Luma PID changes
on every Home key. With it, the PID stays the same across Home presses and Back out of apps, SAM
sends `relaunch` with `launchType: homeKey`, Luma comes to the front, and it registers again after
a cold boot. SDL's own registration logs `Failed to register app: Failed to get
nativeLifeCycleInterfaceVersion` at startup there, without effect. That the compositor sends
`FocusGained` after such a relaunch, which the watchdog relies on, shows in the `Luma window:` log.

## Manual extra-app preview

```sh
pnpm dev --test-extra-apps 120
```

On the TV, add `--test-extra-apps 120` after the JSON argument in the jailed command above.
This explicitly appends up to 300 labeled non-launchable cards to a successful real inventory,
using its apps as artwork templates. It uses `scroll-preview-preferences.json`,
initialized from normal choices once. Favoriting test cards exercises long Home strips without
changing normal favorites. Ctrl+C then a normal launch restores real inventory/preferences.
The placeholder cards are never a fallback for an inventory failure.

## Storage, weather and languages

TV preferences live in an app-owned persistent directory outside the installed executable's
payload. Startup probes `/media/developer/<appid>/`, `/media/developer/temp/<appid>/` and
`/media/internal/.<appid>/`, selecting a directory the jailed app can actually create and write.
Production `/media/cryptofs` installations prefer internal storage. `/media/developer/temp` is
on the persistent developer partition, not the reboot-cleared `/tmp`. No settings are placed
in `/tmp` and no system/app-payload permissions are widened. Root Home takeover reuses these
same app-owned directories, preferring existing app-owned preferences over root-owned fallback
files left by an earlier takeover. It does not merge or delete duplicate preferences. Preference
and weather-cache saves retain the directory owner's UID/GID so the normal app can still read
them after Home is disabled. Symlink storage directories remain rejected. The executable Home
method uses its source installation for storage precedence and legacy migration, not LG's
`/usr/bin` executable path. Existing JSON preferences and a
valid weather cache from beside this installation's old executable are imported once, without
overwriting the chosen destination. Invalid existing preferences still report an error.
Startup prints `Luma persistent storage:` with the chosen path. Desktop preview retains the legacy
`$XDG_CONFIG_HOME/luma-native/preferences.json` path, or `~/.config/luma-native/preferences.json`,
so existing preview choices survive flattening. `--preferences PATH` isolates a manual run.
Invalid preference files report an error rather than being overwritten. Writes use atomic
temporary-file renames; use one instance per preferences file. Browser local storage is not
migrated into native JSON preferences.

Weather Location searches cities/postcodes only on explicit Search. Forecasts run when Home is
visible, the widget enabled and a city configured. ureq/rustls uses embedded certificate roots,
an eight-second timeout, no redirects/proxy and 256 KiB reply limits. Search/forecast/cache writes
have separate workers and generation IDs, avoiding stale responses overwriting current state.
Fresh Celsius readings are reused for 15 minutes. If a refresh fails, the weather widget shows a
crossed-out Wi-Fi icon beside the saved reading and retries after five minutes. Saved readings
expire after six hours. Without a reading, or when a forecast widget has a saved reading but no
details yet, retries happen
after 10, 20, 30, 60 and 120 seconds, then every five minutes while Home is visible. Success or
a location change resets this bounded startup backoff. Unit changes convert unrounded cached Celsius immediately.
Removing a city clears its cache. The `.weather.json` sidecar uses Unix-seconds timestamps.
Mock servers accept only literal loopback HTTP origins and are refused in TV builds;
`--jellyfin-test-server http://127.0.0.1:PORT` provides the same desktop-only Jellyfin auth testing.

`assets/messages.json` supplies Bulgarian, Catalan, Czech, Dutch, English, French, German, Greek, Hebrew,
Hungarian, Italian, Korean, Polish, Portuguese (Brazil), Russian, Simplified Chinese, Spanish,
Swedish, Traditional Chinese, Turkish, Ukrainian and Vietnamese, including locale formatting and
weather labels. App/device
names and saved city names remain real data. No geolocation,
runtime font/translation services or telemetry are used. Weather attribution: Open-Meteo,
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## What’s New guides

An existing preferences file without a `whats_new` field predates the first guide. A new
installation starts at the current edition without a confirmation. The first visible TV
launcher startup offers the current guide if its edition is newer; a hidden Home preload
waits for foreground activation and a switcher-only launch never runs the guide. **Exit**
on the first page or Back on any page opens a finish confirmation with **Cancel** focused.
Cancel or another Back resumes the same page. **Finish** in the dialog or on the final page
saves `whats_new.edition` and
`whats_new.confirmed_version` (the running binary version) together for an unseen guide.
**Settings → System → What’s new** replays the current guide even on a fresh installation.
Finishing a replay returns to its System row. **Show What’s new updates**
(`show_whats_new`, default on) controls only automatic startup, not software update checks.
Paired devices can toggle it and read the same slides locally through `GET /api/whats-new`.
A paired replay does not interrupt the TV or edit its local acknowledgement. The guide
does not open the features shown or change their settings.

Edition 2 introduces the App Switcher, Quick Settings, Advanced settings and the Weather
Forecast widget, followed by the signed replay and opt-out reminder. The first four pages
use bundled screenshots, not live TV data or weather requests. Users who finished edition 1
are eligible even if their previous confirmation used the same binary version.

To publish a new guide, replace `SLIDES` and increment `EDITION` in `src/whats_new.rs`.
Use bundled message keys, replace obsolete images in `assets/whats-new/` and run `pnpm assets`.
Do not increment the edition for routine app releases. Preview an upgrade on desktop with an
isolated existing preferences file (a missing file simulates a clean install):

```sh
preview=$(mktemp -d)
printf '{}\n' > "$preview/preferences.json"
pnpm dev --test-whats-new --preferences "$preview/preferences.json"
```

## Update availability

On interactive desktop or TV startup a separate worker checks
`https://github.com/ecklf/lg-luma/releases/latest/download/repo.json` once per process automatically.
**Settings → System → Check again** retries on the same worker, with one request in flight at a time.
It only reads the `com.ecklf.luma` package/manifest version and compares numeric major/minor/patch
components with the compiled version. Equal, older, malformed or prerelease versions do not offer
updates. HTTP is HTTPS-only with bounded redirects, a ten-second timeout, a 256 KiB reply limit and
no proxy; failures are logged without interrupting launch and the status card offers retry.
Scripted captures and simulated update previews do not contact GitHub. Interactive desktop checks
use the same endpoint and worker as TV. The card shows the current version and only reports
**No newer version found** after a successful check, never while unchecked or offline.
A newer version shows an **Update available** notice and a **Settings → System** card with both
versions. Its **Install {version}** button explicitly starts installation on interactive TV runs.
The bell beside Check or Install toggles **Notifications** (`update_notifications`,
default on). The paired System page has the same switch. Muting hides the availability notice
while checks, the status card, installation feedback and the separate What’s new setting stay active.
The read-only checker never downloads an IPK. A separate installer worker rechecks release metadata,
requires the exact offered version, and accepts only this project's ARM release assets with a bounded
size and SHA-256. It downloads into a private random directory and verifies both before handing off
to `tv/self-update.sh`, detached through Homebrew Channel's root service into a systemd unit.
The handoff escapes dollar signs for systemd as well as quoting for the
exec service's shell, so systemd cannot expand the embedded script before `/bin/sh` runs it.
The installer locks, stages and re-verifies a root-owned copy, waits for installation completion and
checks the installed version before reopening Luma. Home takeover refreshes from the new package;
failed reapplication attempts verified LG Home recovery. Atomic attempt-specific results and a log
persist in `/var/lib/luma-update`. The card displays progress, ignores repeated presses while busy,
and returns to **Check again** after failure. On restart the installer worker observes an unfinished
attempt or reports its persisted failure. Desktop and scripted/simulated runs cannot install.

Preview the update card without a network request:

```sh
cargo run -- --test-update-version 99.0.0 --script settings,down,down,down,down,right
# Alternatively: LUMA_TEST_UPDATE_VERSION=99.0.0 cargo run
```

The flag overrides the environment variable and accepts the current or a newer numeric version.
Use the current version to preview the up-to-date card and **Check again** without HTTP. It is logged as
a simulated update, stored only in memory, and disables the public feed check even on TV. Open
**Settings → System** to see it. The install action is rejected locally without HTTP, Luna calls or
package installation in these previews.

## Compatibility

Luma's native startup, rendering and app/input discovery have been verified on rooted webOS 26.
External testing confirms compatibility with webOS 6 and newer. On webOS 26 use elevated Homebrew Channel
0.8.0-rc1+ for `lunabus.query`. Root SSH execution does not establish the normal jailed caller
permissions; check TV-menu startup, launching/reopening and remote/pointer behavior manually.

[webOS Homebrew Can I Use](https://www.webosbrew.org/develop/caniuse) lists firmware library
versions. Its [library guide](https://www.webosbrew.org/develop/guides/library-version) maps
internal releases to marketing names: 7/22, 8/23, 9/24, 10/25, 11/26. SDL-webOS's newer
[`2.30.12-webos.6`](https://github.com/webosbrew/SDL-webOS/releases/tag/release-2.30.12-webos.6)
reports hotplug verification on webOS 3.4, 4 and 10. That is subsystem evidence for a newer
prerelease than the pinned `.5` library, not a full Luma compatibility guarantee.

## Checks and CI

Rust behavior tests cover navigation, preferences, localization, rendering geometry and weather
state without a TV. `tests/` scripts exercise actual desktop framebuffers and mock HTTP responses
for navigation, persistence, pointer input, translations/CJK, weather limits/cache/races and
profiling. They contact no live weather APIs or television. On Linux:

```sh
pnpm format:check
pnpm check
pnpm test
pnpm assets
xvfb-run -a pnpm test:smoke
```

For faster local iteration, run only the checks affected by the current worktree:

```sh
node tools/test-affected.mjs --dry-run            # show mapped checks and smoke groups
node tools/test-affected.mjs                      # affected fmt/lint, Rust fmt/clippy/tests, web/unit and translation checks
node tools/test-affected.mjs --smoke              # also run affected smoke groups with timings
node tools/test-affected.mjs --files=src/jellyfin/client.rs --dry-run --smoke
```

The affected runner skips Markdown-only changes, routes Rust changes to fmt/clippy/workspace
tests, paired-web changes to `tests/web-settings.test.mjs`, message changes to translations smoke
and Rust tests, asset/tv scripts to their Node test files, and package/release inputs to
sync/release checks. It reports each command's duration and can be forced to a specific file list
with `--files=a,b` for ad-hoc checks (paths are normalized relative to the repository).
It also prints a suggested `tests/smoke.mjs --only=...` command. Desktop smoke supports focused
groups without changing the full CI suite:

```sh
node tests/smoke.mjs --only=jellyfin --timings   # loopback auth/library/Home/detail/launch
node tests/smoke.mjs --only=ui --timings         # rendering/navigation/settings/etc.
node tests/smoke.mjs --only=all --timings        # full smoke scenario set
node tests/smoke.mjs --skip-build --only=jellyfin # reuse the existing test-inventory debug binary
```

`--timings` prints the slowest scenarios and writes `.build/smoke-timings.json`; `--skip-build`
(or `LUMA_SMOKE_SKIP_BUILD=1`) avoids rebuilding after a targeted review binary build. New
`pnpm test:smoke:ui` and `pnpm test:smoke:jellyfin` scripts also
pass `--timings`; `pnpm test:tooling` runs the affected-runner and smoke CLI validation tests. Skip
`tests/translations-smoke.mjs` when `assets/messages.json` and i18n sources are unchanged; the
full `pnpm test:smoke` chain still runs it in CI.

### Native visual regression

`pnpm test:visual` builds the desktop `luma` binary with `--features test-inventory` (or reuses
it with `--skip-build`), starts a loopback-only Jellyfin HTTP fixture with deterministic synthetic
16:9 artwork, and captures nine real 1920×1080 offscreen screenshots: resting tvOS Home with its
content-row thumbnail peek, the Apps drawer showing Jellyfin rows only, the scrolled Apps drawer
with Jellyfin rows above visible app-grid tiles, Jellyfin details with two compatible apps,
focused chooser row, eight-app chooser density, Minimal Home without the peek, the Content
settings landing row and connected Jellyfin settings with playback and Home-row controls. It sets
`SDL_VIDEODRIVER=offscreen` and `LIBGL_ALWAYS_SOFTWARE=1`, isolates preferences and
credentials under `.build/visual-*`, fixes the clock and never contacts a TV, weather or public
network. Missing `.build/assets` is generated with `pnpm assets`.

Each scenario asserts UI state and render diagnostics (including `missing_images=0`, expected
focus, ready rows, modal/details state, fixture inventory and settled glass/backdrop sampling)
and pixel checks for row thumbnails and app-grid artwork before comparing pixels with
checked-in `tests/visual-baselines/*.png` using per-pixel tolerance plus changed-pixel,
strong-difference and mean-diff limits. Output prints per-scenario timing and
metrics. Mismatches preserve the actual screenshot and JSON in `.build/visual-actual/` and write a
diff image to `.build/visual-diffs/`; successful runs remove their temporary captures.

```sh
node tests/visual.mjs                                  # build and compare all scenarios
node tests/visual.mjs --skip-build                     # reuse target/debug/luma
node tests/visual.mjs --only=home-content-peek         # one or comma-separated scenarios
node tests/visual.mjs --update                         # or UPDATE_VISUALS=1 to refresh goldens
```

Baselines depend on this platform/renderer (Mesa llvmpipe software OpenGL, fixed offscreen
drawable, debug feature set) and are not evidence of physical TV behavior. Refresh them after
intentional UI changes in the same environment, inspect the generated PNGs and commit them. The
multi-app chooser scenarios use the desktop-only `LUMA_TEST_INSTALLED_APPS` test-inventory
fixture hook (`id` or `id=Title` comma-separated); it is ignored by TV and normal builds.

CI prepares checks, unit tests, native assets, native visual regressions and the desktop binary
once. Independent smoke jobs run navigation/rendering, the brand gallery, mocked weather,
markets, translations and startup/glass checks in parallel, each with its own Xvfb display,
scratch preferences and diagnostic artifact. They consume a
same-run tar archive that preserves the binary's executable mode and use `LUMA_SMOKE_SKIP_BUILD=1`
to avoid compiling the same executable again. Local smoke commands still build by default.
The ARM package job runs alongside these suites using the shared assets, cross-links with a
pinned Linux SDK, inspects/normalizes the actual IPK and generates checksums/feed. The existing
**Rust checks, rendering, and native package** check remains as an aggregate that requires every
preparation, smoke and package job to succeed. It uploads release/rendering artifacts on PRs,
main-branch pushes and manual runs. `pnpm check` also validates synchronized release versions,
and `pnpm test:release` covers version synchronization and the publish gate, including the real
Changesets version command in an isolated fixture. Host CI cannot prove hardware compatibility,
small-text quality or presentation frame rate.

### PR test IPKs

`.github/workflows/pr-test-ipk.yml` runs **PR Test IPK** whenever a PR is opened, reopened or
receives new commits, including fork PRs and drafts. It automatically builds the exact PR head
commit and uploads the verified ARM IPK and `sha256sums`. One bot comment is created or updated
with the full commit hash, workflow run and artifact download link. Failed or cancelled builds
update the same comment with their status; superseded commits cannot overwrite the latest head's
comment. Downloads are GitHub artifact ZIPs, require signing in and expire after 14 days.

The workflow uses `pull_request` with `opened`, `synchronize` and `reopened` events. Each
new commit cancels the previous run. GitHub may require approval for fork runs. Reopen an
existing PR to request its first build, or rerun a workflow to rebuild the same commit.

Only the build job checks out PR code. It has read-only repository access, no persisted
checkout credentials and no shared build caches. After the build, `pr-comments.yml` runs via
`workflow_run` on the default branch. It matches the source workflow, head repository, branch
and SHA to an open PR, including when GitHub omits fork PR numbers. It uses GitHub's artifact
metadata without downloading the package or checking out PR code. The commenter becomes
active after merging into the default branch. Until then, download the ZIP from the build run.
The package keeps the normal `com.ecklf.luma` identity and version, so installing it replaces
the existing Luma app. These builds are for manual TV verification; the ordinary CI checks still
run independently.

## Releases

Add a changeset to feature/fix PRs that should be included in the next app release:

```sh
pnpm changeset
```

Select `lg-luma`, choose patch/minor/major and describe the change. Commit the generated file
under `.changeset/` with the PR. Documentation-only and maintenance PRs that do not need a release
can omit it. Keep the existing app version in ordinary PRs.

`.github/workflows/changeset-status.yml` adds a Changesets status check and maintains one comment
per PR, including fork PRs. It reports the requested release types or notes that a PR without a
changeset will not request an app version bump. For code or behavior changes, add a changeset
using semantic versioning: **patch** for backward-compatible fixes, **minor** for backward-compatible
features, or **major** for breaking changes. The comment is informational, so documentation-only
and maintenance PRs can still merge without a release changeset. It updates when a PR is opened,
reopened, edited, marked ready or receives new commits, and skips the generated Version Packages
PR. The read-only `pull_request` job runs the bundled Changesets action and writes its full
report to the run summary. The default-branch `pr-comments.yml` workflow reads only an
allowlisted release type from artifact metadata and generates the comment from fixed text.
Neither check requires enabling `pull_request_target` in repository settings.

After changesets merge into `main`, `.github/workflows/release-pr.yml` creates or updates the
**Version Packages** PR on `changeset-release/main`. Changesets combines the pending notes using
the highest requested bump. The custom `pnpm version:release` command updates `package.json`
and `CHANGELOG.md`, then synchronizes `appinfo.json`, the root `Cargo.toml`, the `luma` entry in
`Cargo.lock`, and the versioned IPK examples in `readme.md`. Dependency pins and supporting Rust
crate versions are preserved. The package stays private and is never published to npm.

The generated PR receives the same CI build as ordinary PRs. Since PRs created with GitHub's
built-in token do not trigger `pull_request` workflows, the release workflow explicitly dispatches
`ci.yml` for the version branch. Enable **Settings → Actions → General → Allow GitHub Actions to
create and approve pull requests** in the repository. No additional token or npm secret is needed.

Review and merge the version PR when ready to release. Only a main-branch push associated with
that merged, same-repository PR and a numeric version increase can enter the publish job. It must
also pass the existing checks, desktop smoke tests and native packaging build. Ordinary merges,
unmerged PRs and manual CI runs do not publish. To retry a failed publication, rerun the original
CI run for the merged version PR's main-branch commit.

The Actions graph now shows **Release eligibility → shared preparation → four parallel smoke
suites + ARM package → aggregate validation → Publish release and Homebrew feed**. Eligibility
runs on PRs and manual dispatches too, explicitly reporting validation-only rather than leaving
a skipped job to interpret. The **Release rollout summary** runs even when earlier jobs fail,
listing stage results, the run/artifact link, release eligibility and retry instructions.
The Release PR workflow also links the generated Version Packages PR and explains the rollout
in its summary and PR body. A version-branch dispatch validates only, while the main push after
merging is the publication candidate. Shared assets and release artifacts are always from that
same workflow run and commit, never from a previous PR build.

Publication retains the existing guards: an already-published version is skipped, a draft can be
resumed, and a tag pointing at another commit requires a new app version. `pnpm version:check`
checks synchronization without writing files. `pnpm version:sync` repairs metadata from the
current `package.json` version without calculating a bump. `pnpm version:release` is reserved for
the automated version PR.

Homebrew Channel's details page reads `packages[].shortDescription` (or `fullDescriptionUrl`),
not `manifest.appDescription`. The feed generator writes the root app metadata description into
`shortDescription` and `manifest.appDescription`. It also copies `assets/homebrew-description.html`
to `dist/description.html` and sets the package's `fullDescriptionUrl` to that version's release
asset. Homebrew Channel prefers this HTML description when the URL is present. CI uploads the
HTML alongside the feed and IPK, so the feed and its description must be published together.
The generator also writes `dist/com.ecklf.luma.manifest.json`, containing exactly the app manifest
embedded in `repo.json`. CI publishes it with every release for the central webOS Homebrew repository's
`manifestUrl`, using `https://github.com/ecklf/lg-luma/releases/latest/download/com.ecklf.luma.manifest.json`.
This standalone manifest is not a replacement for the custom repository's `repo.json` feed.

Key modules: `state.rs` focus/preferences, `view.rs` geometry, `renderer.rs` GPU caches/draws,
`font.rs` lazy metrics/outlines, `vector.rs` GPU mesh upload, `platform.rs` worker/inventory,
`luna.rs` LS2, `weather*.rs` scheduling/HTTPS/cache, `storage.rs` atomic JSON, and `main.rs` SDL loop.

### Home-key routing on webOS 5/6 (#109)

`home.sh status` reports the selected `homeId` and installed Home candidates. `mounted`,
`enabled` and `bootHook` describe integration files, not a successful remote Home-key test;
`homeKeyVerified` therefore remains `null` (unknown). LG Home can be an overlay, so foreground app
identity alone is not sufficient evidence that Luma rendered or received the Home key.

If diagnostics on the affected TV establish that Home opens `com.webos.app.fullhome`, disable
existing takeover first, then explicitly select that target:

```sh
sh /var/lib/luma-home/home.sh disable
sh /media/developer/apps/usr/palm/applications/com.ecklf.luma/home.sh enable /media/developer/apps/usr/palm/applications/com.ecklf.luma com.webos.app.fullhome
```

Use the installed package directory on production installations. The selected target is saved
for boot, package reapply and restore; no input remapping or Linux key-code assumption is used.
The original `home` target remains the default. Press Home from another app to verify, then test
disable restores LG's dashboard. This is a targeted compatibility option, not confirmation of
the unreported cause of #109. The reporter's device still needs to establish which Home app
receives the key. Do not infer support for webOS 4 from this option.

### Paired browser settings

On the TV, Device Pairing opens with **Pair a device** focused. Device rows and the revoke-all
control appear only when at least one device is paired.

In the browser's Widgets section, **Add** opens a native picker. Choosing a widget highlights
valid positions. Selecting a cell adds it. **Reset** asks before restoring the default widgets and
positions, keeping their configuration. Background thumbnails reserve their 16:9 slot while loading.

`src/web-access.rs` serves `assets/web-access/` on port 8787 only when enabled. The TV owns
pairing and device management. The HTTP transport is unencrypted and intended for trusted
networks. `web-devices.json` stores device IDs, key hashes, pairing and activity times and the
last peer IP. Activity is checkpointed hourly or on address changes to limit flash writes.
After a restart, saved entries show re-pairing guidance until the browser presents a valid
cookie. An authenticated settings load renews the HttpOnly cookie. The TV cannot identify
a browser by its name or IP when the cookie is missing.
Keys expire after 90 days of inactivity. Revocation commits the new list before reporting
success, closes matching sockets and invalidates queued work. Disabling access invalidates the
current session generation without deleting device records. Wallpaper uploads are serialized
and recheck authorization before committing. The settings API omits saved webhook URLs.

The live preview renders Luma scenes on SDL. While Luma is behind another app, connected
Full Control selects display capture instead. A paired HTTP worker invokes the native helper's
fixed `capture-display` operation through Homebrew's root exec, or directly for already-root Luma.
The helper calls `com.webos.service.capture/executeOneShot` with `DISPLAY`, `JPG`, 1024×576.
Each capture uses a newly created random 0700 directory under `/tmp`, removed after reading or
failure, with a 512 KiB JPEG limit and bounded service/process deadlines. Pixel data is not logged.
The worker validates JPEG dimensions and serves the original JPEG without decoding/re-encoding.
Paired clients share one serialized cache, at most one display snapshot per second, with no
capture work when nobody requests the preview. This is not full-motion video or audio streaming.
The SDL thread rechecks foreground/privacy and Full Control before and after the service call.
Revocation and disable are checked again before delivering display pixels. Returning to Luma
discards an in-flight display snapshot. Capture failures produce 503 and a bounded diagnostic
in the information dialog, not a fake Home picture. Protected video may be black or unavailable.
Without Full Control, background previews retain the existing Luma Home fallback.
The reporter's C5/webOS 26 returned a successful 1024×576 capture response manually, but that
alone does not verify its image contents or the integrated preview.
Paired clients share a 1024×576 JPEG cache; the SDL thread checks the Luma scene fingerprint and captures
changed frames, and a worker encodes them. Remote keys and Luma-only taps are handled directly on the SDL
thread after authorization. Pairing codes, shortcut URLs, upload codes and app uninstall
confirmation stay out of the preview. Device settings are reachable with whole-TV control.

Whole-TV control is a separate opt-in shared by all paired browsers. `src/tv-remote.rs` uses
the TV's SSAP service on secure loopback port 3001 first, with plain port 3000 as a fallback
for older firmware, saving its client key next to preferences. The pointer socket stays on the
selected local transport even if the TV returns a LAN host in its URL. The loopback-only TLS
client accepts LG's private/self-signed certificate but still verifies handshake signatures.
This private TLS configuration is not used by weather or any other HTTP client. Explicit pairing
denial or an already-shown Allow prompt stops transport fallback. Failed connection logs identify
both attempted endpoints instead of implying that the TV permanently lacks the feature. The
worker checks the original device authorization before sending commands, including after a
reconnect. The sleep timer belongs to the device that set it and is cancelled on revocation
or when web access or whole-TV control is disabled. Desktop tests use mock sockets, including
self-signed TLS 1.2/1.3, the Allow prompt, legacy fallback and authorization refusal. Verify the
real LG prompt and control in another app manually on the TV. Display capture is a separate
privileged helper operation, not an SSAP request, and cannot bypass protected video restrictions.
Control WebSocket upgrades first send `Origin: http://localhost` for the
native on-device client. The gateway source supplied from an LG C5 running webOS 26 explicitly
allows HTTP(S) localhost origins but blocks `Origin: null` from local clients; an absent header
also produced `1008: invalid origin` on that TV. This does not replace SSAP registration or the
owner's Allow prompt. Compatibility with the source policy is not proof of successful TV pairing.
If the gateway closes with `1008: invalid origin` before any registration reply, retry with
`Origin: file://`, then omit the header as a native WebSocket client, and finally send the literal
`Origin: null` used by opaque-origin LG browser clients if the same rejection recurs. Each mode is
tried once per loopback transport per connection attempt. Use the accepted mode for the pointer
socket too. A prompt or denial stops fallback. Connection failures report each attempted origin
with its result, including when a later upgrade fails.
When testing a manually installed update with executable Home takeover,
cold boot the TV so the bind mount picks up the new executable before checking the Allow prompt.
The user-facing switches are **Remote Access** and **Full Control** on both native and companion
settings. Preference/API keys remain `web_access` and `tv_remote`. When Full Control fails, the
top-right information dialog shows a bounded diagnostic with connection/registration/pointer
stages and attempted local endpoints, plus WebSocket close codes and reasons when provided by
the TV. Saved client keys and terminal control codes are removed
before diagnostics reach the page or logs. Connection errors clear when disabled or connected.
The paired information dialog also shows the running binary's version and build revision,
plus executable and preferences paths on a TV using standard storage. Full Control status polls
refresh that identity with the error, so both describe the same responding process. Compare these
after opening Home and TV Inputs to identify which process serves the page. Only paired requests
can fetch these details.

The mobile guide uses local storage for dismissal only. The manifest starts at `/`, without
the pairing fragment or credentials. The 180, 192 and 512 px PNG icons for mobile launchers
are rendered from `assets/app-icon.svg` on `#101214`. Standalone mode depends on the browser,
especially over HTTP. The shortcut still needs a connection to the TV.

`cargo test --locked web_access` exercises the service on loopback. `pnpm screenshots --web`
captures the device list and pairing dialog with isolated sample data and a loopback listener.

### Native TV helper

The `tv-helper/` workspace crate ports the former `tv/*.cjs` operations. Its `luma-helper` binary
contains no GUI initialization, SDL dependency or persistent service. Manifest-based Home staging
copies the static splash from the installed package without reading preferences. Normal jailed launches
retain Homebrew Channel as the privilege boundary, executing the installed helper with individually
quoted arguments. The helper retains bounded file reads, combined stdout/stderr caps, timeouts,
protected application IDs and completion-based uninstall replies. `luna-send` is still used for
root-side LS2 operations; Node is no longer required by these helpers or by `tv/self-update.sh`,
which reads its two JSON fields with POSIX tools.

`home.sh` retains its explicit confirmation and filesystem lock. Enabling Home copies both that
script and the native helper into `/var/lib/luma-home`, so recovery remains available after the
source package is removed. When upgrading an existing integration from the interpreter helper,
run the packaged `home.sh enable` again to replace its copied recovery/boot files. Configurations
from the former scripts keep their method, installation and original stock manifest. Both `home`
and `fullhome` executable targets are supported; the latter requires matching native lifecycle
support from #142. Manifest takeover remains limited to webOS
10/11. The optional `tv-input` subcommand registers Luma in LG's input picker, verifies the
registration and rolls back an unlisted add. **Settings → System → Show as TV input (older webOS versions)** runs it
on the platform worker through Homebrew Channel's root service. Registration is explicit and
requires the packaged `supportGIP` manifest flag; firmware-specific last-input startup remains
experimental.

On webOS 5/6 the helper also installs the early cold-boot start: `enable` copies `luma-early`,
writes its four LS2 definitions, rescans, and appends `home-filter.js` (with the selected Home
target and the input policy written into the copy) to LG's key-filter chain, all best effort.
The filter creates no compositor UI. The former cold-boot logo/spinner and `loading-screen`
command were removed after reports of alternating LG/Luma logos and unwanted QuickStart+ logos
(#444). Re-enabling takeover from the updated package replaces the copied filter and removes its
legacy `boot-logo.png` and `no-loading-screen` files. Reboot afterward to clear the old QML context.
Early mounting, bounded launch retries and the optional input policy remain unchanged.
`startup-home on|off` and `unpin` save, pin and restore EIM's `lastinput` and `lastInputApp` for
the selected target. The `early` and `pin` paths stay in `home.sh`, so they run before the helper
during a cold boot. `disable` removes the early start and restores the inputs even when single
cleanup steps fail.

The former VM tests for interpreter code are replaced by filesystem and service fixtures in
`tv-helper/src/tests.rs`. They do not call a TV, real LS2 service or network. Host helper executables
reject TV operations; only ARM webOS builds can perform them. Use `cargo test -p luma-tv-helper`
for focused checks. The workspace tests include the helper, and ARM builds/package verification
require both native binaries with executable permissions. `tests/home-wrapper.test.mjs` runs
`home.sh` itself through absolute and relative boot-hook symlinks in a temporary root, so the copied
helper is found beside the script's target rather than the `init.d` link.

On an LG 49UN71006LB running webOS 5.6.2, a manual comparison of the same Homebrew Channel icon
request returned identical image bytes. Measured from a TV-local parent process around each
complete child invocation (startup, file reads, JSON/hex output and exit), the old Node 8.12.0
helper took a median 2.588 seconds over three samples; the native ARM helper took 0.0128 seconds
over seven samples (range 0.0120–0.0208 seconds). This is about 203 times faster for that helper
invocation, saving about 2.575 seconds. It excludes Homebrew transport and is not a measurement of
the full launcher startup or every helper operation. No memory-usage comparison was made.

Manual verification on that TV covered native package installation, Home enable/disable, the
actual HOME button from YouTube, explicit fullhome launch and normal-tile redirect, splash
synchronization, copied recovery files, protected uninstall rejection, and complete removal of a
new disposable test app through status 31. The previous build, preferences and integration policy
were restored after testing. Manifest takeover on webOS 10/11 is covered by fixtures, but was not
tested on hardware in this run; standby and cold boot were not tested.

## Button Mapper

The TV and paired page use separate instances of the editor from
[magic-mapper-runtime](https://crates.io/crates/magic-mapper-runtime). A bounded worker
sends requests to `luma-helper button-mapper` through Homebrew Channel. The helper accepts
one base64-encoded JSON request and refuses uninstall. The companion receives only the
current menu and sends commands for that menu revision. Desktop previews share an
in-memory store and never run mapped actions.

The paired remote can browse the TV’s Remote overview and return to the sidebar with Back.
When this page has focus, Luma handles navigation locally even with Full Control so a forwarded
OK or arrow cannot activate a mapper action. Use the paired Settings editor to change mappings.
The TV’s capture prompts, editors and confirmations stay out of the live preview and do not
accept paired remote input. Full Control still routes keys to other foreground apps.

On a fresh install the helper adds the default App Switcher binding and returns
`firstSetup`. The editor queues discovery immediately. Existing configurations,
migrations and restarts skip this step.

The shared runtime listens for Bluetooth and infrared presses by default, including
**Open Luma with**. Both receivers use the same mapping for a given key code. The
runtime filters duplicate reports before discovery and app rules. If the infrared
receiver is unavailable, Bluetooth keeps working.

The helper returns the capture ID when the mapper is ready. Only then does Luma
prompt for a press. The same worker collects the result using that ID. A press
that finishes before the first poll goes straight to the editor.

OK during discovery opens **Choose by name** with OK selected. Back cancels.
A timeout, missing remote, busy receiver or unsupported key offers retry and manual selection.
Selecting an app saves the current gesture or app rule. **Restore default action**
removes the mapping. Configurable actions retain separate save and test controls.

**Reset to defaults** in Remote → Settings requires a separate confirmation on either device.
The paired command identifies only the current menu revision and reset row. Under the helper
lock, Luma checks ownership and compares the current mapping digest, pointer and IR input
settings with the confirmed snapshot. A mismatch refreshes the editor without replaying the
reset. Reset clears all mappings (including launcher and overlay shortcuts) and turns the
pointer on. It preserves any receiver override, the boot hook and the exported `mappings.json`.

The runtime identifies legacy startup scripts and Python mapper processes. The helper
checks file ownership, validates any saved scripts and decides whether Luma can start.

`Status` checks remote ownership under the helper lock. An existing native or legacy
mapper returns a conflict instead of opening its controller. **Check again** requests a
fresh status after the user uninstalls the other mapper. A session-only conflict requires
a full TV restart. While the standalone package is installed, the helper withholds startup
actions and rejects earlier confirmations. After uninstall, **Disable at startup** appears
only when the helper can move the leftover scripts. Both interfaces show the affected
filenames before confirmation. The helper checks their SHA-256 fingerprint under the lock
and moves the scripts to a private backup directory. It never runs them.

For a single recognized `start_magic_mapper` or `inputhook` script, the Remote page uses
the runtime's confirmed startup actions. The runtime keeps the file in
`/var/lib/webosbrew/magic-mapper/paused-startup`. Luma records the filename and boot ID
in `/var/lib/webosbrew/luma-shortcut/shared-pause.json` so it can require a full restart
before taking over. Both the TV and paired device use the same helper. A rejected
runtime check leaves the script in place. If a different controller restores the
script and its installer removes it, Luma can retire the pause record after a reboot.
It keeps the runtime's inspection guard until the record is removed. An occupied
path, a remaining backup or a failed inspection prevents cleanup.

Luma retains grouped transfers and backups from previous versions. Unrecognized
versions at reserved mapper paths stay backed up for manual review and cannot be
re-enabled by Luma.
If Luma’s mapper failed to start, its recovery controls are on the Remote page itself.

`pnpm screenshots --remote` captures setup, existing-mapper, running, inactive, discovery,
restart-required and unknown-hook states using desktop-only `LUMA_TEST_MAPPER` fixtures.
**Map button** waits for a key. Desktop previews accept arrows, Return, digits,
R/G/Y/B or F1–F4 for color keys, Escape to cancel, or a scripted `button:blue` press.
TV captures use the helper, not the desktop key mapping.

Both app pickers use the launcher's visible inventory, including favorites and Live TV.
Only launch targets include Luma. Filtering affects new choices and leaves stored rules
intact. Each nested picker keeps its own search. The companion filters locally so the
original revision and row index still identify the action on the TV.

## Remote button shortcut

The TV helper uses [magic-mapper-webos](https://crates.io/crates/magic-mapper-webos) from crates.io.
The TV needs only Luma. The helper also accepts `shortcut-setting diagnose`, `pause-python`, `pause-inputhook`, `pause-both` and
`restore` to check and manage known legacy startup scripts. Backups stay outside
`init.d` in `/var/lib/webosbrew/luma-shortcut/paused`. The `restore` command also handles
a single runtime backup recorded by Luma.

The TV and paired **Settings → Remote** panels show **Open Luma with**, **Open App Switcher with**,
**Open Quick Settings with** and **Open Advanced Settings with** only while the built-in mapper
is running. On the TV, OK or a click returns to the originating row once the mapper confirms the
save. Conflicts leave the picker open. Status reads, paired edits and replies from an earlier visit
must not close the current picker.

The overlay pickers edit separate `launch_app` actions with `params: {"lumaSwitcher":true}`,
`params: {"lumaQuickSettings":true}` or `params: {"lumaAdvancedSettings":true}`.
The helper checks the previous binding and rejects occupied gestures before saving.
Quick and Advanced Settings default to Off. All three overlay pickers offer Settings
and Inputs (`code_241`). Single Back stays reserved for navigation.
For **Open Luma with**, both interfaces use the same button list and call
`luma-helper shortcut-setting status|off|BUTTON` through Homebrew Channel. This setting
belongs to the TV and stays out of preference imports. **Off** clears the shortcut, not
the mapper’s `66-luma-shortcut` boot hook. Choose **Remote → Settings → Disable mapper** before
testing foreground commands. Keep legacy shortcut migration tests in sync with the hook format.

The optional `luma-helper shortcut MODE BUTTON` process reads 16-byte ARM32 Linux input events.
It discovers devices through sysfs after each disconnect. The button codes and replay choices
follow [Magic Mapper](https://github.com/andrewfraley/magic_mapper). Launch requests target
only `com.ecklf.luma` and run on a separate worker so the input loop never waits for Luna.

- `hold` measures kernel timestamps on `LGE M-RCU - Builtin [0]` without grabbing the remote.
- `replace` grabs that device. `replace-ir` grabs `LGE RCU` instead.
  `replace-both` uses both sources. All three suppress the selected
  button's press, repeats and release. A press requests one launch. Other events pass through
  `LGE M-RCU - Builtin [2]` or, if missing, `[1]`. On internal webOS 10 and newer the helper
  requires `[1]` because replaying Back through `[2]` can exit apps.
- The helper opens the output before grabbing input. Input loss, queue overflow or a failed
  write closes the descriptors and releases the grab before retrying. Stopping the helper
  releases the grab immediately.

Run `cargo test --locked -p luma-tv-helper shortcut` for fixture coverage. For manual TV
verification, follow the README foreground instructions. Check a tap, repeats, Back, volume,
pointer and wheel while another app is open. Verify the original button after Ctrl+C.
Test cold boot separately if using the hook.
