use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Datelike, TimeZone};

#[derive(Debug)]
pub struct Schedule {
    pub expression: String,
    fields: [u64; 5],
    pub either_day: bool,
}

fn number(text: &str, lo: u32, hi: u32) -> Result<u32> {
    ensure!(text.bytes().all(|b| b.is_ascii_digit()), "Use numbers only");
    let n = text.parse::<u32>().context("Expected a number")?;
    ensure!((lo..=hi).contains(&n), "Expected {lo} to {hi}");
    Ok(n)
}

fn field(text: &str, lo: u32, hi: u32) -> Result<u64> {
    let mut bits = 0;
    for item in text.split(',') {
        let (range, step) = match item.split_once('/') {
            Some((r, s)) => (r, number(s, 1, i32::MAX as u32)?),
            None => (item, 1),
        };
        let (start, end) = if range == "*" {
            (lo, hi)
        } else if let Some((a, b)) = range.split_once('-') {
            (number(a, lo, hi)?, number(b, lo, hi)?)
        } else {
            ensure!(!item.contains('/'), "Steps require * or a range");
            let n = number(range, lo, hi)?;
            (n, n)
        };
        ensure!(start <= end, "Range must be ascending");
        for n in (start..=end).step_by(step as usize) {
            bits |= 1u64 << n;
        }
    }
    Ok(bits)
}

impl Schedule {
    pub fn parse(input: &str) -> Result<Self> {
        ensure!(
            input.len() <= 800
                && input
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b' ' | b'\t' | b'*' | b',' | b'/' | b'-')),
            "Use five numeric cron fields, lists, ranges or steps"
        );
        let parts: Vec<_> = input.split_ascii_whitespace().collect();
        ensure!(
            parts.len() == 5,
            "Expected minute, hour, day, month and weekday"
        );
        let mut fields = [0; 5];
        for (i, (name, lo, hi)) in [
            ("Minute", 0, 59),
            ("Hour", 0, 23),
            ("Day", 1, 31),
            ("Month", 1, 12),
            ("Weekday", 0, 7),
        ]
        .into_iter()
        .enumerate()
        {
            fields[i] = field(parts[i], lo, hi).context(name)?;
        }
        if fields[4] & (1 << 7) != 0 {
            fields[4] |= 1;
        }
        // Debian checks the first character, even with wildcard steps.
        let either_day = !parts[2].starts_with('*') && !parts[4].starts_with('*');
        Ok(Self {
            expression: parts.join(" "),
            fields,
            either_day,
        })
    }

    // Keep parsing separate so older, impossible schedules can still be
    // inspected, paused, edited and removed. A finite preview is not proof
    // that a date is impossible (e.g. leap days restricted by weekday).
    pub fn validate_calendar(&self) -> Result<()> {
        const DAYS: [u32; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        // With OR semantics the weekday alone suffices. Otherwise any
        // selected weekday can eventually coincide with a valid date.
        let first_day = self.fields[2].trailing_zeros();
        ensure!(
            self.either_day
                || DAYS.iter().enumerate().any(|(i, days)| {
                    self.fields[3] & (1 << (i + 1)) != 0 && first_day <= *days
                }),
            "No valid date. Choose a day that exists in the selected month."
        );
        Ok(())
    }

    pub fn next<T: TimeZone>(&self, after: DateTime<T>, count: usize) -> Vec<DateTime<T>> {
        let has = |i: usize, n: u32| self.fields[i] & (1u64 << n) != 0;
        let mut result = Vec::new();
        let mut date = after.date_naive();
        let zone = after.timezone();
        // Includes three leap days even across a non-leap century year.
        for _ in 0..(21 * 366) {
            let dom = has(2, date.day());
            let dow = has(4, date.weekday().num_days_from_sunday());
            if has(3, date.month())
                && (if self.either_day {
                    dom || dow
                } else {
                    dom && dow
                })
            {
                for h in (0..24).filter(|h| has(1, *h)) {
                    for m in (0..60).filter(|m| has(0, *m)) {
                        let local = date.and_hms_opt(h, m, 0).unwrap();
                        if let Some(time) = zone.from_local_datetime(&local).earliest()
                            && time > after
                        {
                            result.push(time);
                            if result.len() == count {
                                return result;
                            }
                        }
                    }
                }
            }
            let Some(next) = date.succ_opt() else { break };
            date = next;
        }
        result
    }
}

