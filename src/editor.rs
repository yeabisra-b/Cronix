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

fn preset(ui: &App) -> Result<String> {
    let minute = ui
        .get_minute()
        .parse::<u8>()
        .context("Minute: enter 0 to 59")?;
    ensure!(minute <= 59, "Minute: enter 0 to 59");
    if ui.get_preset() == 0 {
        return Ok(format!("{minute} * * * *"));
    }
    let hour = ui.get_hour().parse::<u8>().context("Hour: enter 0 to 23")?;
    ensure!(hour <= 23, "Hour: enter 0 to 23");
    Ok(match ui.get_preset() {
        1 => format!("{minute} {hour} * * *"),
        2 => {
            let days = ui
                .get_days()
                .iter()
                .enumerate()
                .filter(|&(_, on)| on)
                .map(|(i, _)| (i + 1).to_string())
                .collect::<Vec<_>>()
                .join(",");
            ensure!(!days.is_empty(), "Weekday: select at least one day");
            let days = if days == "1,2,3,4,5" { "1-5" } else { &days };
            format!("{minute} {hour} * * {days}")
        }
        _ => format!("{minute} {hour} {} * *", ui.get_month_day()),
    })
}

#[derive(Debug)]
struct Preset {
    index: i32,
    hour: u8,
    minute: u8,
    month_day: i32,
    days: [bool; 7],
}

// Detect only schedules that can be represented by the controls. Keep the
// original expression intact until the user changes a control.
fn detect(expr: &str) -> Option<Preset> {
    let fields = expr.split_ascii_whitespace().collect::<Vec<_>>();
    let &[minute, hour, day, "*", weekday] = fields.as_slice() else {
        return None;
    };
    let mut p = Preset {
        index: 0,
        hour: 8,
        minute: minute.parse().ok()?,
        month_day: 1,
        days: [true, true, true, true, true, false, false],
    };
    if hour == "*" && day == "*" && weekday == "*" {
        return Some(p);
    }
    p.hour = hour.parse().ok()?;
    p.index = match (day, weekday) {
        ("*", "*") => 1,
        ("*", w) => {
            p.days.fill(false);
            for piece in w.split(',') {
                let (start, end) = piece.split_once('-').unwrap_or((piece, piece));
                let (a, b) = (start.parse::<usize>().ok()?, end.parse::<usize>().ok()?);
                if a > b || b > 7 {
                    return None;
                }
                for n in a..=b {
                    p.days[(n + 6) % 7] = true;
                }
            }
            2
        }
        (d, "*") => {
            p.month_day = d.parse().ok()?;
            3
        }
        _ => return None,
    };
    Some(p)
}

fn set_controls(ui: &App, p: Preset) {
    ui.set_hour(format!("{:02}", p.hour).into());
    ui.set_minute(format!("{:02}", p.minute).into());
    ui.set_month_day(p.month_day);
    ui.set_days(p.days.as_slice().into());
}

pub fn load(ui: &App, expr: &str) {
    let p = detect(expr).unwrap_or(Preset {
        index: 4,
        hour: 8,
        minute: 30,
        month_day: 1,
        days: [true, true, true, true, true, false, false],
    });
    ui.set_expression(expr.into());
    ui.set_preset(p.index);
    ui.set_has_custom(false);
    set_controls(ui, p);
    preview(ui);
}

pub fn choose(ui: &App, index: i32) {
    if ui.get_preset() == index {
        return;
    }
    if ui.get_preset() == 4 {
        // Keep even an incomplete draft while the user explores presets.
        let expr = ui.get_expression();
        ui.set_custom_expression(expr.clone());
        ui.set_has_custom(true);
        if ui.get_validation().is_empty()
            && let Some(p) = detect(&expr)
        {
            set_controls(ui, p);
        }
    }
    ui.set_preset(index);
    if index == 4 {
        if ui.get_has_custom() {
            ui.set_expression(ui.get_custom_expression());
        }
        preview(ui);
    } else {
        generate(ui);
    }
}

pub fn generate(ui: &App) {
    match preset(ui) {
        Ok(expr) => {
            ui.set_expression(expr.into());
            preview(ui);
        }
        Err(e) => invalidate(ui, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_retains_presets_and_sunday_aliases() {
        assert_eq!(detect("5 * * * *").unwrap().index, 0);
        assert_eq!(detect("15 3 * * *").unwrap().index, 1);
        let p = detect("30 8 * * 1-5").unwrap();
        assert_eq!((p.index, p.hour, p.minute), (2, 8, 30));
        assert_eq!(p.days, [true, true, true, true, true, false, false]);
        assert_eq!(
            detect("0 4 * * 0,3").unwrap().days,
            detect("0 4 * * 3,7").unwrap().days
        );
        assert_eq!(detect("5 9 24 * *").unwrap().month_day, 24);
        for expr in ["0 8 1 * 1", "0 8 * 2 3", "*/5 * * * *", "0 3 * * */2"] {
            assert!(detect(expr).is_none());
        }
    }
}
