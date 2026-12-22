# Single-IPK switcher experiment

This build uses Luma's existing `com.ecklf.luma` identity, executable and
preferences. Installing it replaces the launcher on the TV. Keep a known-good
Luma IPK for rollback and test with Home takeover disabled. The standalone
probe can remain installed. Global shortcuts require mapper setup.

With the SDK, CMake and gawk installed, run `pnpm run package`.
This packages a checksum-pinned SDL-webOS
revision that supports the overlay window hint. Install the resulting Luma
IPK in `dist/` using the usual development install procedure.

## Remote shortcut

![Desktop preview of the App Switcher with recent apps above and the input row below](switcher-rows.jpg)

Only one row appears at a time. Press **Down** for [inputs](switcher-inputs.jpg) and **Up** or
**Back** to return to [recent apps](../assets/whats-new/app-switcher.jpg). The previews use
[sample imagery](../assets.md) behind the native overlay.

In [Settings → General → App Switcher](switcher-settings.png), turn on **Show time and date** to
add the clock to both rows. By default, the clock is hidden and the cards use the full width.
Choose **Animation** to [compare tvOS, Wings and Cover Flow](switcher-animations.jpg), shown from
top to bottom.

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
   playing app. Repeat and press Home to enter the full launcher.

2. Launch a video app from Luma. Confirm Luma is still running, then repeat
   the command. Look for `Luma switcher: warm launch`. This path creates a
   second window on the SDL thread and uses Luma's existing GL context.
   Check playback and focus again, including after several open/close cycles.
   If Home appears instead, record whether the lifecycle relaunch included
   `lumaSwitcher` and whether the warm launch log appeared.

3. While Luma has focus, hold Back with the shortcut enabled. Look for
   `Luma switcher: foreground launch`. The dock should remain over the current
   page after release. Tap Back to return to the same selection.

4. Check that the first recent is focused. Press Down to open the horizontal input row,
   browse with Left and Right, and return with Up or Back. Check that a held Up does not
   remove the restored app. Verify input visibility, renamed devices, USB and signal colors.
   The time and date are hidden by default. Enable **Settings → General → App Switcher →
   Show time and date** and check both rows. Turn it off from a paired device and reopen to
   verify that the cards use the full width again. Test OK and pointer selection, including
   the last card.
   In **Settings → General → App Switcher → Animation**, choose Wings on the TV and then
   Cover Flow from a paired device. Reopen the switcher after each change. On the apps row,
   Red/1, Green/2 and Yellow/3 preview tvOS, Wings and Cover Flow. Check that Inputs always uses
   tvOS and that reopening restores the saved animation. Press Up on the first, middle and last
   recent cards. Each should shrink in place behind its neighbors as they close the gap. Focus
   should move to the next app, or the previous one at the end of the row. With Reduced motion on,
   verify that both browsing and removal are instant. Check that Left stops at the first app and
   that Down still opens inputs after removing the only remaining app. Leave the switcher idle
   for 20 seconds to test dismissal.

5. With the dock open, launch `com.ecklf.luma` without parameters. Confirm
   the launcher opens and still renders and accepts input. Check an ordinary
   launch again after closing the dock. Reinstall the regular IPK to roll back.

This experiment targets ordinary Luma launches. Existing redirects to an
active replacement Home still take precedence. The modal dock handles SDL events
while regular launcher updates wait until dismissal. Firmware handling of the two
surfaces and the timing of focus changes need hardware verification.

## Desktop

Run `pnpm assets` and `cargo run --bin luma`. Press F8
to exercise the second window or F9 for the focused launcher. Set `LUMA_SWITCHER=1` to exercise a cold
start. Desktop previews use sample apps and cannot verify webOS compositing.
