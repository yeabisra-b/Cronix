use anyhow::{Context, Result, ensure};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    ffi::CStr,
    fs::{self, File, OpenOptions},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    time::Duration,
};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Definition {
    pub name: String,
    pub schedule: String,
    pub script: bool,
    pub command: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: Uuid,
    pub revision: i64,
    pub enabled: bool,
    pub def: Definition,
}
#[derive(Debug)]
pub struct Run {
    pub revision: i64,
    pub trigger: String,
    pub started: i64,
    pub finished: Option<i64>,
    pub duration: Option<i64>,
    pub result: String,
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub reason: Option<String>,
}
impl Run {
    fn from_row(row: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            revision: row.get("revision")?,
            trigger: row.get("trigger")?,
            started: row.get("started")?,
            finished: row.get("finished")?,
            duration: row.get("duration")?,
            result: row.get("result")?,
            code: row.get("code")?,
            signal: row.get("signal")?,
            reason: row.get("reason")?,
        })
    }
}

pub struct Db {
    pub(crate) sql: Connection,
    pub(crate) directory: PathBuf,
    pub home: PathBuf,
    pub user: String,
}

impl Db {
    pub fn current() -> Result<Self> {
        let mut buf = vec![0u8; 65536];
        let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut ptr = std::ptr::null_mut();
        // getpwuid_r returns strings backed by buf. Copy them before it drops.
        unsafe {
            let uid = libc::getuid();
            ensure!(uid == libc::geteuid(), "Cronix cannot run setuid");
            let rc = libc::getpwuid_r(
                uid,
                entry.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut ptr,
            );
            ensure!(
                rc == 0 && !ptr.is_null(),
                "Cannot look up the current account"
            );
            let account = entry.assume_init();
            let home = PathBuf::from(std::ffi::OsStr::from_bytes(
                CStr::from_ptr(account.pw_dir).to_bytes(),
            ));
            let user = CStr::from_ptr(account.pw_name).to_str()?.to_owned();
            Self::open(home, user)
        }
    }

    pub fn open(home: PathBuf, user: String) -> Result<Self> {
        ensure!(
            home.is_absolute() && home.is_dir(),
            "Account home is unavailable"
        );
        let directory = home.join(".local/share/cronix");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory)
            .context("Cannot create private Cronix storage")?;
        let meta = directory.symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.uid() == unsafe { libc::getuid() },
            "Unsafe Cronix data directory"
        );
        if meta.mode() & 0o077 != 0 {
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))?;
        }
        let path = directory.join("cronix.db");
        private_file(&path)?;
        let sql = Connection::open(path)?;
        sql.busy_timeout(Duration::from_secs(5))?;
        sql.execute_batch(include_str!("schema.sql"))?;
        Ok(Self {
            sql,
            directory,
            home,
            user,
        })
    }

    pub(crate) fn lock_file(&self, name: &str) -> Result<File> {
        private_file(&self.directory.join(format!("{name}.lock")))
    }

    pub fn jobs(&self) -> Result<Vec<Job>> {
        let mut stmt=self.sql.prepare("SELECT id,j.revision,enabled,name,schedule,script,command FROM jobs j JOIN job_revisions r ON j.id=r.job_id AND j.revision=r.revision ORDER BY id")?;
        let mut rows = stmt.query([])?;
        let mut jobs = Vec::new();
        while let Some(row) = rows.next()? {
            jobs.push(Job {
                id: Uuid::parse_str(&row.get::<_, String>(0)?)?,
                revision: row.get(1)?,
                enabled: row.get(2)?,
                def: Definition {
                    name: row.get(3)?,
                    schedule: row.get(4)?,
                    script: row.get(5)?,
                    command: row.get(6)?,
                },
            });
        }
        Ok(jobs)
    }

    pub fn history(&self, id: Uuid) -> Result<Vec<Run>> {
        let mut stmt = self
            .sql
            .prepare("SELECT * FROM runs WHERE job_id=? ORDER BY started DESC,id DESC")?;
        Ok(stmt
            .query_map([id.to_string()], Run::from_row)?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn last(&self, id: Uuid) -> Result<Option<Run>> {
        Ok(self.sql.query_row("SELECT * FROM runs WHERE job_id=? AND finished IS NOT NULL AND result!='Skipped' ORDER BY finished DESC,id DESC LIMIT 1",[id.to_string()],Run::from_row).optional()?)
    }
    pub fn active(&self, id: Uuid) -> Result<Option<i64>> {
        Ok(self
            .sql
            .query_row(
                "SELECT started FROM runs WHERE job_id=? AND finished IS NULL",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn clear(&self, id: Uuid) -> Result<()> {
        self.sql.execute(
            "DELETE FROM runs WHERE job_id=? AND finished IS NOT NULL",
            [id.to_string()],
        )?;
        Ok(())
    }
    pub(crate) fn prune(&self) -> Result<()> {
        let cutoff = now() - 30 * 86400000;
        self.sql
            .execute("DELETE FROM runs WHERE finished < ?", [cutoff])?;
        self.sql.execute("DELETE FROM schedule_changes WHERE state!='pending' AND created < ? AND id != (SELECT coalesce(max(id),0) FROM schedule_changes WHERE state='applied')",[cutoff])?;
        self.sql.execute("DELETE FROM job_revisions AS r WHERE created < ? AND NOT EXISTS(SELECT 1 FROM jobs WHERE id=r.job_id AND revision=r.revision) AND NOT EXISTS(SELECT 1 FROM staged_jobs WHERE id=r.job_id AND revision=r.revision) AND NOT EXISTS(SELECT 1 FROM runs WHERE job_id=r.job_id AND revision=r.revision)",params![cutoff])?;
        Ok(())
    }
}

pub(crate) fn now() -> i64 {
    Utc::now().timestamp_millis()
}
pub(crate) fn private_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.uid() == unsafe { libc::getuid() } && meta.nlink() == 1,
        "Unsafe Cronix file"
    );
    if meta.mode() & 0o077 != 0 {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}
pub(crate) fn try_lock(file: &File) -> Result<bool> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(std::fs::TryLockError::WouldBlock) => Ok(false),
        Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
    }
}

impl Db {
    pub fn appearance(&self) -> Result<i32> {
        Ok(self
            .sql
            .query_row(
                "SELECT value FROM preferences WHERE key='appearance'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }
    pub fn set_appearance(&self, mode: i32) -> Result<()> {
        ensure!((0..=2).contains(&mode), "Unknown appearance");
        self.sql.execute(
            "INSERT OR REPLACE INTO preferences(key,value) VALUES('appearance',?)",
            [mode],
        )?;
        Ok(())
    }
}
