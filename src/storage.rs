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

}
