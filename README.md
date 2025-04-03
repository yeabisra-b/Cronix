# Cronix

Cronix is a Slint desktop app for one account's cron jobs on Debian and Ubuntu. It only lists jobs you create in Cronix. System cron starts the bundled runner, even while the window is closed.

## Build and install

Use a recent stable Rust toolchain (edition 2024, Rust 1.101 tested), a C compiler, pkg-config, fontconfig development files and dpkg-dev. From this directory run

```sh
./packaging/build-deb.sh
sudo apt install ./dist/cronix_0.2.0_amd64.deb
cronix
```

Use the package matching your machine's architecture. The build targets the local distribution. For the Debian 13 build use Debian 13 or Ubuntu 26.04 with the distribution's cron package. Unknown crontab implementations and versions without the Debian dry-run option are read-only. Zenity supplies the file picker. You can also enter the absolute path by hand.

Always launch the app as yourself. Installing the package does not create schedules. A development build uses the same account data and installed runner as the package. To test without touching your schedules, use the container tests below.

## Use

Use the **System**, **Light**, and **Dark** controls at the bottom of Jobs to choose the appearance. System follows the desktop color preference reported by Slint. When the desktop reports no preference Cronix uses light colors. Cronix saves the selection for this account.

Choose **New job**. Enter a name and a single-line shell command or pick an executable script with an absolute interpreter in its first line. Weekly defaults to Monday through Friday at 08:30. The expression field also accepts five numeric fields, lists, ranges and steps. Estimates follow the system time zone. Debian cron decides when to run, including during clock changes. Cronix does not replay jobs missed during sleep.

Editing the expression switches to **Custom**. If you explore other presets, return to **Custom** to recover the draft. Cronix rejects impossible dates such as February 31. A valid schedule can still have no match within the 21-year preview. Check the next runs before saving.

Select a job row to open its details and history. You can also Tab into the list and use the arrow keys, Page Up, Page Down, Home or End. Press Enter or Space to open the focused job. Choose **Jobs** to return to the same place in the list.

The list shows the job and schedule, schedule status and current activity, last completed run and next estimate. Open the job for **Delete**, **Edit**, **Pause** or **Resume**, and **Run now**. In History, **Clear finished** removes completed runs for that job and leaves active runs intact.

Confirm **Run now** to start a manual run. Press Escape or choose Cancel to leave a confirmation without making changes. A paused job can run manually without resuming its schedule. Pause and delete take effect after cron reloads and leave active processes alone. Overlapping foreground runs of one job are skipped, including across edits. Detached background work is outside this guarantee.

Both triggers use your account home as the working directory, PATH=/usr/bin:/bin, SHELL=/bin/sh, HOME, USER and LOGNAME. They have no terminal or desktop session. Shell commands run via /bin/sh -c. Script paths are passed directly. Standard output and error are discarded. Redirect them explicitly in your command if needed. History includes timestamps, duration, exit status or signal, launch errors and skips. An interrupted run's end time is when the missing runner was detected.

## Data and recovery

Cronix uses the home directory in the system account database. The private directory at `~/.local/share/cronix/` contains SQLite data, account and job locks, and short-lived recovery files. Commands are stored as plain text and may contain sensitive data. Avoid embedding credentials. Finished history expires after 30 days on subsequent maintenance. Old revisions can remain while referenced. Clearing history leaves the job definition intact.

Only enabled jobs appear in the marked block at the top of the crontab. It contains numeric schedules, the runner path, UUIDs and revisions. Outside bytes stay private. Each edit stages immutable revisions, validates the complete candidate, checks for concurrent edits, installs via stdin and reads back the result. A concurrent external editor can still race the final check. Avoid editing the crontab elsewhere during a save.

Opening the app never installs a schedule. **Unknown** indicates a read failure. **Needs review** indicates a mismatch. Use Review for removed schedules you want to restore. For unfamiliar or duplicate lines, inspect your own table with `crontab -e`. Leave unrelated content untouched. Pending changes reconcile against the previous and proposed blocks on the next successful read. If neither matches, the pre-change table stays in `previous.crontab`. A detected conflict outside the block can leave `conflict.crontab`. Check these files privately, merge only the changes you intend, and remove the conflict copy after review. Never install a stale full backup over new external edits.

## Remove

Before uninstalling, run this as **each account** that used Cronix. It pauses all its Cronix schedules while retaining scripts, definitions and history.

```sh
cronix --remove-schedules --yes
```

Resolve any reported conflict before uninstalling. Then use `sudo apt remove cronix`. Package removal does not edit any user's crontab or erase account data.

## Tests

```sh
cargo test --locked
cargo clippy --all-targets -- -D warnings
./packaging/build-deb.sh
./tests/release.sh
```

Core tests use temporary homes and fake crontab adapters. The release test needs Docker and builds disposable Debian and Ubuntu images. It installs a prerelease-labelled copy of the same payload and upgrades to the built package. It drives the desktop with Xvfb and xdotool, runs a real 90-second job every minute with the UI closed, checks history and overlap, and verifies the unrelated table after pause and deletion. The real-time wait takes up to three minutes. The container accounts and schedules are discarded on exit.
