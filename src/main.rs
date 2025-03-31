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

