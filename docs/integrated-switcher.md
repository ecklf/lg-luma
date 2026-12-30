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

On the TV or paired page, go to **Settings → Remote → Open App Switcher with**.
Set up the mapper first if needed. A fresh setup with no saved mappings uses
**Back (Long press)**. Existing setups keep their mappings. Choose that option
manually after upgrading. Hold Back for over one second while playing a video.

Choose **Open Quick Settings with** to bind a separate gesture, such as **Settings (Single press)**.
It starts off. A direct launch with `{"lumaQuickSettings":true}` opens the input list and TV
controls. **Open Advanced Settings with** also starts off. Assign a free gesture to open Picture.

When a shortcut, launch parameter or paired remote opens a panel directly, **Back** from that
panel dismisses the overlay. You won’t step through panels you skipped. If you open Quick Settings
directly and then navigate into Advanced, Back returns to Quick Settings first.

From the TV's SSH shell, either panel can be opened without a button mapping:

```sh
luna-send -n 1 luna://com.webos.applicationManager/launch '{"id":"com.ecklf.luma","params":{"lumaQuickSettings":true}}'
luna-send -n 1 luna://com.webos.applicationManager/launch '{"id":"com.ecklf.luma","params":{"lumaAdvancedSettings":true}}'
```

The shortcut menu also offers other buttons and gestures. Single Back stays available for
navigation. Choosing an occupied gesture leaves the previous shortcut intact.
Off removes only the selected binding. Luma ignores the former General → Recent apps
preference. Before rolling back to a build without overlay support, set the shortcut to Off.

In [Settings → General → App Switcher](switcher-settings.png), turn on **Show time and date** to
add a [clock on the right](switcher-clock.jpg). [Recent apps](../assets/whats-new/app-switcher.jpg)
stay centered on the screen. The clock is off by default. Choose **Animation** to compare
[tvOS, Wings and Cover Flow](switcher-animations.jpg), shown from top to bottom.

## Paired web remote

With Luma running and **Full Control** connected, open **Remote**. Tap **App Switcher** below
the D-pad, or use **Quick Settings** (two switches) and **Advanced Settings** (gear) in the top row.
No mapper setup or long press is needed.
Use the D-pad, OK and Back as on the TV.
The monitor button controls the preview independently.

## Quick Settings

Press **Down** from any app or an empty shelf to open [Quick Settings](switcher-inputs.jpg).
The shelf and clock fade out. Up to five inputs appear above brightness. Scroll to see more.

![Detail of the input list above brightness in Quick Settings](switcher-rows.jpg)

Use **Up**, **Down** or the wheel to move through inputs, [brightness](switcher-quick.jpg) and
the other controls. Press **OK** or click to select an input. On an input, **Left** or **Right**
exits Quick Settings like **Back**. On the brightness row, these keys adjust the level. For picture mode,
sound mode or sleep timer, press **OK** to [see choices](switcher-picture.jpg), then **OK** to apply one.
A running sleep timer shows the minutes left. Choose a preset to restart it or **Off** to cancel.
**Screen off** turns off the display, not the TV. **Back** or an outside click closes one layer
at a time. If you came from the shelf, you return to the same app card.

The [desktop previews](../assets.md) use sample imagery. The native controls take inspiration
from [webOS Quick Menu](https://github.com/Luciano-Gert/webos-quick-menu). Luma does not replace
LG Settings or remap the Settings button.

## Advanced Settings

From the first input, press **Up** to focus **Advanced**, then **OK** to open the
[advanced panel](switcher-advanced.jpg). You can also click **Advanced**. From **Screen off**,
press **Down** or scroll down one step to open it directly. **Back** from the category list
returns to **Screen off** when you entered this way.

The panel opens on Picture. Browse categories with Up and Down or the wheel, then use Right
or OK to enter the controls. Press **OK** or click a switch to toggle it in place. For sliders
and lists, press OK to open the editor. Use Left and Right for a slider or Up and Down for a
list. Confirm with OK or press Back to discard the edit. With the
pointer, click the slider and then Confirm, or select a value from a list. Dimmed controls are
unavailable for the current source.

- **Picture**, **Tone & color** and **Motion** include HDR tone mapping, gamma and TruMotion.
- **[Sound](switcher-sound.jpg)** offers TV speakers, HDMI ARC and optical output where supported, plus Dolby Atmos
  and other audio controls.
- **[Network](switcher-network.jpg)** shows the active connection and Wake on LAN.
  Select **Open LG Network Settings** to manage Wi-Fi and Ethernet in LG’s app.
  If your firmware opens the main settings page, choose Network there.
- **[Gaming](switcher-gaming.jpg)** includes VRR, low latency, game genre, stabilizers and
  the TV’s own FPS counter position.
- **[Calibration](switcher-calibration.jpg)** exposes white point and two-point RGB gains and
  offsets. It does not change the calibration method or copy values to other inputs.
- **TV** includes sleep, screen care, SIMPLINK and standby options. **Menu** edits Luma’s
  animation, clock and reduced motion. **[Information](switcher-info.jpg)** shows
  signal, source, model and software details and provides **Open LG Settings** for other system
  features. Check Video signal here to confirm the resolution, refresh rate and HDR format.

## Manual TV checks

With a paired phone, check that App Switcher is disabled before Full Control connects. After
approval, try it both on Home and over a playing app with the physical shortcut set to Off.
Press Right twice, Down into Quick Settings, then Down through Screen off to Advanced. Use Back
one level at a time. Repeat with the preview hidden and confirm no keys replay after dismissal.
Then open Quick and Advanced Settings separately using their remote buttons and launch parameters.
From each panel’s main list, press Back once and check that no other panel or shelf appears.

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

4. Press Down from the first, middle and last apps. Check that Quick Settings opens with inputs
   above brightness and no separate input popover. Verify saved visibility, icons, names, ports,
   USB devices and connection dots. With more than five inputs, scroll to the last one. Test OK
   and pointer selection. Use Up, Down and the wheel to cross between inputs and brightness.

5. From an input, try Left and Right separately. Each should restore the same app card. From
   a choice list, try Back and outside clicks. Each should close just one layer. Clicking where
   another app was should neither select nor launch it.

6. Enable **Settings → General → App Switcher → Show time and date**. Check that the clock
   appears on the right and the app row stays centered on screen. The entire shelf and clock
   should fade out in Quick Settings. Disable the clock from a paired device and reopen the
   switcher. With either setting, check that Left at the first app does not open a panel and
   the left edge has no label or pointer target.

7. In **Settings → General → App Switcher → Animation**, choose Wings on the TV and then
   Cover Flow from a paired device. Reopen the switcher after each change. On the app shelf,
   Red/1, Green/2 and Yellow/3 preview tvOS, Wings and Cover Flow. Check Quick Settings with
   each style and verify that reopening restores the saved animation. Test OK and pointer
   selection, including the last app. Press Up on the first, middle and last recent cards. Each
   should shrink in place behind its neighbors as they close the gap, without a progress badge.
   Focus should move to the next app, or the previous one at the end of the row. With Reduced
   motion on, verify that browsing and removal are instant. After removing the last app, check
   that Down still opens Quick Settings. Leave the shelf idle for 20 seconds to test dismissal.

8. Open Quick Settings over a test input. Verify brightness, modes and timer against LG Settings.
   Try a reversible adjustment, confirm it in LG Settings, then restore the original. Test changing
   the picture mode, canceling the timer and waking after Screen off. Check that a denied read
   leaves that control disabled and Back still returns to the shelf.
   Set the shortest sleep timer, close the switcher and reopen it. The minutes left should drop,
   match LG Settings, and the TV should turn off at the end, including after Luma closes.

9. From the first input, press Up then OK to open Advanced. Check that no standalone ellipsis
   appears while loading. Then try Down from Screen off. Advanced should open on Picture without
   OK, holding Down should stop there, and Back should return to Screen off. Check that the panel’s
   bottom edge stays in place as it expands and collapses. Compare Picture and Gaming on different inputs.
   Check the format marks under Information against a known source. The Dolby Atmos label
   in Sound identifies a setting, not the active audio codec. Verify that unsupported rows
   cannot be activated. Toggle Show time and date with one OK or click. Check that there’s no
   extra dialog or hint below the panel. Cancel a slider edit and verify that it did not change the TV.
   Switch categories quickly and check that late results cannot populate a different page. Check that
   Menu changes survive a cold launch and are visible in General on a paired device. Verify
   Information → Open LG Settings and Network → Open LG Network Settings. Check which page LG
   displays. Verify that neither shortcut nor [Screen off](switcher-screen-off.jpg) shows “Opening”.
   Reopen the overlay to check focus restoration.

10. With the dock open, launch `com.ecklf.luma` without parameters. Confirm
    the launcher opens and still renders and accepts input. Check an ordinary
    launch again after closing the dock. Reinstall the regular IPK to roll back.

11. With Luma running, record its PID (`pidof luma`). Open LG Settings with the remote,
    open the App Switcher without closing LG Settings and wait two seconds. Check that the
    dock stays open and responds to navigation as LG Settings closes. Press the LG Settings
    button again. When LG Settings keeps focus, check that the dock disappears, the PID stays
    the same and Home does not reopen. Repeat with Quick Settings and Advanced Settings,
    both over Luma and over a playing app. Check that the next shortcut opens normally.

This experiment targets ordinary Luma launches. Existing redirects to an
active replacement Home still take precedence. The modal dock handles SDL events
while regular launcher updates wait until dismissal. Firmware handling of the two
surfaces and the timing of focus changes need hardware verification.

## Desktop

Run `pnpm assets` and `cargo run --bin luma`. Press F8 to exercise the second window or F9
for the focused launcher. Set `LUMA_SWITCHER=1` to exercise a cold start. Desktop previews use
sample apps and cannot verify webOS compositing.

By default `PROBE_FOCUS` is the zero-based app index. With `PROBE_INPUTS=1`, it selects an
input in Quick Settings instead. `PROBE_APP_FOCUS` sets the app to restore on dismissal.
This example focuses the second input and returns to the third app:

```sh
LUMA_SWITCHER=1 PROBE_INPUTS=1 PROBE_FOCUS=1 PROBE_APP_FOCUS=2 pnpm dev
```

`PROBE_QUICK=1` opens the same panel on brightness. `PROBE_FOCUS` counts Down presses from
brightness. To move one step to picture mode and open its choices:

```sh
LUMA_SWITCHER=1 PROBE_QUICK=1 PROBE_FOCUS=1 PROBE_CHOICES=1 pnpm dev
```

For the native advanced panel use `PROBE_ADVANCED` with the zero-based category, optionally
select a row with `PROBE_FOCUS`, and use `PROBE_CHOICES=1` to toggle it or open its editor:

```sh
LUMA_SWITCHER=1 PROBE_ADVANCED=0 PROBE_FOCUS=1 pnpm dev
LUMA_SWITCHER=1 PROBE_ADVANCED=3 PROBE_FOCUS=0 pnpm dev
LUMA_SWITCHER=1 PROBE_ADVANCED=6 PROBE_FOCUS=1 PROBE_CHOICES=1 pnpm dev
```
