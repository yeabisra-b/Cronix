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
#[test]
fn impossible_dates_never_reach_crontab() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    let mut job = def("true");
    job.schedule = "0 0 31 2 *".into();
    assert!(db.save(&cron, Create(job.clone())).is_err());
    assert_eq!(cron.writes.get(), 0);
    assert!(db.jobs()?.is_empty());
    job.schedule = "0 0 29 2 *".into();
    db.save(&cron, Create(job.clone()))?;
    let saved = db.jobs()?.remove(0);
    job.schedule = "0 0 31 4 *".into();
    assert!(db.save(&cron, Edit(saved.clone(), job)).is_err());
    assert_eq!(cron.writes.get(), 1);
    assert_eq!(db.jobs()?, [saved]);
    Ok(())
}

#[test]
fn lifecycle() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    cron.table.replace(OTHER.to_vec());
    assert!(db.inspect(&cron)?.1.is_empty());
    db.save(&cron, Create(def("echo 100%")))?;
    let first = db.jobs()?.remove(0);
    let block = format!(
        "# BEGIN CRONIX v1\n30 8 * * 1-5 /usr/lib/cronix/cronix-run {} 1\n# END CRONIX v1\n",
        first.id
    );
    assert_eq!(cron.read()?, [block.as_bytes(), OTHER].concat());
    db.save(&cron, Edit(first.clone(), def("exit 5")))?;
    assert!(db.save(&cron, Delete(first.clone())).is_err());
    assert_eq!(db.run(first.id, 1, false)?, 0);
    assert_eq!(db.run(first.id, 2, true)?, 5);
    db.save(&cron, Toggle(db.jobs()?.remove(0)))?;
    assert_eq!(cron.read()?, OTHER);
    assert_eq!(db.run(first.id, 2, true)?, 5);
    assert!(!db.jobs()?[0].enabled);
    db.save(&cron, Toggle(db.jobs()?.remove(0)))?;
    db.save(&cron, Delete(db.jobs()?.remove(0)))?;
    assert_eq!(cron.read()?, OTHER);
    assert!(db.jobs()?.is_empty());
    Ok(())
}

