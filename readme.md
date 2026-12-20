# Luma

A native launcher for rooted LG webOS TVs, inspired by Apple TV.

https://github.com/user-attachments/assets/b2abf2c3-0fca-4091-ab95-ce2d944cd687

<details>
<summary>Screenshots</summary>

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/home.png" alt="Luma native Home screen, desktop preview">
    </td>
    <td width="50%" align="center">
      <img src="docs/apps.png" alt="Luma native app library, desktop preview">
    </td>
  </tr>
  <tr>
    <td width="50%" align="center">
      <img src="docs/settings.png" alt="Luma native General settings, desktop preview">
    </td>
    <td width="50%" align="center">
      <img src="docs/inputs.png" alt="Luma native input pills, desktop preview">
    </td>
  </tr>
</table>

</details>

## Features

- Pin favorites, organize apps and switch between recent apps.
- Arrange weather, stock and crypto widgets on Home.
- Build [Lua widgets](WIDGETS.md) with selectable sizes, settings, images and forecasts.
- [Find stocks, funds and indices](#find-a-stock) by name or symbol.
- Upload photos and rotate them as backgrounds.
- [Remap buttons](#remap-buttons) on your remote to launch apps or run actions.
- Rename TV inputs and change their icons.
- Trigger webhooks with [Invoke Endpoint widgets](#invoke-endpoint-widgets).
- [Pair a phone or computer](#device-pairing-web-access) to control your TV and adjust Luma settings.
- [Share guest Wi-Fi with a QR code](#control-center-and-guest-wi-fi).
- Connect Jellyfin on the TV to browse Continue Watching, Next Up and Recently Added rows before the Apps grid, and open items directly in your preferred compatible playback app or choose another with clear playback-capability chips.
- Update Luma from Settings.

Available in 19 languages.

## Compatibility

> [!NOTE]
> Luma should start on any TV running webOS 4 or newer. The following configurations have been
> reported working by the community.

<details>
<summary>webOS 4</summary>

| TV                                                                              | Model identifier | Home Chooser | Home (old takeover)  |
| ------------------------------------------------------------------------------- | ---------------- | ------------ | -------------------- |
| [LG B8](https://github.com/ecklf/lg-luma/issues/338)                            | `OLED55B8PLA`    | ✅           | Unknown              |
| [LG B9](https://github.com/ecklf/lg-luma/issues/172)                            | `OLED55B9PLA`    | ✅           | Unknown              |
| [LG C8](https://github.com/ecklf/lg-luma/issues/216)                            | `OLED65C8*`      | ✅           | ❌                   |
| LG C9                                                                           | `OLED65C97LA`    | ✅           | Unknown              |
| [LG C9](https://github.com/ecklf/lg-luma/issues/189)                            | `OLED65C9PLA`    | ✅           | ❌                   |
| LG UM7450                                                                       | `UM74507LA`      | ✅           | ❌                   |
| [LG UM7600](https://github.com/ecklf/lg-luma/issues/98#issuecomment-6504239681) | `65UM7600PTA`    | ✅           | Patched scripts only |

</details>

<details>
<summary>webOS 5</summary>

| TV                                                                           | Model identifier | Home Chooser | Home (old takeover) |
| ---------------------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG CX](https://github.com/ecklf/lg-luma/issues/109#issuecomment-6558898333) | `OLED55CXAUA`    | ✅           | ✅                  |
| [LG GX](https://github.com/ecklf/lg-luma/issues/205)                         | `OLED65GXPUA`    | ✅           | ✅                  |
| LG UN7100                                                                    | `49UN71006LB`    | ✅           | ✅                  |

</details>

<details>
<summary>webOS 6</summary>

| TV                                                            | Model identifier | Home Chooser                                               | Home (old takeover)  |
| ------------------------------------------------------------- | ---------------- | ---------------------------------------------------------- | -------------------- |
| LG B1                                                         | `OLED65B19LA`    | ✅                                                         | ✅                   |
| LG C1                                                         | `OLED48C1KNB`    | ✅                                                         | ✅                   |
| [LG C1](https://github.com/ecklf/lg-luma/issues/208)          | `OLED65C15LA`    | ✅                                                         | ✅, startup caveat   |
| [LG C1, 65-inch](https://github.com/ecklf/lg-luma/issues/407) | `OLED65C1*`      | [✅, caveats](https://github.com/ecklf/lg-luma/issues/407) | ✅                   |
| [LG G1](https://github.com/ecklf/lg-luma/issues/125)          | `OLED65G13LA`    | ✅                                                         | ✅, cold-boot caveat |
| LG G1                                                         | `OLED65G1RLA`    | ✅                                                         | ✅                   |
| [LG NANO77](https://github.com/ecklf/lg-luma/issues/399)      | `50NANO773PA`    | ✅, 0.2.0 failed                                           | ✅                   |
| LG UP8000                                                     | `86UP80009LA`    | ✅                                                         | Unknown              |

</details>

<details>
<summary>webOS 22 (7.x)</summary>

| TV / monitor                                                                     | Model identifier | Home Chooser | Home (old takeover) |
| -------------------------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG SQ700S](https://github.com/ecklf/lg-luma/issues/181#issuecomment-6530301629) | `43SQ700S-WB`    | ✅           | ❌                  |

</details>

<details>
<summary>webOS 23 (8.x)</summary>

| TV / monitor                                            | Model identifier | Home Chooser | Home (old takeover) |
| ------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG SR50F](https://github.com/ecklf/lg-luma/issues/181) | `32SR50F`        | ✅           | ❌                  |

</details>

<details>
<summary>webOS 24</summary>

| TV        | Model identifier | Home Chooser | Home (old takeover) |
| --------- | ---------------- | ------------ | ------------------- |
| LG G4     | `OLED65G46LA`    | ✅           | ✅                  |
| LG B2     | `OLED65B29LA`    | ✅           | ✅                  |
| LG QNED81 | `50QNED816RE`    | ✅           | ✅                  |

</details>

<details>
<summary>webOS 25</summary>

| TV                                                                          | Model identifier | Home Chooser | Home (old takeover) |
| --------------------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| LG B5                                                                       | `OLED77B5PUA`    | ✅           | ✅                  |
| LG C2                                                                       | `OLED42C2PSA`    | ✅           | ✅                  |
| LG C2                                                                       | `OLED65C2*`      | ✅           | Unknown             |
| LG C2                                                                       | `OLED77C2*`      | ✅           | Unknown             |
| [LG C3](https://github.com/ecklf/lg-luma/issues/79#issuecomment-6933087969) | `OLED48C34LA`    | ✅           | ✅                  |
| LG C4                                                                       | `OLED42C4*`      | ✅           | ✅                  |
| LG G3                                                                       | `OLED??G3*`      | ✅           | Unknown             |
| [LG G4](https://github.com/ecklf/lg-luma/issues/156)                        | `OLED77G48LW`    | ✅           | ✅, preload caveat  |
| LG NANO77                                                                   | `55NANO776RA`    | ✅           | ✅                  |
| LG QNED86                                                                   | `55QNED86T6A`    | ✅           | Unknown             |
| LG UT8050                                                                   | `50UT8050*`      | ✅           | ✅                  |

</details>

<details>
<summary>webOS 26</summary>

| TV                                                                          | Model identifier      | Home Chooser | Home (old takeover)                               |
| --------------------------------------------------------------------------- | --------------------- | ------------ | ------------------------------------------------- |
| LG C2                                                                       | `OLED65C2PSA`         | ✅           | ✅                                                |
| LG C3                                                                       | `OLED65C31LA`         | ✅           | ✅                                                |
| LG C3                                                                       | `OLED65C36LC`         | ✅           | ✅                                                |
| LG C4                                                                       | `OLED77C44LA`         | ✅           | ✅                                                |
| LG C5                                                                       | `OLED55C57LA`         | ✅           | ✅                                                |
| LG C5                                                                       | `OLED55C5PSA`         | ✅           | Unknown                                           |
| LG C6                                                                       | `OLED65C6*`           | ✅           | [✅](https://github.com/ecklf/lg-luma/issues/170) |
| LG C6                                                                       | `OLED77C6*`           | ✅           | ✅                                                |
| [LG G5](https://github.com/ecklf/lg-luma/issues/79#issuecomment-6600879821) | `OLED65G57LW`         | ✅           | ✅                                                |
| LG G5                                                                       | `OLED83G5WUA.BUSYDJR` | ✅           | ✅                                                |
| LG G5                                                                       | `OLED77G5WUA.DUSQLJR` | ✅           | ✅                                                |

</details>

<details>
<summary>webOS version not reported</summary>

| TV                                                            | Model identifier | Home Chooser | Home (old takeover) |
| ------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG G6, 65-inch](https://github.com/ecklf/lg-luma/issues/410) | Not reported     | Unknown      | Unknown             |

</details>

## Installation

> [!IMPORTANT]
> Enabling **Quick Start+** (if available) is recommended.

### Homebrew Channel

Open Homebrew Channel, find **Luma** in the default
[webOS Homebrew apps repository](https://github.com/webosbrew/apps-repo), and select **Install**.
No custom repository needs to be added manually.

### SSH

On your computer, replace `TV_IP`:

```sh
scp -O dist/com.ecklf.luma_3.24.0_arm.ipk root@TV_IP:/tmp/luma.ipk
ssh root@TV_IP
```

In the TV's root shell:

```sh
luna-send -i luna://com.webos.appInstallService/dev/install \
  '{"id":"com.ecklf.luma","ipkUrl":"/tmp/luma.ipk","subscribe":true}'
```

## Replacing LG Home

### Home Chooser

[Home Chooser](https://github.com/webosbrew/home-chooser/) is the recommended way to override
your default Home application.

> [!IMPORTANT]
> Disable any previous takeover, autostart or Home-key mapping **before selecting Luma in
> Home Chooser**. See the **Old methods** block below for disable instructions.

1. Install Home Chooser from Homebrew Channel and open it once to finish its root setup.
2. Install or update Luma, then open Home Chooser, select **Luma**, and confirm. Press Home to try it.

<details>
<summary>Old methods</summary>

### Takeover Method

> [!NOTE]
> Takeover is supported on **webOS 5, 6, 24, 25 and 26**.\
> On 5, 6 and 24 it replaces the Home executable; on 25 and 26 it mounts Luma's Home app.\
> The takeover does not delete LG Home: it remains underneath a temporary mount, which is cleared by
> a reboot. If Luma is uninstalled first, LG Home returns on reboot, but the separate takeover boot
> hook remains and logs an error because it can no longer find Luma. No TV reset is needed. For
> clean removal, disable takeover before uninstalling.

Install Luma and verify that it opens normally. Disable any Home-button mapping in
[LG Input Hook](https://github.com/Simon34545/lginputhook) (remove its Home-key action) and any
other Home replacement, then run in the TV's root SSH shell:

If you enabled Lumas autostart method earlier, disable it first:

```sh
APP=/media/developer/apps/usr/palm/applications/com.ecklf.luma
sh "$APP/autostart.sh" disable
```

To enable the takeover run:

```sh
APP=/media/developer/apps/usr/palm/applications/com.ecklf.luma
sh "$APP/home.sh" enable
```

To see the status or disable the home override use:

```sh
sh /var/lib/luma-home/home.sh status
sh /var/lib/luma-home/home.sh disable
```

`restore` is an alias for `disable`.

Boot log: `/var/lib/luma-home/boot.log`. See the
[development guide](development.md#optional-native-home-integration) for implementation details.

<details>
<summary>Method for webOS 5 / 6 / 24</summary>

On **webOS 5, 6 and 24**, SAM cannot reread a mounted Home manifest, so `home.sh enable` instead
bind-mounts Luma's executable over LG's `/usr/bin/com.webos.app.home`. LG's Home manifest stays
in place and Luma registers with SAM itself, so the Home key brings the running Luma back instead
of restarting it. The commands and the cold-boot hook are the same.

webOS 24 belongs here rather than with 25/26 because its SAM has no `releaseBlockSystemApp`, so a
mounted Home manifest is never reread and the manifest method fails on that missing method.

On webOS 5/6, a cold boot opens Luma at about 20 s instead of after the Homebrew hook (~50 s or
later). The Homebrew hooks start late, but LG's service hub reads `/var/luna-service2` at
`core-boot-done`. `home.sh enable` therefore also registers a small root helper there
(`com.webos.service.lumahome`, a copy of the package's `luma-early` in `/var/lib/luma-home`) and adds
a compositor key filter (`home-filter.js`) to LG's chain. While the TV boots, the filter asks the
helper to mount Luma and then opens Home. If this fails, the cold-boot hook mounts Luma as before.
Keys pass through the filter unchanged, and `home.sh disable` removes both. The early-boot timing
has not been verified on webOS 24.

On webOS 5/6, Home takeover preserves the TV's input policy. An experimental
[power-on and Back/Exit policy](#optional-power-on-and-backexit-policy-webos-56) can open Luma
instead of the last input; tested on webOS 5.6.2 only, not verified on webOS 24.

The key filter does not draw a boot logo or spinner. LG controls the boot display until Luma's
window opens. After updating an existing takeover installation, rerun the updated package's
`home.sh enable` to replace the copied filter, then reboot to clear its old compositor context.
The former `loading-screen` command is no longer available.

</details>

<details>
<summary>Method for webOS 25 / 26</summary>

Mounts Luma over the system Home app and reapplies the mount at cold boot. The launch splash
uses a centered Luma logo on a dark-gray background, independent of your selected wallpaper.
Normal app launches and staged Home launches use the same static image, with no runtime splash updates.
LG Home's original files remain underneath, using the same approach as
[Glasshouse Home](https://github.com/rorygallagher2024/glasshouse/blob/main/server/lib/home-takeover.js).

</details>

### Autostart Method

Open Luma 25 seconds after a full cold boot. Run in the TV's root SSH shell:

```sh
sh /media/developer/apps/usr/palm/applications/com.ecklf.luma/autostart.sh enable
```

Use this when takeover is disabled. It launches Luma as a regular app and does not remap the Home button.

Disable before enabling takeover or uninstalling Luma:

```sh
sh /media/developer/apps/usr/palm/applications/com.ecklf.luma/autostart.sh disable
```

### Optional power-on and Back/Exit policy (webOS 5/6)

Requires executable Home takeover; this command is not supported on webOS 25/26's manifest method.
On webOS 25, LG provides **Settings → General → System → Additional Settings → Home Settings →
Power On Screen → Home** for startup selection ([LG guide](https://www.lg.com/us/support/help-library/lg-tv-choosing-your-power-on-screen--20154629491064)).
That setting does not configure Back/Exit behavior or guarantee Luma launches after takeover.

Home takeover alone preserves the TV's input policy. After enabling Home takeover, owners who
want Luma instead of the last TV input at power-on and after leaving apps can explicitly run:

```sh
sh /var/lib/luma-home/home.sh startup-home on
# Restore the saved power-on and Back/Exit input while keeping Home takeover:
sh /var/lib/luma-home/home.sh startup-home off
```

Select the desired fallback TV input before opting in. This experimental policy pins EIM's
last-input file read-only; tested on webOS 5.6.2 only. Disabling takeover also restores the saved
input. Existing draft installations without a saved prior setting use the input recorded in
EIM's `appId` as their migration fallback.

### Invoke Endpoint widgets

Open **Settings → Widgets → Add widget → Invoke Endpoint**. Set a name, URL,
request method (POST or GET) and icon, then save. On Home, highlight the 1×1
widget and press **OK** to send the request once. To edit it, select the widget
in the Settings grid and choose **Configure**.

Use the same **Add widget → Invoke Endpoint** menu on a paired device, or select
**Edit on phone or computer** in the TV's endpoint editor to scan a QR code.
Removing a widget from Home keeps its configuration under **Invoke Endpoint**.
Old app-style shortcuts are not
imported. Recreate any you want to keep as Invoke Endpoint widgets.

### Remote button shortcut (experimental)

Once you [set up the mapper](#remap-buttons), open **Settings → Remote → Open Luma with** on the TV
or a paired device. Choose Home, a color button or a spare app button to open Luma
with one press. Home keeps its usual action unless you explicitly select it. Choose
another button if one is already in use.

Choose **Off** to restore the button’s usual action without stopping the mapper.
Choose **Remote → Settings → Disable mapper** before uninstalling Luma or
setting up a standalone mapper.

#### Test other buttons from a root shell

On an LG C3 (webOS 10.3.1), `replace-both red` opened Luma from simulated presses on
both Bluetooth and infrared input devices, including three rapid relaunches. On webOS 10,
the helper waits for a new Luma process to reach 3.2 seconds of uptime before requesting
another launch. If another app takes focus during the wait, the helper drops the request.

Stop any other remapper first. Run one of these commands from Luma's installation directory.

```sh
cd /media/developer/apps/usr/palm/applications/com.ecklf.luma
./luma-helper shortcut replace netflix
```

Wait for `Luma shortcut ready`, then press **Netflix**. Check that Back, volume and navigation
still work. Press Ctrl+C to restore the button. The command makes no permanent changes.

- `replace netflix` takes exclusive control of the Bluetooth Magic Remote. It sends the other
  buttons back to the TV. To use the infrared receiver instead, try `replace-ir netflix`.
- Use `replace-both netflix` for Bluetooth and infrared together. The Bluetooth input is
  required. The helper also listens to infrared when the receiver is available.
- Replacement supports all 54 Magic Mapper button names, including `netflix`, `prime`, `disney`,
  `lg-channels`, `rakuten`, `sling`, `guide`, `home`, `red`, `green`, `yellow` and `blue`.
  Run `./luma-helper shortcut buttons` for the full list. Button codes vary by remote.
  Leave Home unmapped if you use Home Chooser or Home takeover.
- To keep the original action, try `./luma-helper shortcut hold blue`. Hold a color button
  for at least one second, then release it. This mode listens without taking control.
  The current app still receives the press.

</details>

### TV Input Method

1. Turn on **Settings → System → Show as TV input (older webOS versions)**.
2. Select **Luma** in LG’s input picker.
3. To start in Luma, choose **Last Input** in the TV’s startup settings if available.
4. Switch to HDMI or Live TV before turning this feature off.

## Feature setup

### Remap buttons

1. On the TV or a paired device, open **Settings → Remote**.
2. Select **Set up mapper** to start the mapper now and at boot. Homebrew Channel needs root access.
3. Select **Map button**, then press and release the remote button you want to change.
   Press **OK** while Luma listens to choose a button by name.
4. Choose **Single press**, **Long press** or **Double press**. Each shows its current action.
5. Select **Open an app** and pick an app to save immediately. Select **Undo** beside the button
   name to revert it before any other mapping changes. To edit launch parameters or test the
   action first, choose **Advanced → Open an app with parameters**.

<details>
<summary>App rules, Home Assistant, backups and troubleshooting</summary>

Check the key code before saving, since printed labels vary by region. Keep another way
to navigate before changing navigation buttons. **App rules** let you change what a button
does in specific apps. Without a matching rule, a saved default action runs if present.
Otherwise the button keeps its usual behavior.

For Home Assistant, choose **Devices & automation → Home Assistant** and enter the
webhook URL. A test runs the action immediately after confirmation. Only pair devices
you trust to edit mappings and run actions on your network.

Under **Remote → Settings**, toggle **Magic Remote pointer** or **IR remote input** for the whole TV.
**Backup and restore** saves and loads mappings on the TV.
To keep a copy elsewhere, transfer `/var/lib/webosbrew/magic-mapper/mappings.json`
over SSH. Keep the file private because it can contain webhook URLs and headers.
Use Back to return to Settings.

**Reset to defaults** asks for confirmation before removing all button mappings, including
**Open Luma with**. It turns the Magic Remote pointer on and IR input off. The mapper
stays enabled and your exported backup is kept.

If Magic Mapper is installed, back up your mappings, uninstall it, then return to
**Remote** and select **Check again**. If a previous mapper still starts at boot,
choose **Disable at startup**, review the filenames and confirm. Luma backs up
the scripts without uninstalling apps. **Restore at startup** is available for
eligible legacy backups.

If Luma asks for a restart, fully restart the TV to end the current session.
Standby is not enough. Once the other mapper is gone, choose **Set up mapper**.

Before removing Luma, choose **Remote → Settings → Disable mapper**.
If it failed to start, select **Disable mapper** directly under **Remote**. Both actions remove Luma’s
startup script and normally clear the Open Luma shortcut. During a conflict Luma leaves
the shortcut intact. Other mappings stay saved in either case.

</details>

### Device Pairing (web access)

1. On the TV, open **Settings → Control Center → Device Pairing → Pair a device**.
2. On trusted Wi-Fi, scan the QR code or open the shown address and enter the PIN.
3. Tap **Remote** to control Luma or **Settings** to customize it.
4. To control other apps, enable **Full Control** in **Device Pairing** and approve it on the TV.

Browser pairing and the TV’s Full Control approval are separate. After an update, open
the same TV address in the same browser. If the address changed or the browser lost
its cookie, pair again and remove the old entry from the TV.

On wide screens, **Remote** opens with a live preview on the right. On phones, tap the
monitor button to open a movable preview. Use the same button to hide it. You can still
control the TV without a preview.

The page looks like Luma and covers **General**, **Control Center** (web access, whole-TV control
and Guest Wi-Fi sharing), **Apps** (favorites, their order, hidden apps),
**Inputs** (name, visibility, icon), **Content** (TV-only Jellyfin sign-in with automatic network server discovery, Quick Connect or password, server changes and sign out; the paired page shows status, account when connected, playback default and Home row toggles), **Background** (including adding and deleting your own
photos), **Widgets** (the Home grid, greeting, date, weather and market widgets, shortcut tiles)
and **System** (updates, refresh, icon cache, text rendering and TV input).
Widgets and favorites move by dragging, and removing a photo or favorite can be undone for
a few seconds. Saved webhook URLs stay on the TV. Leave the address blank when editing a
shortcut to keep its existing URL.

### Build a widget with a coding agent

Install the [Luma widget skill](skills/luma-widget/SKILL.md) on your computer in the project where you want to create widgets.
You can copy this command from **Widgets → Lua widgets** on a paired device:

```sh
npx skills add ecklf/lg-luma --skill luma-widget
```

Ask your agent, for example:

> Use the luma-widget skill to build a 2×1 forecast widget for my Open-Meteo mirror.
> Show today's low and high and the next two days. Include sample JSON so I can preview it offline.

On a [paired phone or computer](#device-pairing-web-access), open **Widgets → Lua widgets → Import .lua**.
Choose the generated file, paste the sample JSON and select **Preview**. For a live feed,
enter the URL under **JSON · GET**, then **Save**. Offline widgets need no URL.

Use **Export .lua** to share a script. Choose **Customize a copy** to
[adapt a built-in widget](WIDGETS.md#customize-a-built-in-widget) as a separate Lua widget.

### Control Center and guest Wi-Fi

1. On the TV, open **Settings → Control Center → Guest Wi-Fi**.
2. Enter your guest network name and password, then enable sharing.
3. Select the top-right clock, then **Guest Wi-Fi** to display the QR code.
4. Have guests scan the code to join your network.

## Development

### Setup & Building

From the repository root, with Nix flakes enabled:

```sh
nix develop
pnpm install --frozen-lockfile
pnpm sdk
pnpm run package
```

Run `pnpm sdk` once per checkout. The build finds it automatically, even if you installed it
in the current Nix shell. Set `WEBOS_NDK` only to use a different SDK.

The first native runtime preparation also downloads a
checksum-pinned SDL-webOS library; both downloads are cached under `.build/`.

Output:

```text
dist/com.ecklf.luma_3.24.0_arm.ipk
dist/sha256sums
dist/repo.json
dist/app-icon-large.png
```

Open [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop), connect to the TV's
IP on port **22** as **root**, and install the IPK. Open **Luma** from the TV menu. Homebrew
Channel must be elevated; on webOS 26 use **0.8.0-rc1 or newer** for its `lunabus.query` mapping.

The native package uses **`com.ecklf.luma`**. Preferences are stored in local JSON files
separately for each installation.

Wait for installation success; Ctrl+C closes an ongoing subscription. Fully close and reopen
Luma after updating. The [development guide](development.md#tv-startup-diagnostics) has a jailed
launch command that exposes errors hidden by the normal menu launch.

## Preview

```sh
nix develop
pnpm install --frozen-lockfile
pnpm assets
pnpm dev
```

The desktop preview uses sample inventory and never calls TV services. To manually exercise a
longer app grid:

```sh
pnpm dev --test-extra-apps 120
```

Preview preferences are separate from normal preferences. See [development.md](development.md)
for controls, vector rendering, diagnostics, tests and the source layout.

## License

Luma's code is licensed under [MIT](license).

Third-party icons, fonts, and other assets have their own licenses; see [Attributions](assets/attributions.txt).
