use crate::Job;
use anyhow::{Context, Result, bail, ensure};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

pub const RUNNER: &str = "/usr/lib/cronix/cronix-run";
const CRONTAB: &str = "/usr/bin/crontab";
const BEGIN: &str = "# BEGIN CRONIX v1\n";
const END: &str = "# END CRONIX v1\n";

pub trait Crontab {
    fn read(&self) -> Result<Vec<u8>>;
    fn writable(&self) -> Result<()>;
    fn validate(&self, table: &[u8]) -> Result<()>;
    fn install(&self, table: &[u8]) -> Result<()>;
}

pub struct SystemCron {
    user: String,
}

fn tool(path: &str) -> Command {
    let mut cmd = Command::new(path);
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LC_ALL", "C");
    cmd
}

impl SystemCron {
    pub fn new(user: &str) -> Self {
        Self { user: user.into() }
    }
    pub fn service() -> &'static str {
        match tool("/usr/bin/systemctl")
            .args(["is-active", "cron.service"])
            .output()
        {
            Ok(o) if o.status.success() => "Cron active",
            Ok(o) if matches!(&o.stdout[..], b"inactive\n" | b"failed\n") => "Cron inactive",
            _ => "Cron service unknown",
        }
    }
    fn submit(&self, table: &[u8], dry: bool) -> Result<()> {
        if dry {
            self.writable()?;
        }
        let mut cmd = tool(CRONTAB);
        if dry {
            cmd.arg("-n");
        }
        // Never relay diagnostics which can quote unrelated lines.
        let mut child = cmd
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not start crontab")?;
        let sent = child.stdin.take().unwrap().write_all(table);
        let status = child.wait()?;
        ensure!(
            sent.is_ok() && status.success(),
            "{}",
            if dry {
                "Cron rejected the complete crontab. Check its syntax and your access."
            } else {
                "Cron could not install the change. Check crontab permissions."
            }
        );
        Ok(())
    }
}

impl Crontab for SystemCron {
    fn read(&self) -> Result<Vec<u8>> {
        let out = tool(CRONTAB)
            .arg("-l")
            .output()
            .context("Cannot start /usr/bin/crontab. Install the distribution cron package.")?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        if out.status.code() == Some(1)
            && out.stdout.is_empty()
            && out.stderr == format!("no crontab for {}\n", self.user).as_bytes()
        {
            return Ok(vec![]);
        }
        bail!("Cannot read your crontab. Check account access and cron permissions.")
    }
    fn writable(&self) -> Result<()> {
        ensure!(
            Path::new(CRONTAB).is_file(),
            "Missing crontab. Install the distribution cron package."
        );
        let package = tool("/usr/bin/dpkg-query").args(["-S", CRONTAB]).output();
        ensure!(
            package.is_ok_and(|o| o.status.success() && o.stdout == b"cron: /usr/bin/crontab\n"),
            "Read only. Cannot confirm the distribution cron package."
        );
        let help = tool(CRONTAB).arg("-h").output()?;
        let usage = String::from_utf8_lossy(&[help.stdout, help.stderr].concat()).into_owned();
        ensure!(
            usage.lines().any(|l| l.trim_start().starts_with("-n")
                && l.contains("dry run")
                && l.contains("syntax")),
            "Read only. This crontab lacks Debian's -n syntax check."
        );
        Ok(())
    }
    fn validate(&self, table: &[u8]) -> Result<()> {
        self.submit(table, true)
    }
    fn install(&self, table: &[u8]) -> Result<()> {
        self.submit(table, false)
    }
}

pub(crate) fn block(jobs: &[Job]) -> Result<String> {
    let mut lines = String::new();
    for job in jobs.iter().filter(|j| j.enabled) {
        let schedule = crate::schedule::Schedule::parse(&job.def.schedule)?;
        ensure!(job.revision > 0, "Invalid revision");
        lines.push_str(&format!(
            "{} {RUNNER} {} {}\n",
            schedule.expression, job.id, job.revision
        ));
    }
    Ok(if lines.is_empty() {
        String::new()
    } else {
        format!("{BEGIN}{lines}{END}")
    })
}

fn unexpected_line(line: &[u8]) -> bool {
    let line = line.trim_ascii_start();
    if line.starts_with(b"#") {
        let mut words = line
            .split(|c| c.is_ascii_whitespace() || *c == b'#')
            .filter(|s| !s.is_empty());
        let first = words.next().unwrap_or_default();
        return (first.eq_ignore_ascii_case(b"BEGIN") || first.eq_ignore_ascii_case(b"END"))
            && words
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case(b"cronix"));
    }
    // A runner left behind without its markers could otherwise be duplicated on restore.
    line.split(|b| b.is_ascii_whitespace())
        .filter(|s| !s.is_empty())
        .nth(5)
        == Some(RUNNER.as_bytes())
}

// Only recognize a complete prefix containing a subsequence of verified lines.
// A missing subset may be restored on explicit approval. Never adopt other text.
pub(crate) fn known_prefix<'a>(table: &'a [u8], expected: &str) -> Option<&'a [u8]> {
    let mut len = 0;
    if table.starts_with(BEGIN.as_bytes()) {
        if expected.is_empty() {
            return None;
        }
        let mut known = expected
            .strip_prefix(BEGIN)?
            .strip_suffix(END)?
            .split_inclusive('\n');
        len = BEGIN.len();
        while !table[len..].starts_with(END.as_bytes()) {
            let line = table[len..].split_inclusive(|b| *b == b'\n').next()?;
            known.find(|k| k.as_bytes() == line)?;
            len += line.len();
        }
        len += END.len();
    }
    if table[len..].split(|b| *b == b'\n').any(unexpected_line) {
        return None;
    }
    Some(&table[..len])
}

pub(crate) fn matches(table: &[u8], expected: &str) -> bool {
    known_prefix(table, expected) == Some(expected.as_bytes())
}
