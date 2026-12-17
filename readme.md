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

- Keep your favorite apps up front, with a customizable app drawer and recent app switching.
- Personalize Home with movable greeting, weather, stock and crypto widgets.
- Use your own photos as backgrounds, with automatic rotation.
- [Remap buttons](#remap-buttons) on your remote to launch apps or run actions.
- Give TV inputs custom names and icons.
- [Pair a phone or computer](#device-pairing-web-access) to:
  - Configure launcher settings remotely.
  - Take full control of your TV.
- [Share guest Wi-Fi with a QR code](#control-center-and-guest-wi-fi).

Available in 18 interface languages, including Ukrainian.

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
> Disable any previous takeover, autostart or Home button mapping **before selecting Luma in
> Home Chooser**. Leave Home unmapped while using Home Chooser.

1. Install Home Chooser from Homebrew Channel and open it once to finish its root setup.
2. Install or update Luma, then open Home Chooser, select **Luma**, and confirm. Press Home to try it.

### TV Input Method

1. Turn on **Settings → System → Show as TV input (older webOS versions)**.
2. Select **Luma** in LG’s input picker.
3. To start in Luma, choose **Last Input** in the TV’s startup settings if available.
4. Switch to HDMI or Live TV before turning this feature off.

## Feature setup

### Remap buttons

1. On the TV or a paired device, open **Settings → Remote**.
2. Select **Set up mapper** to start the mapper now and at boot. Homebrew Channel needs root access.
3. Select **Map Button**, then press and release the remote button you want to change.
4. Choose an app to launch, copy another button’s action or assign an action to a long or double press.

To open Luma with one press, choose a button under **Settings → Remote → Open Luma with**.

<details>
<summary>App rules, Home Assistant, backups and troubleshooting</summary>

Check the key code before saving, since printed labels vary by region. Keep another way
to navigate before changing navigation buttons. **App rules** let you change what a button
does in specific apps. Without a matching rule, a saved default action runs if present.
Otherwise the button keeps its usual behavior.

For Home Assistant, choose **Devices & automation → Home Assistant** and enter the
webhook URL. A test runs the action immediately after confirmation. Only pair devices
you trust to edit mappings and run actions on your network.

Under **Remote → Settings**, select **Magic Remote pointer** to turn it on
or off across the TV. **Backup and restore** saves and loads mappings on the TV.
To keep a copy elsewhere, transfer `/var/lib/webosbrew/magic-mapper/mappings.json`
over SSH. Keep the file private because it can contain webhook URLs and headers.
Use Back to return to Settings.

If Luma finds Magic Mapper or LG Input Hook, back up any mappings you want to keep,
uninstall the listed app, then return to **Remote**. If a startup script remains,
choose **Disable mapper**, review the filenames and confirm. Luma backs up the scripts
without uninstalling apps. **Restore at startup** is available for eligible legacy backups.

If there’s no script to disable, choose **Check again**. If Luma asks for a restart,
fully restart the TV to end the current session. Standby is not enough. Once the other
mapper is gone, choose **Set up mapper**.

Before removing Luma, open **Remote → Settings** and stop the built-in mapper.
If it failed to start, select **Disable mapper** directly under **Remote**. Both actions remove Luma’s
startup script and normally clear the Open Luma shortcut. During a conflict Luma leaves
the shortcut intact. Other mappings stay saved in either case.

</details>

### Device Pairing (web access)

1. On the TV, open **Settings → Control Center → Device Pairing → Pair a device**.
2. On trusted Wi-Fi, scan the QR code or open the shown address and enter the PIN.
3. Tap **Remote** to control Luma or **Settings** to customize it.
4. To control other apps, enable **Full Control** in **Device Pairing** and approve it on the TV.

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
