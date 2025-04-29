# Cronix desktop UI review

**28 December 2026 · Version 0.2.0 · All 13 findings addressed**

The findings below describe the original build. The table records the follow-up checks in the revised build. All test data and cron changes were confined to disposable containers.

| Findings | Verification after the fixes |
| --- | --- |
| 01, 05, 08 | The [Weekly editor](docs/ui-audit/fixed/restored.png) kept 06:15 after a custom expression. Required-field errors cleared during entry. The [wide Daily layout](docs/ui-audit/fixed/darkwide.png) kept the time together. |
| 02 | [February 31 disables Save](docs/ui-audit/fixed/inv.png). February 29 passes calendar validation. [Existing jobs with no match](docs/ui-audit/fixed/legacyfixed.png) display a warning without changing the user's crontab. |
| 03, 12 | End reached the final row. [Returning restored focus and scroll](docs/ui-audit/fixed/returnlast.png). The desktop test opens the last job, returns and deletes its immediate neighbor by keyboard selection. |
| 04, 07 | The [delete dialog](docs/ui-audit/fixed/lastdelete.png) shows the distinguishing suffix at 1050 × 680. A [separate focus ring](docs/ui-audit/fixed/primary.png) identifies the primary action. |
| 06 | The first preview advanced from [20:23](docs/ui-audit/fixed/preview1.png) to [20:24](docs/ui-audit/fixed/preview2.png) as the clock passed 20:23 UTC, without user input. |
| 09, 11, 13 | [Active status](docs/ui-audit/fixed/pausing.png) and completed durations fit on separate lines. [Running-only history](docs/ui-audit/fixed/onlyrunning.png) disables Clear finished. [Custom details](docs/ui-audit/fixed/nodup.png) show the expression once. |
| 10 | Calculated contrast for table headers reached 5.78∶1 in Light and 6.19∶1 in Dark. White on primary blue reached 6.08∶1 and 5.83∶1 respectively. |

## Original findings

| Priority | Findings | How to prioritize |
| --- | --- | --- |
| High | 01–04 | Prevent scheduling mistakes, inaccessible jobs and ambiguous deletion. |
| Medium | 05–10 | Make times, validation, keyboard focus and run status reliable to read. |
| Low | 11–13 | Remove unnecessary actions, repeated scrolling and duplicate text. |

## High priority

### 01 · Switching to Weekly overwrites a custom time

In **New job**, enter `15 6 * * 1-5` in **Cron expression**. The preview shows weekdays at 06:15. Choose **Weekly**, then **Custom**. Weekly uses the previous control values of 08:30, and Custom retains the replacement expression `30 8 * * 1-5`. Saving at that point would schedule the job 2 hours and 15 minutes later than entered.

**Fix and verify.** Populate matching presets from the current expression. Preserve the custom draft when exploring other presets. Switching between these two views without editing the time should keep all three preview timestamps unchanged.

[Original draft](docs/ui-audit/custom.png) · [Weekly](docs/ui-audit/preset.png) · [Back in Custom](docs/ui-audit/backcustom.png) · [Preset selection](ui/editor.slint#L86) · [Preset detection](src/editor.rs#L78)

### 02 · An impossible calendar date can appear as Enabled

Enter a name, a harmless command such as `/bin/true`, and `0 0 31 2 *` for February 31. The preview says “No match in the next 21 years.” **Save job** stays available. The confirmation omits the warning, and the saved row shows a green **Enabled** indicator with a dash under **Next**.

**Fix and verify.** Flag impossible dates beside the expression and prevent enabling them. Carry any unresolved preview warning into confirmation. Distinguish a missing future match from a paused job in the list. Verify February 31 is flagged and February 29 still previews a leap year.

[Editor](docs/ui-audit/feb.png) · [Confirmation](docs/ui-audit/no-match.png) · [Saved job](docs/ui-audit/impossible.png) · [Preview](src/editor.rs#L12) · [Save button](ui/app.slint#L122)

### 03 · Keyboard navigation skips jobs below the visible list

At 1080 × 700 with 12 jobs, Tab through the list to row 7. Down, Page Down and End leave focus on that row. Tab moves to **System** in the footer. Scrolling with the mouse reveals five more jobs. A keyboard user cannot reach those jobs through the tested controls.

**Fix and verify.** Track selection across the entire list and scroll the focused row into view. Verify that a keyboard user can reach, open and return from the last job, then leave the list in either direction.

[Row 7 focused](docs/ui-audit/seventh.png) · [Next Tab](docs/ui-audit/footer.png) · [Remaining rows](docs/ui-audit/bottom.png) · [List and key handling](ui/jobs.slint#L49)

### 04 · Long names hide which job will be deleted

At 1050 × 680, open a job named “Nightly customer account reconciliation and invoice export for the production database - region A”. Its detail heading drops the region and compresses the status to “En…”. Choose **Delete**. The dialog cuts the name off even earlier. Jobs sharing a prefix and schedule would be indistinguishable here. The test stopped at confirmation.

**Fix and verify.** Give the status enough space and show the full name in a wrapping or scrollable confirmation field. Test two names ending in “region A” and “region B” and verify the distinguishing suffix is visible before deletion.

[Details](docs/ui-audit/long.png) · [Delete dialog](docs/ui-audit/delete.png) · [Heading](ui/history.slint#L19) · [Dialog title](ui/app.slint#L240) · [Label overflow](ui/controls.slint#L44)

## Medium priority

### 05 · Hour and minute fields drift apart as the window grows

Choose **Daily** and widen the editor. At 1440 × 900 the hour and minute boxes begin about 618 pixels apart. The colon stays beside the hour. Even the default Weekly view leaves a large gap, making the minutes look unrelated to the hour.

**Fix and verify.** Keep both inputs and the colon in one compact, non-stretching group. Put extra width after the group. Check Daily, Weekly and Monthly at the minimum and wide sizes.

[Weekly at 1080 × 700](docs/ui-audit/new.png) · [Daily at 1440 × 900](docs/ui-audit/wide.png) · [Time layout](ui/editor.slint#L88)

### 06 · Next 3 runs can include a time that has passed

Enter `* * * * *` and leave the editor untouched across a minute boundary. At 18:57:02 UTC the first preview was still 18:57. Adding a trailing space at 18:57:04 advanced it to 18:58. The periodic refresh skips the editor.

**Fix and verify.** Recompute valid previews when the minute changes and on wake. Leave the draft and cursor intact. An idle every-minute preview should always start at the next minute.

[After the minute changed](docs/ui-audit/stale.png) · [After adding a space](docs/ui-audit/recompute.png) · [Preview timer](src/main.rs#L664) · [Preview calculation](src/editor.rs#L12)

### 07 · Keyboard focus disappears on the primary confirmation button

Open a valid **Save job** confirmation with the pointer away from the buttons. Cancel has a blue outline. Press Tab once. The outline disappears and Save job looks unchanged, although Enter now saves. A pixel comparison found changes only around Cancel. The primary button uses the same blue for its focus border and fill.

**Fix and verify.** Draw a contrasting focus ring outside the fill, with a visible gap. Tab and Shift+Tab through the dialog in both themes and ensure exactly one button visibly has focus.

[Initial focus](docs/ui-audit/confirm.png) · [After Tab](docs/ui-audit/tab.png) · [Button colors](ui/controls.slint#L108)

### 08 · A corrected field still shows an error

Choose **Save job** on a blank form. Fill in **Name** and **Command**. The banner still says “Enter a job name” while both values are visible. The next save proceeds to confirmation, leaving users to guess whether the entry was accepted.

**Fix and verify.** Associate required-field errors with the relevant field and clear them once it is valid. Keep unrelated system errors visible. Repeat with an empty command.

[Corrected form](docs/ui-audit/corrected.png) · [Field bindings](ui/editor.slint#L45) · [Validation](src/main.rs#L373) · [Banner clearing](src/main.rs#L519)

### 09 · Status and Last run lose useful values even when space is available

Pause a job while a manual run is active. **Status** reads “Paused · Running since …” with the start time missing. A previous-day success lasting 11 minutes 30 seconds also ends in “11m…” in **Last run** at 1440 × 900. The two columns stay fixed at 180 and 210 pixels while the job name column grows.

**Fix and verify.** Let those columns share spare width or use a second line for timing. Check that the running start time and complete duration remain readable with short and long names.

[Paused during a run](docs/ui-audit/paused.png) · [Wide list](docs/ui-audit/manywide.png) · [Column widths](ui/jobs.slint#L95) · [Row values](ui/jobs.slint#L123)

### 10 · Small labels and primary actions have low contrast

Compare the Jobs headers and editor hints in Light and Dark. Contrast calculated from the theme colors is 3.26∶1 for light table headers on white and 2.98∶1 for dark headers on the card. White text on primary blue measures 4.02∶1 in Light and 3.65∶1 in Dark. The small print includes the time zone and the warning that output is discarded.

**Fix and verify.** Increase contrast for secondary text and primary button labels. Use 4.5∶1 as a design target for normal-sized text. Check each foreground against its actual surface in both themes.

[Light editor](docs/ui-audit/new.png) · [Dark editor](docs/ui-audit/wide.png) · [Dark table](docs/ui-audit/impossible.png) · [Palette](ui/controls.slint#L9)

## Low priority

### 11 · Clear finished is available with only a running job

Start a new job with `sleep 45` using **Run now**. While its only history row is Running, **Clear finished** opens a destructive confirmation even though there are zero finished runs.

**Fix and verify.** Enable the action only when at least one row has finished. Check the empty, running-only and mixed states.

[Running only](docs/ui-audit/running.png) · [Clear dialog](docs/ui-audit/nothing.png) · [Current condition](ui/app.slint#L192) · [Deletion condition](src/storage.rs#L171)

### 12 · Returning from a job loses the scroll position

Scroll to the last of 12 jobs, open it, then choose **Jobs**. The list starts again at row 1, making it tedious to inspect neighboring jobs.

**Fix and verify.** Restore the selected job and scroll position on return. If the job was deleted, select a nearby surviving row.

[Before opening the last job](docs/ui-audit/bottom.png) · [After returning](docs/ui-audit/returned.png) · [Page switching](ui/app.slint#L157)

### 13 · Details repeat custom cron expressions

Open a job whose schedule has no friendly summary. The detail line shows the expression twice, for example `0 0 31 2 *  (0 0 31 2 *)`. This also consumes space needed for the next run.

**Fix and verify.** Append the raw expression only when the summary differs. Keep both pieces for readable summaries such as “Weekdays at 08:30”.

[Duplicate expression](docs/ui-audit/long.png) · [Readable summary](docs/ui-audit/ran.png) · [Formatting](ui/history.slint#L39) · [Summary fallback](src/main.rs#L68)

## Documentation and test updates

[Usage instructions](README.md#L21) now cover the footer appearance controls, job actions, keyboard navigation and custom drafts. The [desktop test](tests/desktop.sh) and [release journey](tests/journey.sh) use [shared UI targets](tests/ui.sh). Desktop checks passed on Debian 13 and Ubuntu 26.04, including the long-list regression. Both scheduled-run tests recorded a successful 90-second run and a skipped overlap, then passed upgrade and removal checks.

## Original review conditions

The packaged Debian 0.2.0 executable matched the local release executable after stripping symbols. Testing used Debian 13.8, Xvfb, xdotool, UTC, light and dark themes, and 1050 × 680, 1080 × 700 and 1440 × 900 windows. Screenshots are from the running application. Ten synthetic paused jobs with previous-day history supplemented two jobs created through the UI for scrolling and duration checks.

All writes and manual runs stayed inside disposable containers. The desktop session had no systemd service manager, so “Cron service unknown” was expected. The review covered the desktop UI. It did not verify unattended cron execution, Ubuntu rendering or screen-reader behavior. The original review did not modify the application or the host account schedules.
