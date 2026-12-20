# Single-IPK switcher experiment

This build uses Luma's existing `com.ecklf.luma` identity, executable and
preferences. Installing it replaces the launcher on the TV. Keep a known-good
Luma IPK for rollback and test with Home takeover disabled. The standalone
probe can remain installed. No remote buttons are globally remapped.

With the normal SDK and dependencies installed, run `pnpm package:switcher`.
This builds the `switcher` feature and packages a checksum-pinned SDL-webOS
revision that supports the overlay window hint. Install the resulting Luma
IPK in `dist/` using the usual development install procedure. The ordinary
`pnpm run package` build does not enable this experiment.

## Remote shortcut

On the TV or paired page, go to **Settings → Remote → Open App Switcher with**.
Set up the mapper first if needed. A fresh setup with no saved mappings uses
**Back (Long press)**. Existing setups keep their mappings. Choose that option
manually after upgrading. Hold Back for over one second while playing a video.

The picker also offers other buttons and gestures. Single Back stays available for
navigation. Choosing an occupied gesture leaves the previous shortcut intact.
Off removes only the switcher binding. General → Recent apps controls the local
Back shortcut while Luma is focused. To restore a build without overlay support,
set the global shortcut to Off before reinstalling the regular IPK.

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

3. Down cycles tvOS (default), Wings and Cover Flow (12 px overlap).
   Red/1, Green/2 and Yellow/3 select them directly. Left from Luma reaches
   Settings, Network and Inputs. Check pointer selection, launching, and Up
   to remove a recent app. Up on Luma opens Inputs. Back closes the picker
   first. Leave the dock idle for 20 seconds to test dismissal.

4. With the dock open, launch `com.ecklf.luma` without parameters. Confirm
   the launcher opens and still renders and accepts input. Check an ordinary
   launch again after closing the dock. Reinstall the regular IPK to roll back.

This experiment targets ordinary Luma launches. Existing redirects to an
active replacement Home still take precedence. There is no persistent style
setting. The modal dock handles SDL events while regular launcher updates
wait until dismissal. Firmware handling of the two surfaces and the timing
of focus changes need hardware verification.

## Desktop

Run `pnpm assets` and `cargo run --features switcher --bin luma`. Press F8
to exercise the second window. Set `LUMA_SWITCHER=1` to exercise a cold
start. Desktop previews use sample apps and cannot verify webOS compositing.
