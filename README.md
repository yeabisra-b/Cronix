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

