use anyhow::{Result, ensure};
use cronix::{
    Db, Definition,
    cron::Crontab,
    manager::{Change::*, State},
};
use std::{
    cell::{Cell, RefCell},
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::Duration,
};
use tempfile::tempdir;

#[derive(Default)]
struct Fake {
    table: RefCell<Vec<u8>>,
    deny: Cell<bool>,
    concurrent: Cell<bool>,
    crash: Cell<bool>,
    fail: Cell<bool>,
    corrupt: Cell<bool>,
    writes: Cell<usize>,
}
impl Crontab for Fake {
    fn read(&self) -> Result<Vec<u8>> {
        ensure!(!self.deny.get(), "Access denied");
        Ok(self.table.borrow().clone())
    }
    fn writable(&self) -> Result<()> {
        Ok(())
    }
    fn validate(&self, _: &[u8]) -> Result<()> {
        if self.concurrent.get() {
            self.table.borrow_mut().extend_from_slice(b"# external\n");
        }
        Ok(())
    }
    fn install(&self, table: &[u8]) -> Result<()> {
        self.writes.set(self.writes.get() + 1);
        if !self.fail.get() {
            self.table.replace(table.to_vec());
        }
        if self.crash.get() {
            self.deny.set(true);
        }
        if self.corrupt.get() {
            self.table.replace(b"# BEGIN CRONIX v2\n".to_vec());
        }
        ensure!(!self.fail.get(), "Install failed");
        Ok(())
    }
}
fn open(p: &Path) -> Db {
    Db::open(p.into(), "tester".into()).unwrap()
}
fn def(command: &str) -> Definition {
    Definition {
        name: "Weekday backup".into(),
        schedule: "30 8 * * 1-5".into(),
        script: false,
        command: command.into(),
    }
}
const OTHER: &[u8] = b"# private\xff \nMAILTO=somebody\n\t \n0 1 * * * echo  hello  \n";
