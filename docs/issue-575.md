# LG B8 switcher test for issue #575

This is a diagnostic build from `d166c55` with extra logging. It uses Luma's existing
ID and version (3.27.0), so installing it replaces the launcher. Keep the official IPK
for rollback. No changes to Home Chooser or your button mappings are needed.

Sign in to GitHub and download the **test IPK + SHA-256 checksum** ZIP from the bot
comment on the diagnostic PR. Extract it and install the `.ipk` with webOS Dev Manager.
Fully close Luma after installation.
Use the same SSH session for both tests. Start with Live TV playing.

## A. Current window mode

Run this in the TV shell:

```sh
dock() {
  luna-send -n 1 luna://com.webos.applicationManager/launch '{"id":"com.ecklf.luma","params":{"lumaSwitcher":true}}'
}
dock
```

Note whether the dock appears, whether picture and sound continue, and whether Back works.
If the dock appears, dismiss it with Back. If nothing appears, wait 25 seconds so an
invisible dock can time out. Find the new log:

```sh
log=
for dir in /media/developer/com.ecklf.luma /media/developer/temp/com.ecklf.luma /media/internal/.com.ecklf.luma; do
  if [ -f "$dir/luma-575.log" ]; then log="$dir/luma-575.log"; break; fi
done
echo "$log"
[ -n "$log" ] && tail -40 "$log"
```

If the path is empty, stop here and report that no log appeared. Please include
the launch response and any relevant SAM errors from `/var/log/messages`.

## B. Fullscreen overlay

With Live TV still playing, run:

```sh
[ -n "$log" ] && touch "${log%/*}/luma-575-fullscreen" && dock
```

Repeat the observations from A. Dismiss the dock or wait 25 seconds. Remove the
test marker and read the log:

```sh
[ -n "$log" ] && rm -f "${log%/*}/luma-575-fullscreen"
[ -n "$log" ] && tail -80 "$log"
```

If possible, also open Luma normally, return to Live TV, and run `dock` again.
Report which attempts worked and share the relevant log lines. `first swap returned`
means SDL returned from the swap call. Only you can confirm what appeared on the TV.

## Optional: Homebrew Channel timeout

Skip this if the TV is working normally. If the timeout recurs during ordinary use,
note which action preceded it and capture `tail -80 "$log"` before rebooting.
Please avoid repeating a save or restore after a timeout. The original change may
already have been applied. Do not share `preferences.json`, backups or mapping files.

## Cleanup

Reinstall the official Luma IPK and fully close and reopen the app. Once you have
saved the log, remove the diagnostic files in the same SSH session:

```sh
[ -n "$log" ] && rm -f "${log%/*}/luma-575-fullscreen" "$log"
```
