mod editor;
use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, Local};
use cronix::{
    Db, Definition, Job, Run,
    cron::{Crontab, RUNNER, SystemCron},
    manager::{Change, State},
    schedule::Schedule,
};
use editor::preview;
use slint::{ComponentHandle, Model, SharedString, Timer, TimerMode};
use std::{
    path::Path,
    process::{Command, Stdio},
    thread,
    time::Duration,
};
use uuid::Uuid;

slint::slint! { #[edition = "1.19"] export { App, JobRow, HistoryRow, ReviewField } from "ui/app.slint"; }

fn stamp(ms: i64) -> DateTime<Local> {
    DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .with_timezone(&Local)
}
fn short(time: DateTime<Local>) -> SharedString {
    let format = match (time.date_naive() - Local::now().date_naive()).num_days() {
        0 => "Today %H:%M",
        1 => "Tomorrow %H:%M",
        _ => "%b %e %H:%M",
    };
    time.format(format).to_string().into()
}
fn precise(ms: i64) -> SharedString {
    stamp(ms)
        .format("%Y-%m-%d %H:%M:%S%.3f %:z")
        .to_string()
        .into()
}
fn duration(value: Option<i64>) -> SharedString {
    match value {
        None => "—".into(),
        Some(ms) if ms < 1000 => format!("{ms} ms").into(),
        Some(ms) if ms >= 60000 => format!("{}m {}s", ms / 60000, ms / 1000 % 60).into(),
        Some(ms) => format!("{:.1} s", ms as f64 / 1000.).into(),
    }
}
fn history(r: Run) -> HistoryRow {
    HistoryRow {
        result: r.result.into(),
        trigger: format!("{} · v{}", r.trigger, r.revision).into(),
        start: stamp(r.started)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string()
            .into(),
        end: r.finished.map(precise).unwrap_or_else(|| "—".into()),
        duration: duration(r.duration),
        detail: r
            .reason
            .or_else(|| r.code.map(|n| format!("Exit {n}")))
            .or_else(|| r.signal.map(|n| format!("Signal {n}")))
            .unwrap_or_default()
            .into(),
    }
}

fn summary(expr: &str) -> String {
    let parts: Vec<_> = expr.split_whitespace().collect();
    if let [m, h, d, "*", w] = parts.as_slice()
        && let Ok(min) = m.parse::<u8>()
    {
        if *h == "*" && *d == "*" && *w == "*" {
            return format!("Hourly at :{min:02}");
        }
        if let Ok(hour) = h.parse::<u8>() {
            let when = match (*d, *w) {
                ("*", "*") => "Daily".to_string(),
                ("*", "1-5") => "Weekdays".to_string(),
                ("*", "0" | "7") => "Sundays".to_string(),
                (day, "*") if day.parse::<u8>().is_ok() => format!("Monthly, day {day}"),
                _ => return expr.to_string(),
            };
            return format!("{when} at {hour:02}:{min:02}");
        }
    }
    if expr == "* * * * *" {
        return "Every minute".into();
    }
    if let [m, "*", "*", "*", "*"] = parts.as_slice()
        && let Some(n) = m.strip_prefix("*/").and_then(|v| v.parse::<u8>().ok())
        && n > 1
        && 60 % n == 0
    {
        return format!("Every {n} minutes");
    }
    expr.to_string()
}

fn job_row(db: &Db, job: Job, state: &State) -> Result<JobRow> {
    let id = job.id;
    let missing = matches!(state,State::Missing(ids) if ids.contains(&id));
    let status = match state {
        State::Unknown(_) => "Unknown",
        State::Review => "Needs review",
        _ if missing => "Needs review",
        _ if job.enabled => "Enabled",
        _ => "Paused",
    };
    let active = db.active(id)?;
    let last = db.last(id)?;
    let next = if status == "Enabled" {
        Schedule::parse(&job.def.schedule)?
            .next(Local::now(), 1)
            .first()
            .cloned()
            .map(short)
    } else {
        None
    };
    let no_match = status == "Enabled" && next.is_none();
    Ok(JobRow {
        id: id.to_string().into(),
        rev: job.revision.try_into()?,
        enabled: job.enabled,
        script: job.def.script,
        name: job.def.name.into(),
        command: job.def.command.into(),
        summary: summary(&job.def.schedule).into(),
        schedule: job.def.schedule.into(),
        status: if no_match { "No next run" } else { status }.into(),
        missing,
        activity: active
            .map(|t| format!("Running since {}", stamp(t).format("%H:%M")))
            .unwrap_or_else(|| "Idle".into())
            .into(),
        last: last
            .as_ref()
            .map(|r| short(stamp(r.started)))
            .unwrap_or_else(|| "No recorded run".into()),
        result: last
            .as_ref()
            .map(|r| r.result.as_str())
            .unwrap_or("—")
            .into(),
        duration: duration(last.and_then(|r| r.duration)),
        next: next.unwrap_or_else(|| {
            if no_match {
                "No match in 21 years"
            } else {
                "—"
            }
            .into()
        }),
    })
}

fn job(row: JobRow) -> Result<Job> {
    Ok(Job {
        id: row.id.parse()?,
        revision: row.rev.into(),
        enabled: row.enabled,
        def: Definition {
            name: row.name.into(),
            schedule: row.schedule.into(),
            script: row.script,
            command: row.command.into(),
        },
    })
}

struct Snapshot {
    appearance: i32,
    jobs: Vec<JobRow>,
    runs: Vec<HistoryRow>,
    has_finished: bool,
    notice: String,
    writable: bool,
    restorable: bool,
    home: String,
    service: &'static str,
    zone_short: String,
}

fn snapshot(selected: Option<Uuid>) -> Result<Snapshot> {
    let mut db = Db::current()?;
    db.maintain()?;
    let cron = SystemCron::new(&db.user);
    let (state, jobs) = db.inspect(&cron)?;
    let mut rows = jobs
        .into_iter()
        .map(|j| job_row(&db, j, &state))
        .collect::<Result<Vec<_>>>()?;
    rows.sort_by_key(|j| j.name.to_lowercase());
    let runs = if let Some(id) = selected {
        db.history(id)?
    } else {
        vec![]
    };
    let backend = cron.writable();
    let mut notice=match &state{
        State::Verified=>String::new(),
        State::Unknown(e)=>e.clone(),
        State::Review=>"Needs review. Unexpected Cronix block or pending change. Check the marked lines with crontab -e before editing.".into(),
        State::Missing(_)=>"Needs review. Cronix schedules were removed outside the app. Review the missing entries before restoring.".into(),
    };
    let available = Path::new(RUNNER).is_file();
    if notice.is_empty() {
        if let Err(e) = &backend {
            notice = e.to_string();
        } else if !available {
            notice = "Runner missing. Install the Cronix package before scheduling.".into();
        } else if db.has_conflict_copy() {
            notice="Check external edits before retrying. Recovery copy saved at ~/.local/share/cronix/conflict.crontab.".into();
        }
    }
    let writable = backend.is_ok() && available;
    Ok(Snapshot {
        appearance: db.appearance()?,
        jobs: rows,
        has_finished: runs.iter().any(|run| run.finished.is_some()),
        runs: runs.into_iter().map(history).collect(),
        notice,
        home: db.home.display().to_string(),
        service: SystemCron::service(),
        zone_short: format!("UTC{}", Local::now().format("%:z")),
        writable: writable && state == State::Verified,
        restorable: writable && matches!(state, State::Missing(_)),
    })
}

fn refresh(ui: &App) {
    if ui.get_busy()
        || !ui.get_pending().is_empty()
        || ui.get_refreshing()
        || !matches!(&*ui.get_page(), "jobs" | "history")
    {
        return;
    }
    ui.set_refreshing(true);
    let selection = if ui.get_page() == "history" {
        ui.get_selected().id.parse().ok()
    } else {
        None
    };
    let weak = ui.as_weak();
    thread::spawn(move || {
        let result = snapshot(selection);
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_refreshing(false);
            if ui.get_busy()
                || !ui.get_pending().is_empty()
                || !matches!(&*ui.get_page(), "jobs" | "history")
            {
                return;
            }
            let data = match result {
                Ok(data) => data,
                Err(error) => {
                    ui.set_problem(format!("{error:#}").into());
                    ui.set_writable(false);
                    return;
                }
            };
            if !ui.get_loaded() {
                ui.set_theme_mode(data.appearance);
            }
            ui.set_loaded(true);
            ui.set_service(data.service.into());
            ui.set_home(data.home.into());
            ui.set_zone_short(data.zone_short.into());
            ui.set_writable(data.writable);
            ui.set_restorable(data.restorable);
            ui.set_notice(data.notice.into());
            if ui.get_page() == "history" {
                let id = ui.get_selected().id;
                if selection != id.parse().ok() {
                    refresh(&ui);
                    return;
                }
                if let Some(row) = data.jobs.iter().find(|j| j.id == id) {
                    ui.set_selected(row.clone());
                    if !ui.get_runs().iter().eq(data.runs.iter().cloned()) {
                        ui.set_has_finished(data.has_finished);
                        ui.set_runs(data.runs.as_slice().into());
                    }
                } else {
                    ui.set_page("jobs".into());
                }
            }
            if !ui.get_jobs().iter().eq(data.jobs.iter().cloned()) {
                // Keep the same job through sort changes, or its nearest
                // neighbor when it has been deleted.
                let index = ui.get_job_index();
                if index >= 0 {
                    let previous = ui.get_jobs().row_data(index as usize);
                    let next = previous
                        .and_then(|row| data.jobs.iter().position(|j| j.id == row.id))
                        .map_or(index, |i| i as i32);
                    ui.set_job_index(next.min(data.jobs.len() as i32 - 1));
                }
                ui.set_jobs(data.jobs.as_slice().into());
            }
        });
    });
}

fn draft(ui: &App) -> Definition {
    Definition {
        name: ui.get_job_name().into(),
        schedule: ui.get_expression().into(),
        command: ui.get_command().into(),
        script: ui.get_script(),
    }
}
fn field(label: &str, value: &str, code: bool) -> ReviewField {
    ReviewField {
        label: label.into(),
        value: value.into(),
        code,
    }
}
fn ask(ui: &App, action: &str) -> Result<()> {
    let row = ui.get_selected();
    let (title, label, explanation, details): (String, &str, String, Vec<ReviewField>) =
        match action {
            "run" => (
                "Run job now?".into(),
                "Run now",
                format!(
                    "Runs v{} in {}. The schedule stays unchanged; overlapping runs are skipped.",
                    row.rev,
                    ui.get_home()
                ),
                vec![field("Job", &row.name, false), field(
                    if row.script { "Script" } else { "Command" },
                    &row.command,
                    true,
                )],
            ),
            "delete" => (
                "Delete job?".into(),
                "Delete",
                "Removes this job and its schedule. Your script on disk and any active run stay intact.".into(),
                vec![field("Job", &row.name, false), field("Schedule", &row.schedule, true)],
            ),
            "toggle" => {
                if row.enabled {
                    (
                        "Pause job?".into(),
                        "Pause",
                        "Stops future scheduled starts after cron reloads. Any active run will finish.".into(),
                        vec![field("Job", &row.name, false)],
                    )
                } else {
                    Schedule::parse(&row.schedule)?.validate_calendar()?;
                    (
                        "Resume job?".into(),
                        "Resume",
                        "Enables this schedule again after cron reloads.".into(),
                        vec![field("Job", &row.name, false), field("Schedule", &row.schedule, true)],
                    )
                }
            }
            "clear" => (
                "Clear finished runs?".into(),
                "Clear",
                "Removes completed history for this job. Active runs stay intact.".into(),
                vec![field("Job", &row.name, false)],
            ),
            "save" => {
                let d = draft(ui);
                ui.set_show_required(true);
                if d.name.trim().is_empty() || d.command.trim().is_empty() {
                    return Ok(());
                }
                ensure!(
                    ui.get_validation().is_empty(),
                    "Fix the schedule before saving."
                );
                Schedule::parse(&d.schedule)?.validate_calendar()?;
                let mut details = vec![
                    field("Job", d.name.trim(), false),
                    field("Schedule", &d.schedule, true),
                    field(if d.script { "Script" } else { "Command" }, &d.command, true),
                ];
                if ui.get_preview().row_count() == 0 {
                    details.push(field("Next run", "No match in the next 21 years.", false));
                }
                if !ui.get_creating() {
                    details.push(field("Replaces", &format!("v{} · {}", row.rev, row.schedule), true));
                }
                (
                    if ui.get_creating() {
                        "Save job?".into()
                    } else {
                        "Update job?".into()
                    },
                    "Save job",
                    "Cronix verifies the installed crontab before marking this saved. Avoid storing secrets.".into(),
                    details,
                )
            }
            "restore" => {
                let list = ui
                    .get_jobs()
                    .iter()
                    .filter(|j| j.missing)
                    .map(|j| field(&j.name, &j.schedule, true))
                    .collect();
                (
                    "Restore missing schedules?".into(),
                    "Restore",
                    "Restores only the listed Cronix entries removed outside the app.".into(),
                    list,
                )
            }
            _ => bail!("Unknown request"),
        };
    ui.set_question(title.into());
    ui.set_confirm_label(label.into());
    ui.set_explanation(explanation.into());
    ui.set_details(details.as_slice().into());
    ui.set_pending(action.into());
    Ok(())
}

