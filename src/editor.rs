use crate::{App, Schedule};
use anyhow::{Context, Result, ensure};
use chrono::Local;
use slint::{Model, SharedString};

pub fn invalidate(ui: &App, error: String) {
    ui.set_validation(error.into());
    ui.set_preview(Default::default());
    ui.set_either_day(false);
}

pub fn preview(ui: &App) {
    let expression = ui.get_expression();
    let s = match Schedule::parse(&expression) {
        Ok(s) => s,
        Err(e) => {
            invalidate(ui, format!("{e:#}"));
            return;
        }
    };
    if let Err(e) = s.validate_calendar() {
        invalidate(ui, e.to_string());
        return;
    }
    let now = Local::now();
    ui.set_zone_short(format!("UTC{}", now.format("%:z")).into());
    let times: Vec<SharedString> = s
        .next(now, 3)
        .into_iter()
        .map(|t| t.format("%a, %d %b %Y  ·  %H:%M").to_string().into())
        .collect();
    ui.set_preview(times.as_slice().into());
    ui.set_either_day(s.either_day);
    ui.set_validation("".into());
}

