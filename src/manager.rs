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

impl Db {
    fn backup(&self) -> PathBuf {
        self.directory.join("previous.crontab")
    }

    fn save_lock(&self) -> Result<File> {
        let file = self.lock_file("schedules")?;
        file.lock()?;
        Ok(file)
    }

    fn stage(
        &mut self,
        jobs: &[Job],
        previous: &str,
        proposed: &str,
        original: &[u8],
    ) -> Result<()> {
        let mut backup = private_file(&self.backup())?;
        backup.set_len(0)?;
        backup.write_all(original)?;
        backup.sync_all()?;
        File::open(&self.directory)?.sync_all()?;
        let tx = self.sql.transaction()?;
        tx.execute(
            "INSERT INTO schedule_changes(previous,proposed,state,created) VALUES(?,?,'pending',?)",
            params![previous, proposed, now()],
        )?;
        for job in jobs {
            let id = job.id.to_string();
            let d = &job.def;
            tx.execute(
                "INSERT OR IGNORE INTO job_revisions VALUES(?,?,?,?,?,?,?)",
                params![
                    id,
                    job.revision,
                    d.name,
                    d.schedule,
                    d.script,
                    d.command,
                    now()
                ],
            )?;
            tx.execute(
                "INSERT INTO staged_jobs VALUES(?,?,?)",
                params![id, job.revision, job.enabled],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn finish(&mut self, apply: bool, keep_backup: bool) -> Result<()> {
        let tx = self.sql.transaction()?;
        if apply {
            tx.execute("DELETE FROM jobs", [])?;
            tx.execute("INSERT INTO jobs SELECT * FROM staged_jobs", [])?;
        }
        tx.execute("DELETE FROM staged_jobs", [])?;
        tx.execute(
            "UPDATE schedule_changes SET state=? WHERE state='pending'",
            [if apply { "applied" } else { "discarded" }],
        )?;
        tx.commit()?;
        if keep_backup {
            fs::rename(self.backup(), self.directory.join("conflict.crontab"))?;
        } else {
            self.remove_backup()?;
        }
        Ok(())
    }

    fn remove_backup(&self) -> Result<()> {
        match fs::remove_file(self.backup()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    // Called under the per-account save lock. Recovery never installs a table.
    fn reconcile(&mut self, live: &[u8]) -> Result<State> {
        let pending = self
            .sql
            .query_row(
                "SELECT previous,proposed FROM schedule_changes WHERE state='pending'",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        if let Some((old, new)) = pending {
            if cron::matches(live, &new) {
                let changed = fs::read(self.backup())
                    .is_ok_and(|prev| prev.get(old.len()..) != live.get(new.len()..));
                self.finish(true, changed)?;
            } else if cron::matches(live, &old) {
                self.finish(false, false)?;
            } else {
                return Ok(State::Review);
            }
        } else {
            self.remove_backup()?;
        }
        let jobs = self.jobs()?;
        let expected = cron::block(&jobs)?;
        let Some(actual) = cron::known_prefix(live, &expected) else {
            return Ok(State::Review);
        };
        if actual == expected.as_bytes() {
            return Ok(State::Verified);
        }
        let missing = jobs
            .iter()
            .filter(|j| {
                j.enabled
                    && !actual.split(|b| *b == b'\n').any(|l| {
                        l.split(|b| *b == b' ').nth(6) == Some(j.id.to_string().as_bytes())
                    })
            })
            .map(|j| j.id)
            .collect();
        Ok(State::Missing(missing))
    }

    pub fn inspect(&mut self, cron: &impl Crontab) -> Result<(State, Vec<Job>)> {
        let _guard = self.save_lock()?;
        let state = match cron.read() {
            Ok(table) => self.reconcile(&table)?,
            Err(e) => State::Unknown(format!("{e:#}")),
        };
        Ok((state, self.jobs()?))
    }

    pub fn has_conflict_copy(&self) -> bool {
        self.directory.join("conflict.crontab").is_file()
    }

    pub fn save(&mut self, cron: &impl Crontab, change: Change) -> Result<()> {
        let _guard = self.save_lock()?;
        cron.writable()?;
        let original = cron.read()?;
        let state = self.reconcile(&original)?;
        let mut jobs = self.jobs()?;
        match (&change, &state) {
            (Change::Restore(snapshot), State::Missing(ids))
                if jobs
                    .iter()
                    .filter(|j| ids.contains(&j.id))
                    .eq(snapshot.iter()) => {}
            (Change::Restore(_), _) => bail!("Schedules changed. Review them again."),
            (_, State::Verified) => {}
            _ => bail!("Needs review. Resolve external changes before saving."),
        }
        let expected = cron::block(&jobs)?;
        let previous =
            std::str::from_utf8(cron::known_prefix(&original, &expected).context("Needs review")?)?;
        let index = |old: &Job| {
            jobs.iter()
                .position(|j| j == old)
                .context("Job changed. Reopen it and try again.")
        };
        match change {
            Change::Create(def) => jobs.push(Job {
                id: Uuid::new_v4(),
                revision: 1,
                enabled: true,
                def: validate(def)?,
            }),
            Change::Edit(old, def) => {
                let i = index(&old)?;
                let next = self.sql.query_row(
                    "SELECT max(revision)+1 FROM job_revisions WHERE job_id=?",
                    [old.id.to_string()],
                    |r| r.get(0),
                )?;
                jobs[i].def = validate(def)?;
                jobs[i].revision = next;
            }
            Change::Toggle(old) => {
                let i = index(&old)?;
                if !old.enabled {
                    Schedule::parse(&old.def.schedule)?.validate_calendar()?;
                }
                jobs[i].enabled = !old.enabled;
            }
            Change::Delete(old) => {
                let i = index(&old)?;
                jobs.remove(i);
            }
            Change::PauseAll => {
                for j in &mut jobs {
                    j.enabled = false;
                }
            }
            Change::Restore(_) => {}
        }
        jobs.sort_by_key(|j| j.id);
        let proposed = cron::block(&jobs)?;
        let candidate = [proposed.as_bytes(), &original[previous.len()..]].concat();
        self.stage(&jobs, previous, &proposed, &original)?;
        let check = (|| -> Result<()> {
            cron.validate(&candidate)?;
            ensure!(
                cron.read()? == original,
                "Crontab changed during review. Check external edits before retrying."
            );
            Ok(())
        })();
        if let Err(error) = check {
            self.finish(false, false)?;
            return Err(error);
        }
        if candidate == original {
            return self.finish(true, false);
        }
        let installed = cron.install(&candidate);
        let live = cron
            .read()
            .context("Could not verify installation. Recovery is pending.")?;
        if live == candidate {
            return self.finish(true, false);
        }
        if live == original {
            self.finish(false, false)?;
            installed?;
            bail!("Cron did not apply the change.");
        }
        if cron::matches(&live, &proposed) {
            self.finish(true, true)?;
        } else if cron::matches(&live, previous) {
            self.finish(false, true)?;
        }
        bail!(
            "Crontab changed during installation. Check external edits before retrying. A private recovery copy is in ~/.local/share/cronix/."
        )
    }
}
