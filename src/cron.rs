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

