# Luma

A native launcher for rooted LG webOS TVs, inspired by Apple TV.

https://github.com/user-attachments/assets/cae57643-f6b4-47b5-ad7d-0483b32eeb2d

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

- Keep your favorite apps up front, with a customizable app drawer and recent app switching.
- Personalize Home with movable greeting, weather, stock and crypto widgets.
- Use your own photos as backgrounds, with automatic rotation.
- Give TV inputs custom names and icons.
- Create automation shortcuts, set up from your phone or computer.
- [Preview and control Luma from a paired phone or computer](#phone-and-computer-web-access) on your home network.
- Update Luma directly from Settings.

Available in 17 interface languages.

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
scp -O dist/com.ecklf.luma_3.17.0_arm.ipk root@TV_IP:/tmp/luma.ipk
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

### Remote button shortcut (experimental)

Open **Settings → System → Open Luma with** on the TV or a paired device. Choose a color
or a spare app button to open Luma with one press. Choose **Off** to restore the usual action
before uninstalling Luma. This leaves your Home button and Home screen settings alone.

The shortcut requires Homebrew Channel with root access. Luma can run it on its own and
restore it at boot. If native Magic Mapper is already set up, Luma asks it to manage the
button alongside your other mappings. Choose another button if one is already in use.
Turn the shortcut off before setting up Magic Mapper for the first time, then select it again.

If another app controls the remote, select **Check for other mappers** in System.
The check looks for Python Magic Mapper processes, LG Input Hook’s session marker and
both apps’ startup scripts. If no startup script is present, fully restart the TV to end
the current session.
**Disable at startup** saves those scripts and disables all their mappings at the next
full TV restart. Standby is insufficient. After restarting, choose your button in Luma.

To switch back, turn off the shortcut. If you also set up native Magic Mapper, stop it
in its settings. Stopping alone leaves its startup script installed. To keep your saved
mappings, move its `z-magic-mapper` script from `/var/lib/webosbrew/init.d/` to a safe
location outside that folder using a root shell. Do this only for the native script.
Run the check again, choose **Restore at startup**, then fully restart the TV.
Do not restore the Python app's startup script after replacing the app with its native version.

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

### LG Input Hook Method

You can use [LG Input Hook](https://repo.webosbrew.org/apps/org.webosbrew.inputhook/), configure an Execute action with this one-line command:

```sh
/usr/bin/luna-send -n 1 -w 5000 luna://com.webos.service.applicationmanager/launch '{"id":"com.ecklf.luma"}'
```

Test on a spare button first. Disable the mapping in Input Hook to restore normal Home behavior.

</details>

### TV Input Method

Turn on **Settings → System → Show as TV input** to open Luma from LG's input picker,
just like HDMI or Live TV. Select Luma there and, where supported, use the TV's last-input
startup option to return to Luma when the TV turns on without Home takeover. Startup support
depends on your TV's firmware.

This does not automatically change Home Auto Launch, the selected input, or power-on settings.
Select HDMI or Live TV before turning the feature off.

## Device Pairing (web access)

Change Luma from a phone or computer browser instead of the remote. Open
**Settings → Control Center → Device Pairing → Pair a device**, then scan the QR code, or open the
shown address and enter the PIN. A device pairs once; afterwards it opens the page from a bookmark
whenever Luma runs, also while another app is in front.

For a Home Screen shortcut, open the paired page in **Safari** on iPhone or iPad and tap
**Share → Add to Home Screen → Add**. In **Chrome** on Android, open the top-right menu,
choose **Add to Home screen** and confirm. The guide stays available under **System** after
you dismiss it. Depending on the browser, the shortcut may open a normal tab or ask you to
pair again. If the TV’s network address changes, save the new address instead.

The live preview shows Luma. With **Full Control** connected, it also requests snapshots of the
TV display when another app is in front. This uses the TV's capture service at up to one frame per
second, without audio, not a full-motion video stream. Unsupported capture services or insufficient
Homebrew root access produce a preview error, with details in the information dialog. Protected
video may be black or unavailable. Without Full Control, the background preview still shows Luma
Home. Open **Remote** to navigate with the arrows, OK, Back, Home,
Options, a tap on the picture or a computer keyboard. Apps and inputs can be opened directly.
Pairing codes and saved shortcut addresses stay private on the TV.
The web page uses a plain dark background, independent of the TV wallpaper. Its dedicated
**Remote** page is laid out like a handheld remote, with a large directional pad, navigation,
playback and volume controls above the directional pad so it sits within thumb reach on phones.
Four distinct ring segments use directional chevrons. The dark center button selects without an
OK caption. Back, Home, Options, timer and keyboard use icons, with
accessible names and desktop tooltips rather than visible captions. The input icon opens a
dropdown list. Sleep, keyboard and power controls open from their own buttons. Power off still
needs a second confirmation tap.
The screen preview is **hidden by default**. Use the monitor button to show or hide it.
No preview requests start until you enable it, and hiding it stops browser polling. Use the top-right **Remote** button to switch from
settings to the remote, then **Settings** to return. Settings uses a TV-style category sidebar on
large screens and a category select menu on phones, without the remote or preview taking up space.
An enabled preview floats as an in-page picture-in-picture window on phones and desktops.
Drag its titlebar to move it, resize with its corner icon, or close it to stop polling.
Keyboard users can move the focused titlebar with arrows, reset its position with Home,
and close it with Escape. On iPhone and iPad, look for a picture-in-picture icon next to
expand once the first frame arrives. If supported, tap it to try system PiP. If the browser
declines, the in-page preview stays available. Both use the same low-rate snapshots without
audio. iOS may pause updates when Safari is in the background.
The phone remote adapts to the visible screen height. In landscape, the D-pad sits beside
the other controls to keep them in view. Desktop uses a compact handset with roomier rows.
Settings keep their column positions when switching between short and long categories, without
a redundant Settings heading. Keyboard shortcuts remain available
without an on-screen keyboard hint. The top-right information button opens pairing information
and **Unpair this device** in a dialog instead of a persistent footer.
Configuration choices use native select menus, while on/off preferences remain switches.
There is no persistent connected/live status label. A small **Not connected · Reconnect**
action appears in the header only when the connection fails.

**Remote Access** enables the paired browser interface. For control in other apps, turn on
**Full Control** under **Control Center → Device Pairing** on the paired page
or in **Device Pairing** on the TV. Accept the TV’s permission prompt. This gives all paired
browsers access to navigation, volume, mute, play/pause, text input, screen off, a sleep timer
and power off, plus display snapshots in other apps where capture is supported. Tapping the
picture is available only for Luma, not captured apps. Turning off whole-TV control or web access
cancels the timer and stops other-app captures.
Luma tries LG's secure local remote interface first, with a legacy connection for older firmware.
If you see **Connection failed · retrying**, Luma has not connected to that interface yet:
the launcher preview and launcher-only controls can still work independently. This local TLS
connection does not change the browser page's HTTP security described below.

The page looks like Luma and covers **General**, **Control Center** (web access, whole-TV control
and Guest Wi-Fi sharing), **Apps** (favorites, their order, hidden apps),
**Inputs** (name, visibility, icon), **Background** (including adding and deleting your own
photos), **Widgets** (the Home grid, greeting, date, weather and market widgets, shortcut tiles)
and **System** (updates, refresh, icon cache, text rendering and TV input).
Widgets and favorites move by dragging, and removing a photo or favorite can be undone for
a few seconds. Saved webhook URLs stay on the TV. Leave the address blank when editing a
shortcut to keep its existing URL.

The TV shows a notification when a device pairs. In **Device Pairing**, each device shows
when it paired, its last activity and its last IP address. Select a device to remove it immediately,
or choose **Revoke access for all devices**. The browser’s sign-out button removes its own pairing. Access expires
after 90 days without activity. Switching web access off disconnects everyone but keeps pairings.

Web access is off by default. The server answers only on the TV's home network address
(port 8787) and only to private addresses, and refuses other sites' requests. Each paired device
keeps a key in an HttpOnly cookie; the TV stores only its SHA-256 hash and lists the devices so any of
them can be removed. A PIN exists only while the pairing dialog is open, pairs one device, and
locks after five wrong tries until the dialog is opened again.

The page uses plain HTTP, because the TV has no certificate a browser would trust and a
self-signed one would show a warning on every new device. Anyone who can read your home network's
traffic could copy a device's cookie, so use web access only on a network you trust, such as
your own Wi-Fi with a password and no shared guests. If a device may have been exposed, remove it
on the TV; its cookie stops working at once. With **Full Control** on, such a cookie could
also operate the TV and view captured app screens, so leave that switch off unless you use it.

## Control Center and guest Wi-Fi

The top-right clock menu keeps the launcher and TV settings links. Enabling **Device Pairing**
adds an icon-only link shortcut to pairing/device management. Enabling **Guest Wi-Fi** adds an
icon-only person-with-Wi-Fi shortcut. Configure both under **Settings → Control Center**,
directly below General.
The menu uses the rightmost two columns of a four-column grid. Circular, icon-only 1×1
Launcher and Settings tiles sit above Guest Wi-Fi and Device Pairing. Disabled features are
hidden, and a single feature tile stays aligned right.

In **Guest Wi-Fi**, save your guest network name and WPA/WPA2 password, then enable sharing.
Open the person-with-Wi-Fi tile in the top-right Control Center to show the QR dialog.
Settings contains configuration only, not a QR preview. Guests can scan the QR code on the TV
to join. Use **No password (open network)** only if your
network really has no password. This shares an existing network: it does not create a hotspot,
configure your router, or change the TV’s connection. Credentials are stored locally on the TV;
Guest Wi-Fi credentials and QR codes are excluded from paired-device live previews and web settings.
The paired page can toggle sharing, but editing credentials, pairing new devices and managing
other trusted devices remain TV-only. Disabling web access on the page asks for confirmation,
disconnects all browsers and requires re-enabling it on the TV. Anyone
who can see the QR code can join that network. Turning sharing off hides the shortcut and QR
code but keeps the saved credentials.

## Development

### Setup & Building

From the repository root, with Nix flakes enabled:

```sh
nix develop
pnpm install --frozen-lockfile
pnpm sdk
export WEBOS_NDK="$PWD/.build/toolchain/arm-webos-linux-gnueabi_sdk-buildroot"
pnpm run package
```

The first native runtime preparation also downloads a
checksum-pinned SDL-webOS library; both downloads are cached under `.build/`.

Output:

```text
dist/com.ecklf.luma_3.17.0_arm.ipk
dist/sha256sums
dist/repo.json
dist/app-icon-large.png
```

Open [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop), connect to the TV's
IP on port **22** as **root**, and install the IPK. Open **Luma** from the TV menu. Homebrew
Channel must be elevated; on webOS 26 use **0.8.0-rc1 or newer** for its `lunabus.query` mapping.

The native package uses **`com.ecklf.luma`**. Preferences are stored in local JSON files
separately for each installation.

On webOS 4, Luma defaults to full redraw to avoid reported UI flashing on older drivers.
If another TV shows flashing or stale UI regions, a saved `partial_redraw: false` override
is available. See [partial redraw troubleshooting](development.md#partial-redraw) for details.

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

SDL-recognized game controllers can navigate with the D-pad or left stick, select with
Cross / A, go back with Circle / B, and open options with Options / Start. Controller
availability, including PS5 DualSense USB/Bluetooth connections, depends on TV firmware
and the SDL backend and requires verification on your TV.

## License

Luma's code is licensed under [MIT](license).

Third-party icons, fonts, and other assets have their own licenses; see [Attributions](assets/attributions.txt).
