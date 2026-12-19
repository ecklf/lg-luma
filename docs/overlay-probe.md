# Native overlay probe

The Rust ribbon installs as `com.ecklf.luma.nativeprobe` alongside Luma.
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
`cargo run --features native-probe --bin luma -- --native-probe`.
On a rooted TV, enable root access in the Homebrew Channel for recent history
and installed artwork. Use either installation method below.

### With an ares profile named tv

```sh
pnpm exec ares-install --device tv .build/native-overlay/com.ecklf.luma.nativeprobe_0.0.5_arm.ipk
# Start playback first, then launch from the computer:
pnpm exec ares-launch --device tv com.ecklf.luma.nativeprobe
```

### With SSH

Replace `TV_IP` with the TV’s address:

```sh
scp -O .build/native-overlay/com.ecklf.luma.nativeprobe_0.0.5_arm.ipk root@TV_IP:/tmp/ribbon.ipk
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

## Manual TV verification

1. Check that the dark gray ribbon touches both sides and the bottom edge,
   with the **Luma** tile raised. Back or 20 seconds of inactivity should
   dismiss the ribbon and return focus to the playing source.
2. Relaunch and move right through webOS recent history. A ninth tile should
   peek in from the right when available. Moving right onto it reveals the
   whole tile. Only the end of the list leaves gray space. OK or a pointer
   click launches the selection. Selecting Luma opens the installed launcher.
3. From Luma, press Left for TV settings, again for Network and again for Inputs.
   Test each separately. Record which settings page opens and whether LG Home Hub
   or Input Manager lets you switch sources. Firmware may ignore the network target.
4. Repeat over HDMI, Live TV and streaming apps. Record TV model, firmware,
   playback interruptions, black flashes and focus restoration for each source.
   If history is unavailable, the shortcuts and Luma should remain usable.

## Removal

```sh
pnpm exec ares-install --device tv --remove com.ecklf.luma.nativeprobe
```
