use crate::{
    Db, Definition, Job,
    cron::{self, Crontab},
    runner,
    schedule::Schedule,
    storage::{now, private_file},
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{OptionalExtension, params};
use std::{
    fs::{self, File},
    io::Write,
    path::PathBuf,
};
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
pub enum State {
    Verified,
    Missing(Vec<Uuid>),
    Review,
    Unknown(String),
}

pub enum Change {
    Create(Definition),
    Edit(Job, Definition),
    Toggle(Job),
    Delete(Job),
    PauseAll,
    /// Only the missing jobs shown in the restoration prompt, ordered by ID.
    Restore(Vec<Job>),
}

fn validate(mut def: Definition) -> Result<Definition> {
    def.name = def.name.trim().to_owned();
    ensure!(
        !def.name.is_empty() && !def.name.chars().any(char::is_control),
        "Enter a job name"
    );
    ensure!(
        !def.command.trim().is_empty() && !def.command.contains('\0'),
        "Enter a command or pick a script"
    );
    let schedule = Schedule::parse(&def.schedule)?;
    schedule.validate_calendar()?;
    def.schedule = schedule.expression;
    if def.script {
        runner::check_script(&def.command)?;
    }
    Ok(def)
}

