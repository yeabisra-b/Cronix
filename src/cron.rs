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

