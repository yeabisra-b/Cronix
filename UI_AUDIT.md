# Cronix desktop UI review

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

