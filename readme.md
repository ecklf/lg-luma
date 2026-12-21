# Luma

A native launcher for rooted LG webOS TVs, inspired by Apple TV.

https://github.com/user-attachments/assets/f61ec048-453e-4837-a9d2-3205254d2a84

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

- **Apps and inputs**
  - Organize apps, pin favorites and customize input names and icons.
  - Jump to a recent app or input without returning to Home. The [App Switcher](#app-switcher)
    opens as a native overlay.
- **Home screen**
  - Upload your photos and rotate them as backgrounds.
  - Use built-in weather, stock and crypto widgets or build your own with the [Lua Widget SDK](WIDGETS.md).
- **Remote and automation**
  - [Remap remote buttons](#remap-buttons) by app and assign actions to single, double or long presses.
  - Trigger webhooks from Home with [Invoke Endpoint widgets](#invoke-endpoint-widgets).
- **Control Center**
  - [Pair a phone or computer](#device-pairing-web-access) to manage Luma. Enable **Full Control**
    to use it as a TV remote with a live preview.
  - [Share guest Wi-Fi](#control-center-and-guest-wi-fi) with an on-screen QR code.

Luma is available in **19 languages**. Find the **in-app updater** under **Settings → System**.

## Compatibility

Luma targets rooted LG TVs running **webOS 4 or newer**. Support for replacing LG Home varies
by model and firmware.

<details>
<summary>Community reports by webOS version and TV model</summary>

### webOS 4

| TV                                                                              | Model identifier | Home Chooser | Home (old takeover)  |
| ------------------------------------------------------------------------------- | ---------------- | ------------ | -------------------- |
| [LG B8](https://github.com/ecklf/lg-luma/issues/338)                            | `OLED55B8PLA`    | ✅           | Unknown              |
| [LG B9](https://github.com/ecklf/lg-luma/issues/172)                            | `OLED55B9PLA`    | ✅           | Unknown              |
| [LG C8](https://github.com/ecklf/lg-luma/issues/216)                            | `OLED65C8*`      | ✅           | ❌                   |
| LG C9                                                                           | `OLED65C97LA`    | ✅           | Unknown              |
| [LG C9](https://github.com/ecklf/lg-luma/issues/189)                            | `OLED65C9PLA`    | ✅           | ❌                   |
| LG UM7450                                                                       | `UM74507LA`      | ✅           | ❌                   |
| [LG UM7600](https://github.com/ecklf/lg-luma/issues/98#issuecomment-6504239681) | `65UM7600PTA`    | ✅           | Patched scripts only |

### webOS 5

| TV                                                                           | Model identifier | Home Chooser | Home (old takeover) |
| ---------------------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG CX](https://github.com/ecklf/lg-luma/issues/109#issuecomment-6558898333) | `OLED55CXAUA`    | ✅           | ✅                  |
| [LG GX](https://github.com/ecklf/lg-luma/issues/205)                         | `OLED65GXPUA`    | ✅           | ✅                  |
| LG UN7100                                                                    | `49UN71006LB`    | ✅           | ✅                  |

### webOS 6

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

### webOS 22 (7.x)

| TV / monitor                                                                     | Model identifier | Home Chooser | Home (old takeover) |
| -------------------------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG SQ700S](https://github.com/ecklf/lg-luma/issues/181#issuecomment-6530301629) | `43SQ700S-WB`    | ✅           | ❌                  |

### webOS 23 (8.x)

| TV / monitor                                            | Model identifier | Home Chooser | Home (old takeover) |
| ------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG SR50F](https://github.com/ecklf/lg-luma/issues/181) | `32SR50F`        | ✅           | ❌                  |

### webOS 24

| TV        | Model identifier | Home Chooser | Home (old takeover) |
| --------- | ---------------- | ------------ | ------------------- |
| LG G4     | `OLED65G46LA`    | ✅           | ✅                  |
| LG B2     | `OLED65B29LA`    | ✅           | ✅                  |
| LG QNED81 | `50QNED816RE`    | ✅           | ✅                  |

### webOS 25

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

### webOS 26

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

### webOS version not reported

| TV                                                            | Model identifier | Home Chooser | Home (old takeover) |
| ------------------------------------------------------------- | ---------------- | ------------ | ------------------- |
| [LG G6, 65-inch](https://github.com/ecklf/lg-luma/issues/410) | Not reported     | Unknown      | Unknown             |

</details>

## Installation

### Homebrew Channel

1. Give Homebrew Channel root access. On webOS 26, use version **0.8.0-rc1 or newer**.
2. Find **Luma** in the default [webOS Homebrew apps repository](https://github.com/webosbrew/apps-repo) and select **Install**.
3. Open **Luma** from the TV menu. To open it with the Home button, see [Replacing LG Home](#replacing-lg-home).

We recommend enabling **Quick Start+** if your TV supports it.

<details>
<summary>Install an IPK manually with webOS Dev Manager or SSH</summary>

Download the ARM IPK from [Releases](https://github.com/ecklf/lg-luma/releases/latest) or
[build it from source](#development). Homebrew Channel still needs root access.

### webOS Dev Manager

Open [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop), connect to the TV's
IP address on port **22** as **root**, and install the IPK.

### SSH

On your computer, replace `TV_IP` with your TV's IP address and adjust the IPK path if needed:

```sh
scp -O dist/com.ecklf.luma_3.25.0_arm.ipk root@TV_IP:/tmp/luma.ipk
ssh root@TV_IP
```

In the TV's root shell:

```sh
luna-send -i luna://com.webos.appInstallService/dev/install \
  '{"id":"com.ecklf.luma","ipkUrl":"/tmp/luma.ipk","subscribe":true}'
```

Wait for installation to succeed, then press Ctrl+C to close the subscription.
Fully close and reopen Luma after a manual update.

</details>

## Replacing LG Home

### Home Chooser

We recommend [Home Chooser](https://github.com/webosbrew/home-chooser/) to make Luma your default Home screen.

> [!IMPORTANT]
> Disable any previous takeover, autostart or Home button mapping **before selecting Luma**.
> See **Old methods** below for instructions.

1. Install **Home Chooser** from Homebrew Channel and open it to finish root setup.
2. Select **Luma** and confirm.
3. Press **Home** on your remote to try it.

<details>
<summary>Old methods</summary>

### Switching to Home Chooser

Disable only the methods you previously enabled. Run shell commands over SSH as root on the TV.

- **Home takeover:** `sh /var/lib/luma-home/home.sh disable` (`restore` also works).
- **Autostart:** `sh /media/developer/apps/usr/palm/applications/com.ecklf.luma/autostart.sh disable`.
- **Home button mapping:** Set **Settings → Remote → Open Luma with** to **Off**, or remove the Home action in [LG Input Hook](https://github.com/Simon34545/lginputhook) or your other mapper.

### Takeover Method

Takeover temporarily mounts Luma over LG Home on **webOS 5, 6, 24, 25 and 26**. It does not
delete LG Home. **Disable takeover before uninstalling Luma.** Otherwise LG Home returns on
reboot, but the leftover boot hook logs an error. You don't need to reset the TV.

Check that Luma opens normally. Disable autostart, any Home button mapping and any other Home
replacement before enabling takeover:

```sh
APP=/media/developer/apps/usr/palm/applications/com.ecklf.luma
sh "$APP/home.sh" enable
```

Check the status with `sh /var/lib/luma-home/home.sh status`. The boot log is at
`/var/lib/luma-home/boot.log`. See the [development guide](development.md#optional-native-home-integration)
for implementation details.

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

<details>
<summary>Open Luma as a TV input on older webOS versions</summary>

1. Turn on **Settings → System → Show as TV input (older webOS versions)**.
2. Select **Luma** in LG’s input picker.
3. To start in Luma, choose **Last Input** in the TV’s startup settings if available.
4. Switch to HDMI or Live TV before turning this feature off.

</details>

## Feature setup

### What’s new

After upgrading, the **What’s new** guide introduces the [App Switcher](#app-switcher).
Use **Left** and **Right** to review the steps or **OK** to advance. Select **Exit** on the
first page or press **Back** on any page to finish early. **Cancel** returns to the same page.
**Finish** marks the guide as read without changing your remote settings.

Replay it in **Settings → System → What’s new** on the TV or a paired device. Turn off
**Show What’s new updates** to skip future guides without disabling update checks.

### Remap buttons

On the TV or a [paired device](#device-pairing-web-access), open **Settings → Remote** and select
**Set up mapper**. The mapper starts now and at boot.

1. Select **Map button**, then press and release the button you want to change. To choose a button by name, press **OK** while Luma listens.
2. Choose **Single press**, **Long press** or **Double press** to see the current action.
3. Choose a new action. For example, select **Open an app** and pick an app to save the shortcut.

Select **Undo** beside the button name to revert the last change. To test a launch or edit its
parameters before saving, choose **Advanced → Open an app with parameters**.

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
**Open Luma with** and **Open App Switcher with**. It turns the Magic Remote pointer on and IR input off. The mapper
stays enabled and your exported backup is kept.

Luma includes its own button mapper. If you use a third-party mapper such as LG Input Hook,
back up your mappings, uninstall the old mapper, then return to **Remote** and select
**Check again**. If a previous mapper still starts at boot, choose **Disable at startup**,
review the filenames and confirm. Luma backs up the scripts without uninstalling apps.
**Restore at startup** is available for eligible legacy backups.

If Luma asks for a restart, fully restart the TV to end the current session.
Standby is not enough. Once the other mapper is gone, choose **Set up mapper**.

Before removing Luma, choose **Remote → Settings → Disable mapper**.
If it failed to start, select **Disable mapper** directly under **Remote**. Both actions remove Luma’s
startup script and normally clear the Open Luma shortcut. During a conflict Luma leaves
the shortcut intact. Other mappings stay saved in either case.

</details>

### App Switcher

The App Switcher shows recent apps and inputs over the app you’re using.

- **New mapper setup:** [Set up the mapper](#remap-buttons), then hold **Back** for more than a second.
- **Existing mappings:** Luma keeps your shortcuts. Open **Settings → Remote → Open App Switcher with**
  and choose **Back (Long press)** or another shortcut. Choose **Off** to disable it.
- If holding **Back** sends **Exit** on your remote, try **Exit (Single press)**. This also maps
  a physical Exit button. If Back interrupts playback, try **Home (Double press)** instead.

Use **Left** and **Right** to browse recent apps and **OK** to open one. Press **Up** on the
Luma card to choose an input or **Down** to cycle through the tvOS, Wings and Cover Flow layouts.
Tap **Back** to dismiss the overlay.

### Device Pairing (web access)

1. On the TV, open **Settings → Control Center → Device Pairing → Pair a device**.
2. On a phone or computer on the same trusted network, scan the QR code or open the address shown and enter the PIN.
3. Choose **Settings** to customize Luma or **Remote** to control it.
4. To control the TV outside Luma, enable **Full Control** in **Device Pairing** and approve the prompt on the TV. This applies to all paired devices.

On wide screens, **Remote** opens with a live preview. On phones, tap the monitor button to
show or hide it. Protected video may appear black. The remote works without the preview.

After an update, open the same TV address in the same browser. If the address changed or the
browser lost its cookie, pair again and remove the old entry from the TV.

### Control Center and guest Wi-Fi

1. On the TV, open **Settings → Control Center → Guest Wi-Fi**.
2. Enter your guest network name and password, then enable sharing.
3. Select the clock in the top-right corner, then **Guest Wi-Fi**. Guests can scan the QR code to join.

The password and QR code stay on the TV. Neither appears in the paired device’s live preview.

### Home widgets

Open **Settings → Widgets → Add widget** on the TV or a paired device. Select a widget in the
grid to move or configure it. For example, **Stocks** lets you find stocks, funds and indices by
name or symbol.

To create your own, open **Widgets → Lua widgets** on a paired device. Start with a
[copy of a built-in widget](WIDGETS.md#customize-a-built-in-widget) or follow the
[Widget SDK examples](WIDGETS.md).

#### Invoke Endpoint widgets

1. Choose **Add widget → Invoke Endpoint**. To set it up on another device, select
   **Edit on phone or computer** on the TV and scan the QR code.
2. Enter a name and URL, choose **POST** or **GET**, pick an icon and save.
3. On Home, highlight the widget and press **OK** to send the request once.

Removing a widget from Home keeps its configuration under **Invoke Endpoint**. Recreate any
old app-style shortcuts here.

#### Build a widget with a coding agent

Install the [Luma widget skill](skills/luma-widget/SKILL.md) in your project directory.
You can also copy this command from **Widgets → Lua widgets** on a paired device:

```sh
npx skills add ecklf/lg-luma --skill luma-widget
```

Ask your agent, for example:

> Use the luma-widget skill to build a 2×1 forecast widget for my Open-Meteo mirror.
> Show today's low and high and the next two days. Include sample JSON so I can preview it offline.

On a [paired phone or computer](#device-pairing-web-access), open **Widgets → Lua widgets → Import .lua**.
Choose the generated file, paste the sample JSON and select **Preview**. For a live feed,
enter the URL under **JSON · GET**, then **Save**. Offline widgets need no URL.

Use **Export .lua** to share the script without your settings or feed URL.

## Development

From the repository root, with Nix flakes enabled:

```sh
nix develop
pnpm install --frozen-lockfile
```

### Preview

```sh
pnpm assets
pnpm dev
```

The desktop preview uses sample apps and separate preferences. It never calls TV services.
Run `pnpm dev --test-extra-apps 120` to try a longer app grid.

### Build for webOS

```sh
pnpm sdk
pnpm run package
```

Run `pnpm sdk` once per checkout. Set `WEBOS_NDK` only to use a different SDK. The build
writes `com.ecklf.luma_3.25.0_arm.ipk`, checksums and the Homebrew feed to `dist/`.

See the [development guide](development.md) for controls, tests, rendering and
[TV startup diagnostics](development.md#tv-startup-diagnostics). The
[App Switcher notes](docs/integrated-switcher.md) cover testing the overlay on a TV.

## License

Luma's code is licensed under [MIT](license).

Third-party icons, fonts, and other assets have their own licenses; see [Attributions](assets/attributions.txt).
