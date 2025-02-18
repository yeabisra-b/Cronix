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

