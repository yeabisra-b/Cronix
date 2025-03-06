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

#[test]
fn failures_are_closed() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    cron.deny.set(true);
    assert!(db.save(&cron, Create(def(":"))).is_err());
    assert!(matches!(db.inspect(&cron)?.0, State::Unknown(_)));
    cron.deny.set(false);
    cron.concurrent.set(true);
    assert!(db.save(&cron, Create(def(":"))).is_err());
    assert_eq!(cron.read()?, b"# external\n");
    cron.concurrent.set(false);
    for bad in [
        "# BEGIN CRONIX v1\n# END CRONIX v1\n",
        "# END CRONIX v1\n",
        "# x\n# BEGIN CRONIX v3\n",
        " # BEGIN CRONIX v1\n",
    ] {
        cron.table.replace(bad.as_bytes().to_vec());
        assert_eq!(db.inspect(&cron)?.0, State::Review);
        assert!(db.save(&cron, Create(def(":"))).is_err());
    }
    assert_eq!(cron.writes.get(), 0);
    assert!(db.jobs()?.is_empty());
    Ok(())
}

#[test]
fn restore_only_known_missing_entries() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    db.save(&cron, Create(def(":")))?;
    let table = cron.read()?;
    cron.table.replace([&table[..], &table[..]].concat());
    assert_eq!(db.inspect(&cron)?.0, State::Review);
    cron.table.replace(OTHER.to_vec());
    let (state, jobs) = db.inspect(&cron)?;
    assert_eq!(state, State::Missing(vec![jobs[0].id]));
    assert_eq!(cron.read()?, OTHER);
    db.save(&cron, Restore(jobs))?;
    assert_eq!(cron.read()?, [&table[..], OTHER].concat());
    db.save(&cron, PauseAll)?;
    assert_eq!(cron.read()?, OTHER);
    Ok(())
}

#[test]
fn restart_reconciles_without_writing() -> Result<()> {
    for failed in [false, true] {
        let dir = tempdir()?;
        let cron = Fake::default();
        cron.fail.set(failed);
        cron.crash.set(true);
        assert!(open(dir.path()).save(&cron, Create(def(":"))).is_err());
        cron.deny.set(false);
        let (state, jobs) = open(dir.path()).inspect(&cron)?;
        assert_eq!(state, State::Verified);
        assert_eq!(jobs.len(), usize::from(!failed));
        assert_eq!(cron.writes.get(), 1);
        assert!(
            !dir.path()
                .join(".local/share/cronix/previous.crontab")
                .exists()
        );
    }
    let dir = tempdir()?;
    let cron = Fake::default();
    cron.corrupt.set(true);
    assert!(open(dir.path()).save(&cron, Create(def(":"))).is_err());
    assert_eq!(open(dir.path()).inspect(&cron)?.0, State::Review);
    assert!(
        dir.path()
            .join(".local/share/cronix/previous.crontab")
            .exists()
    );
    Ok(())
}

#[test]
fn launches_and_history() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    let path = dir.path().join("a script with spaces");
    let script = Definition {
        script: true,
        ..def(path.to_str().unwrap())
    };
    fs::write(&path, "#!/bin/sh\npwd > where\n")?;
    assert!(db.save(&cron, Create(script.clone())).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    db.save(&cron, Create(script))?;
    let job = db.jobs()?.remove(0);
    let id = job.id;
    db.run(id, 1, false)?;
    assert_eq!(
        fs::read_to_string(dir.path().join("where"))?.trim(),
        dir.path().to_str().unwrap()
    );
    fs::remove_file(&path)?;
    db.run(id, 1, false)?;
    assert_eq!(db.last(id)?.unwrap().result, "Launch error");
    db.save(
        &cron,
        Edit(job, def("printf '100%%' > percent; kill -TERM $$")),
    )?;
    db.run(id, 2, true)?;
    assert_eq!(fs::read_to_string(dir.path().join("percent"))?, "100%");
    assert_eq!(db.last(id)?.unwrap().signal, Some(15));
    assert!(db.run(id, 99, true).is_err());
    assert_eq!(db.last(id)?.unwrap().result, "Runner error");
    db.clear(id)?;
    assert!(db.history(id)?.is_empty());
    Ok(())
}

#[test]
fn overlap_across_revisions_and_interruption() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    db.save(&cron, Create(def("echo once >> count; sleep 0.6")))?;
    let job = db.jobs()?.remove(0);
    let id = job.id;
    db.save(&cron, Edit(job, def("exit 9")))?;
    db.run(id, 2, true)?;
    let second = open(dir.path());
    let running = thread::spawn(move || second.run(id, 1, false));
    for _ in 0..100 {
        if dir.path().join("count").exists() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    db.maintain()?;
    assert!(db.active(id)?.is_some());
    db.run(id, 2, true)?;
    assert_eq!(db.last(id)?.unwrap().code, Some(9));
    assert_eq!(db.history(id)?[0].result, "Skipped");
    db.clear(id)?;
    assert_eq!(db.history(id)?.len(), 1);
    running.join().unwrap()?;
    assert_eq!(fs::read_to_string(dir.path().join("count"))?, "once\n");
    assert_eq!(db.last(id)?.unwrap().result, "Succeeded");
    let sql = rusqlite::Connection::open(dir.path().join(".local/share/cronix/cronix.db"))?;
    sql.execute(
        "UPDATE runs SET finished=NULL,result='Running',duration=NULL,code=NULL",
        [],
    )?;
    db.maintain()?;
    assert_eq!(db.last(id)?.unwrap().result, "Interrupted");
    sql.execute("UPDATE runs SET finished=1", [])?;
    db.maintain()?;
    assert!(db.history(id)?.is_empty());
    Ok(())
}

#[test]
fn external_change_after_restore_prompt_is_not_approved() -> Result<()> {
    let dir = tempdir()?;
    let mut db = open(dir.path());
    let cron = Fake::default();
    db.save(&cron, Create(def(":")))?;
    db.save(&cron, Create(def("true")))?;
    let jobs = db.jobs()?;
    let original = String::from_utf8(cron.read()?)?;
    let without = |index: usize| {
        original
            .split_inclusive('\n')
            .filter(|line| !line.contains(&jobs[index].id.to_string()))
            .collect::<String>()
            .into_bytes()
    };
    cron.table.replace(without(0));
    assert_eq!(db.inspect(&cron)?.0, State::Missing(vec![jobs[0].id]));
    cron.table.replace(without(1));
    assert!(db.save(&cron, Restore(vec![jobs[0].clone()])).is_err());
    assert_eq!(cron.read()?, without(1));
    db.save(&cron, Restore(vec![jobs[1].clone()]))?;
    assert_eq!(cron.read()?, original.as_bytes());
    cron.table
        .replace(original.lines().nth(1).unwrap().as_bytes().to_vec());
    assert_eq!(db.inspect(&cron)?.0, State::Review);
    Ok(())
}

#[test]
fn concurrent_saves_are_serialized_per_home() -> Result<()> {
    use std::sync::{Arc, Barrier, Mutex};
    #[derive(Default)]
    struct Table(Mutex<Vec<u8>>);
    impl Crontab for Table {
        fn read(&self) -> Result<Vec<u8>> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn writable(&self) -> Result<()> {
            Ok(())
        }
        fn validate(&self, _: &[u8]) -> Result<()> {
            thread::sleep(Duration::from_millis(50));
            Ok(())
        }
        fn install(&self, table: &[u8]) -> Result<()> {
            *self.0.lock().unwrap() = table.to_vec();
            Ok(())
        }
    }
    let dir = tempdir()?;
    let table = Arc::new(Table::default());
    let start = Arc::new(Barrier::new(2));
    let mut threads = vec![];
    for command in ["true", "false"] {
        let mut db = open(dir.path());
        let table = table.clone();
        let start = start.clone();
        threads.push(thread::spawn(move || {
            start.wait();
            db.save(&*table, Create(def(command)))
        }));
    }
    for handle in threads {
        handle.join().unwrap()?;
    }
    let (state, jobs) = open(dir.path()).inspect(&*table)?;
    assert_eq!(state, State::Verified);
    assert_eq!(jobs.len(), 2);
    assert_eq!(
        String::from_utf8(table.read()?)?
            .matches("/usr/lib/cronix/cronix-run")
            .count(),
        2
    );
    Ok(())
}

#[test]
fn interrupted_readback_preserves_private_conflict_copy() -> Result<()> {
    let dir = tempdir()?;
    let cron = Fake::default();
    cron.table.replace(OTHER.to_vec());
    cron.crash.set(true);
    assert!(open(dir.path()).save(&cron, Create(def("true"))).is_err());
    cron.table
        .borrow_mut()
        .extend_from_slice(b"# post-install change\n");
    cron.deny.set(false);
    let mut db = open(dir.path());
    assert_eq!(db.inspect(&cron)?.0, State::Verified);
    assert!(db.has_conflict_copy());
    let private = dir.path().join(".local/share/cronix");
    assert_eq!(private.metadata()?.permissions().mode() & 0o777, 0o700);
    for name in ["cronix.db", "conflict.crontab"] {
        assert_eq!(
            private.join(name).metadata()?.permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(fs::read(private.join("conflict.crontab"))?, OTHER);
    assert!(
        !fs::read(private.join("cronix.db"))?
            .windows(OTHER.len())
            .any(|s| s == OTHER)
    );
    assert_eq!(cron.writes.get(), 1);
    Ok(())
}
