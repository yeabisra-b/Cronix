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

