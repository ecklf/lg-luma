# Single-IPK switcher experiment

This build uses Luma's existing `com.ecklf.luma` identity, executable and
preferences. Installing it replaces the launcher on the TV. Keep a known-good
Luma IPK for rollback. Start with Home takeover disabled for the baseline checks. The standalone
probe can remain installed. Global shortcuts require mapper setup.

With the SDK, CMake and gawk installed, run `pnpm run package`.
This packages a checksum-pinned SDL-webOS
revision that supports the overlay window hint. Install the resulting Luma
IPK in `dist/` using the usual development install procedure.

## Remote shortcut

On the TV or paired page, go to **Settings → Remote → Open App Switcher with**.
Set up the mapper first if needed. A fresh setup with no saved mappings uses
**Back (Long press)**. Existing setups keep their mappings. Choose that option
manually after upgrading. Hold Back for over one second while playing a video.

The picker also offers other buttons and gestures. Single Back stays available for
navigation. Choosing an occupied gesture leaves the previous shortcut intact.
Off removes only the switcher binding. Luma ignores the former General → Recent apps
preference. Before rolling back to a build without overlay support, set the shortcut to Off.

## Manual TV checks

1. With Luma stopped, start playback in another app. From a TV shell run:

   ```sh
   luna-send -n 1 luna://com.webos.applicationManager/launch '{"id":"com.ecklf.luma","params":{"lumaSwitcher":true}}'
   ```

   Look for `Luma switcher: cold launch` in the process log. Only the dock
   should appear. Check for a launcher flash, a black background or a pause
   in audio or video. Back should dismiss the dock and restore input to the
   playing app. Repeat and select the Luma card to enter the full launcher.

2. Launch a video app from Luma. Confirm Luma is still running, then repeat
   the command. Look for `Luma switcher: warm launch`. This path creates a
   second window on the SDL thread and uses Luma's existing GL context.
   Check playback and focus again, including after several open/close cycles.
   If Home appears instead, record whether the lifecycle relaunch included
   `lumaSwitcher` and whether the warm launch log appeared.

3. While Luma has focus, hold Back with the shortcut enabled. Look for
   `Luma switcher: foreground launch`. The dock should remain over the current
   page after release. Tap Back to return to the same selection.

4. Down cycles tvOS (default), Wings and Cover Flow (12 px overlap).
   Red/1, Green/2 and Yellow/3 select them directly. Left from Luma reaches
   Settings, Network and Inputs. Check pointer selection, launching, and Up
   to remove a recent app. Up on Luma opens Inputs. Back closes the picker
   first. Leave the dock idle for 20 seconds to test dismissal.

5. With the dock open, launch `com.ecklf.luma` without parameters. Confirm
   the launcher opens and still renders and accepts input. Check an ordinary
   launch again after closing the dock. Reinstall the regular IPK to roll back.

## Home takeover (#535)

With takeover active, the mapper still launches `com.ecklf.luma`. The dock runs
under that identity while the launcher retains `com.webos.app.home` or
`com.webos.app.fullhome`. Only a request for the full launcher checks for a
redirect.

[Homebar reports overlay tests on webOS 6.3 and 6.5](https://github.com/rawinek/webos-homebar/blob/f1e0ea20434e84a72fa17db39ef86f78d26cf89e/docs/compatibility.md).
Its separate QML app and Luma's SDL dock both use `_WEBOS_WINDOW_TYPE_OVERLAY`.
In [the first webOS 6.6 test](https://github.com/ecklf/lg-luma/issues/535#issuecomment-7914022326),
Home shortcuts worked during Netflix playback but YouTube went black and returned to Home.

1. With takeover active, start video playback from Home. Repeat the shell launch
   above. Expect a **cold** dock launch even with Home running. Dismiss with Back
   and confirm playback retains focus.
2. Repeat with double and long presses of Back, Home and Blue, configuring one
   gesture at a time. If only the shell launch works, check mapper delivery.
3. Select the Luma card, then repeat with a parameterless `com.ecklf.luma`
   launch while the dock is visible. Both should return to the takeover
   instance. Check that no second full launcher remains running.
4. Compare YouTube and Netflix. Time the first dock frame and the first recent card
   separately. If holding Back exits the app, try **Exit (Single press)** and hold Back again.
   This only helps when the mapper receives a separate Exit key. Check that a single Back
   still navigates normally.

If playback disappears even with the direct launch, run this in another TV shell before
opening the dock and stop with Ctrl+C afterward:

```sh
luna-send -i luna://com.webos.applicationManager/getForegroundAppInfo '{"subscribe":true,"extraInfo":true}'
```

Note which app IDs and window types appear in order, especially whether the playing app's
`CARD` disappears before Luma's `OVERLAY` appears. Omit private titles and launch parameters.

## Desktop

Run `pnpm assets` and `cargo run --bin luma`. Press F8
to exercise the second window or F9 for the focused launcher. Set `LUMA_SWITCHER=1` to exercise a cold
start. Desktop previews use sample apps and cannot verify webOS compositing.
