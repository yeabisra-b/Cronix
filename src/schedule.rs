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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    #[test]
    fn calendar_respects_lists_leap_days_and_weekday_rules() {
        for expr in ["0 0 31 2 *", "0 0 31 4,6,9,11 *", "0 0 30-31 2 */2"] {
            assert!(
                Schedule::parse(expr).unwrap().validate_calendar().is_err(),
                "{expr}"
            );
        }
        for expr in ["0 0 29 2 *", "0 0 31 2,3 *", "0 0 1,31 2 *", "0 0 31 2 1"] {
            Schedule::parse(expr).unwrap().validate_calendar().unwrap();
        }
    }
    #[test]
    fn previews() {
        let now = Utc.with_ymd_and_hms(2026, 12, 25, 8, 30, 0).unwrap();
        let days = |s: &str| {
            Schedule::parse(s)
                .unwrap()
                .next(now, 3)
                .iter()
                .map(|d| d.format("%d %H:%M").to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(days("30 8 * * 1-5"), ["28 08:30", "29 08:30", "30 08:30"]);
        assert_eq!(days("0 0 26 * 7"), ["26 00:00", "27 00:00", "03 00:00"]);
        assert_eq!(
            days("1-9/3,30 9 */2 12 0"),
            ["27 09:01", "27 09:04", "27 09:07"]
        );
        assert!(days("0 0 30 2 *").is_empty());
    }
    #[test]
    fn invalid() {
        for s in [
            "* * * *",
            "0 0 1 1 1\n",
            "* * * * * bad",
            "0 24 * * *",
            "*/0 * * * *",
            "0 0 1 0 *",
            "* * * * 8",
            "* 2-1 * * *",
            "1,,2 * * * *",
            "1/2 * * * *",
        ] {
            assert!(Schedule::parse(s).is_err(), "{s}");
        }
    }
}
