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

![Detail of the input list centered above the recent app shelf](switcher-rows.jpg)

From [recent apps](../assets/whats-new/app-switcher.jpg), press **Down** to open the input list.
The [full overlay](switcher-inputs.jpg) keeps the app shelf visible below the list. Browse inputs
with **Up** and **Down** or the wheel. Press **OK** or click an input to select it. To close only
the list and return to the same app card, press **Back**, **Left** or **Right**, or click outside
the list. The desktop previews use [sample imagery](../assets.md) behind the native overlay.

In [Settings → General → App Switcher](switcher-settings.png), turn on **Show time and date** to
add a clock that stays on the right while you browse inputs. The shelf stays centered with
or without the clock. The clock is off by default, leaving more room for apps.
Choose **Animation** to [compare tvOS, Wings and Cover Flow](switcher-animations.jpg), shown from
top to bottom.

On the TV or paired page, go to **Settings → Remote → Open App Switcher with**.
Set up the mapper first if needed. A fresh setup with no saved mappings uses
**Back (Long press)**. Existing setups keep their mappings. Choose that option
manually after upgrading. Hold Back for over one second while playing a video.

The shortcut menu also offers other buttons and gestures. Single Back stays available for
navigation. Choosing an occupied gesture leaves the previous shortcut intact.
Off removes only the switcher binding. Luma ignores the former General → Recent apps
preference. Before rolling back to a build without overlay support, set the shortcut to Off.

## Quick Settings

Press **Left** from the first app or click [Settings at the far left](switcher-edge.jpg)
to open [Quick Settings](switcher-quick.jpg). The controls are rendered in Rust, inspired by
[webOS Quick Menu](https://github.com/Luciano-Gert/webos-quick-menu). Luma does not install a
replacement for LG Settings or remap the Settings button.

Use Up and Down to choose a row. Left and Right adjust brightness.
On picture mode, sound mode or sleep timer, press OK to [see choices](switcher-picture.jpg),
then OK to apply one. Back or an outside click closes just the top layer. Screen off is a
separate action, not power off.

## Advanced Settings

From **Screen off**, press **Down** or scroll down one step to expand the [advanced panel](switcher-advanced.jpg).
No OK press is needed. **Back** from the category list returns to Screen off. You can also
click **Advanced** or press **Up** then **OK** from the first quick control.

The panel opens on Picture. Browse categories with Up and Down or the wheel, then use Right
or OK to enter the controls. Press OK on a row to open its editor. Use Left and Right for a
slider or Up and Down for a list. Confirm with OK or press Back to discard the edit. With the
pointer, click the slider and then Confirm, or select a value from a list. Dimmed controls are
unavailable for the current source.

- **Picture**, **Tone & color** and **Motion** include HDR tone mapping, gamma and TruMotion.
- **[Sound](switcher-sound.jpg)** offers TV speakers, HDMI ARC and optical output where supported, plus Dolby Atmos
  and other audio controls. **Network** shows the active connection and Wake on LAN.
- **[Gaming](switcher-gaming.jpg)** includes VRR, low latency, game genre, stabilizers and
  the TV’s own FPS counter position.
- **[Calibration](switcher-calibration.jpg)** exposes white point and two-point RGB gains and
  offsets. It does not change the calibration method or copy values to other inputs.
- **TV** includes sleep, screen care, SIMPLINK and standby options. **Menu** edits Luma’s
  animation, clock and reduced motion. **[Information](switcher-info.jpg)** shows
  signal, source, model and software details and provides **Open LG Settings** for other system
  features. Check Video signal here to confirm the resolution, refresh rate and HDR format.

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

4. Check the chevron and Settings label at the far left. They should disappear on other apps
   unless the pointer is over the shortcut. Press Down to open the input list above the shelf.
   Browse with Up, Down and the wheel. Verify saved visibility, device icons, custom names, ports,
   USB devices and connection dot colors. With more than six inputs, check that the list scrolls
   to reveal the last entry. Test OK and pointer selection, including the last input.

5. Reopen the list and try Back, Left, Right and a click outside the list in turn. Each should
   close only the list and restore focus to the exact same app. Click a different app card while
   the list is open and check that the click neither selects nor launches that app.

6. The time and date are hidden by default. Enable **Settings → General → App Switcher →
   Show time and date** and check that the clock stays on the right as you open, scroll and
   dismiss the list. Turn it off from a paired device and reopen the switcher to verify that
   the shelf remains centered and long app lists regain space.

7. In **Settings → General → App Switcher → Animation**, choose Wings on the TV and then
   Cover Flow from a paired device. Reopen the switcher after each change. On the app shelf,
   Red/1, Green/2 and Yellow/3 preview tvOS, Wings and Cover Flow. Check that the input list
   works with each style and that reopening restores the saved animation. Test OK and pointer
   selection, including the last app. Press Up on the first, middle and last recent cards. Each
   should shrink in place behind its neighbors as they close the gap, without a progress badge.
   Focus should move to the next app, or the previous one at the end of the row. With Reduced
   motion on, verify that browsing and removal are instant. Hold Left to reach the first app without opening the panel.
   Press Left again for Quick Settings. Test Left and Down after removing the last app. Leave the switcher
   idle for 20 seconds to test dismissal.

8. Open Quick Settings over a test input. Verify the brightness, modes and timer
   against LG Settings. Check that holding Left to open does not change brightness.
   Try a reversible adjustment, confirm it in LG Settings, then restore the original. Test changing
   the picture mode, canceling the timer and waking after Screen off. Check that a denied read
   leaves that control disabled and Back still returns to the shelf.

9. Press Down past Screen off. Check that Advanced opens on Picture without OK, holding
   Down stops there, and Back returns to Screen off. Compare Picture and Gaming on different inputs.
   Check the format marks under Information against a known source. The Dolby Atmos label
   in Sound identifies a setting, not the active audio codec. Verify that unsupported rows
   cannot be activated. Cancel an edit and verify that it did not change the TV. Switch
   categories quickly and check that late results cannot populate a different page. Check that
   Menu changes survive a cold launch and are visible in General on a paired device. Verify
   Information → Open LG Settings, then reopen the overlay to check focus restoration.

10. With the dock open, launch `com.ecklf.luma` without parameters. Confirm
    the launcher opens and still renders and accepts input. Check an ordinary
    launch again after closing the dock. Reinstall the regular IPK to roll back.

This experiment targets ordinary Luma launches. Existing redirects to an
active replacement Home still take precedence. The modal dock handles SDL events
while regular launcher updates wait until dismissal. Firmware handling of the two
surfaces and the timing of focus changes need hardware verification.

## Desktop

Run `pnpm assets` and `cargo run --bin luma`. Press F8 to exercise the second window or F9
for the focused launcher. Set `LUMA_SWITCHER=1` to exercise a cold start. Desktop previews use
sample apps and cannot verify webOS compositing.

`PROBE_FOCUS` sets the zero-based index of the active app or input. With `PROBE_INPUTS=1`,
use the optional `PROBE_APP_FOCUS` to set the app selection behind the list. For example, to
focus the second input above the third app:

```sh
LUMA_SWITCHER=1 PROBE_INPUTS=1 PROBE_FOCUS=1 PROBE_APP_FOCUS=2 pnpm dev
```

To preview Quick Settings with the picture mode list open (simulated TV values):

```sh
LUMA_SWITCHER=1 PROBE_QUICK=1 PROBE_FOCUS=1 PROBE_CHOICES=1 pnpm dev
```

For the native advanced panel use `PROBE_ADVANCED` with the zero-based category, optionally
select a row with `PROBE_FOCUS`, and open its editor with `PROBE_CHOICES=1`:

```sh
LUMA_SWITCHER=1 PROBE_ADVANCED=0 PROBE_FOCUS=1 pnpm dev
LUMA_SWITCHER=1 PROBE_ADVANCED=3 PROBE_FOCUS=0 pnpm dev
LUMA_SWITCHER=1 PROBE_ADVANCED=6 PROBE_FOCUS=1 PROBE_CHOICES=1 pnpm dev
```
