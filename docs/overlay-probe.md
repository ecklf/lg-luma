# Native overlay probe

The Rust dock installs as `com.ecklf.luma.nativeprobe` alongside Luma.
It uses Luma’s renderer, a private build of SDL-webOS with the overlay hint,
and a transparent GLES2 surface. It leaves Home takeover, preferences and
remote mappings alone. Launch it remotely to keep the current source in front.

## Build and install

On Linux, enter `nix develop`, run `pnpm install --frozen-lockfile` and set
up the SDK with `pnpm sdk` if needed. Build the standalone ARM package:

```sh
pnpm probe:native
```

For a desktop preview with sample apps, run
`cargo run --features native-probe --bin luma -- --native-probe`. Press Up
to preview the input picker with sample devices.
On a rooted TV, enable root access in the Homebrew Channel for recent history
and installed artwork. Use either installation method below.

### With an ares profile named tv

```sh
pnpm exec ares-install --device tv .build/native-overlay/com.ecklf.luma.nativeprobe_0.0.19_arm.ipk
# Start playback first, then launch from the computer:
pnpm exec ares-launch --device tv com.ecklf.luma.nativeprobe
```

### With SSH

Replace `TV_IP` with the TV’s address:

```sh
scp -O .build/native-overlay/com.ecklf.luma.nativeprobe_0.0.19_arm.ipk root@TV_IP:/tmp/ribbon.ipk
ssh root@TV_IP
```

In the TV shell, wait for the installation to finish, then press Ctrl+C:

```sh
luna-send -i luna://com.webos.appInstallService/dev/install \
  '{"id":"com.ecklf.luma.nativeprobe","ipkUrl":"/tmp/ribbon.ipk","subscribe":true}'
```

Start playback, then run:

```sh
luna-send -n 1 luna://com.webos.applicationManager/launch \
  '{"id":"com.ecklf.luma.nativeprobe"}'
```

## Compare layouts

With the dock open and the input picker closed, press Down to cycle layouts
without moving focus. The coloured buttons and number keys jump directly
to individual layouts.
The choice lasts until you exit the probe.

| Button | Key | Layout                                          |
| ------ | --- | ----------------------------------------------- |
| Red    | 1   | tvOS — original overlapping cards (default)     |
| Green  | 2   | Wings — angled stacks close to the focused card |
| Yellow | 3   | Cover Flow — 12 px overlap                      |

Wings and Cover Flow cards share a horizontal centreline. Overlap is measured on
each side of the focused card at 1920×1080, excluding the focus ring.

## Manual TV verification

1. Check that the dock spans the bottom edge with **Luma** focused.
   Back or 20 seconds of inactivity should dismiss the dock and return
   focus to the playing source.
2. Move through recent apps with Left/Right or the wheel. The selected card
   should slide to the front of the stack. Hover should keep cards still.
   OK or clicking the exposed part of a card launches it. Selecting Luma
   opens the installed launcher.
   Press Up on a recent app to remove it from webOS history using Luma’s
   `removeRecent` request. The card should slide upward on success. Holding
   Up should only remove one app. The pinned Luma card stays available.
3. Press Up on Luma or a system shortcut, or select Inputs. Check the
   device names and ports. A green dot means connected, amber means no
   signal, and gray means disconnected or unknown. Up/Down and the wheel move
   through the list. Back or a click outside returns to the dock. OK or
   a click on a source switches to it. USB storage opens LG’s media browser.
   Reopen the picker to refresh the list after connecting a device.
4. From Luma, press Left for TV settings and again for Network.
   The three shortcut buttons should change colour without changing size.
   Check for equal top and bottom padding and no labels under the row.
   Check that Network opens LG’s network panel. The shortcut tries
   `com.webos.app.firstuse-overlay` with `target: network`, then tries the
   same target in `com.palm.app.settings` if the first launch fails.
5. Repeat over HDMI, Live TV and streaming apps. Record TV model, firmware,
   playback interruptions, black flashes and focus restoration for each source.
   If history is unavailable, the shortcuts and Luma should remain usable.

## Removal

```sh
pnpm exec ares-install --device tv --remove com.ecklf.luma.nativeprobe
```
