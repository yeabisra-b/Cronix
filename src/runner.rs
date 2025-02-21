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

