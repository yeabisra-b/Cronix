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

