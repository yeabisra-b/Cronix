use crate::{
    Db,
    storage::{now, try_lock},
};
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{OptionalExtension, params};
use std::{
    ffi::CString,
    fs::File,
    io::{BufRead, BufReader, Read},
    os::unix::{ffi::OsStrExt, process::ExitStatusExt},
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};
use uuid::Uuid;

fn executable(path: &Path) -> Result<bool> {
    let name = CString::new(path.as_os_str().as_bytes())?;
    // Test execute access for the invoking account, including group and ACL rules.
    Ok(path.is_file() && unsafe { libc::access(name.as_ptr(), libc::X_OK) } == 0)
}

pub fn check_script(path: &str) -> Result<()> {
    let path = Path::new(path);
    ensure!(path.is_absolute(), "Pick an absolute script path");
    path.metadata().context("Script unavailable")?;
    ensure!(
        executable(path)?,
        "Select an executable script (check execute permission)"
    );
    let mut line = String::new();
    BufReader::new(File::open(path)?)
        .take(256)
        .read_line(&mut line)?;
    ensure!(
        line.starts_with("#!") && line.len() < 256 && !line.contains(['\r', '\0']),
        "Script needs a valid #! interpreter line"
    );
    let interpreter = line[2..]
        .split_ascii_whitespace()
        .next()
        .context("Missing script interpreter")?;
    let exe = Path::new(interpreter);
    ensure!(
        exe.is_absolute() && executable(exe)?,
        "Script interpreter must be an executable absolute path"
    );
    Ok(())
}

impl Db {
    // The caller holds this job's exclusive lock, so no live runner can own these rows.
    fn interrupt(&self, id: Uuid) -> Result<()> {
        self.sql.execute("UPDATE runs SET result='Interrupted',finished=?,reason='Runner disappeared. End time is when this was detected.' WHERE job_id=? AND finished IS NULL",params![now(),id.to_string()])?;
        Ok(())
    }

    pub fn maintain(&self) -> Result<()> {
        let mut stmt = self
            .sql
            .prepare("SELECT DISTINCT job_id FROM runs WHERE finished IS NULL")?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for key in ids {
            let id = Uuid::parse_str(&key)?;
            let file = self.lock_file(&id.to_string())?;
            if try_lock(&file)? {
                self.interrupt(id)?;
            }
        }
        self.prune()
    }

    pub fn run(&self, id: Uuid, revision: i64, manual: bool) -> Result<i32> {
        let key = id.to_string();
        let trigger = if manual { "Manual" } else { "Scheduled" };
        let def = self
            .sql
            .query_row(
                "SELECT script, command FROM job_revisions WHERE job_id=? AND revision=?",
                params![key, revision],
                |row| Ok((row.get::<_, bool>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let record = |result: &str, reason: &str| -> Result<()> {
            let time = now();
            self.sql.execute("INSERT INTO runs(job_id,revision,trigger,started,finished,duration,result,reason) VALUES(?,?,?,?,?,0,?,?)",params![key,revision,trigger,time,time,result,reason])?;
            Ok(())
        };
        let Some((script, command)) = def else {
            record("Runner error", "Saved revision unavailable")?;
            bail!("Saved revision unavailable")
        };
        let lock = self.lock_file(&key)?;
        if !try_lock(&lock)? {
            record("Skipped", "Already running")?;
            return Ok(0);
        }
        self.interrupt(id)?;
        self.sql.execute(
            "INSERT INTO runs(job_id,revision,trigger,started,result) VALUES(?,?,?,?,'Running')",
            params![key, revision, trigger, now()],
        )?;
        let row = self.sql.last_insert_rowid();
        let start = Instant::now();
        let launch = (|| -> Result<_> {
            let mut cmd = if script {
                check_script(&command)?;
                Command::new(&command)
            } else {
                let mut shell = Command::new("/bin/sh");
                shell.args(["-c", &command]);
                shell
            };
            Ok(cmd
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", &self.home)
                .env("USER", &self.user)
                .env("LOGNAME", &self.user)
                .env("SHELL", "/bin/sh")
                .current_dir(&self.home)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()?)
        })();
        let (result, code, signal, reason) = match launch {
            Ok(status) => (
                if status.success() {
                    "Succeeded"
                } else {
                    "Failed"
                },
                status.code(),
                status.signal(),
                None,
            ),
            Err(error) => ("Launch error", None, None, Some(format!("{error:#}"))),
        };
        self.sql.execute("UPDATE runs SET finished=?, duration=?, result=?, code=?, signal=?, reason=? WHERE id=?",params![now(),start.elapsed().as_millis() as i64,result,code,signal,reason,row])?;
        drop(lock);
        self.prune()?;
        Ok(code.unwrap_or_else(|| signal.map_or(126, |s| 128 + s)))
    }
}
