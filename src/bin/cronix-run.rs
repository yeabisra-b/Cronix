use anyhow::{Context, Result, ensure};
use cronix::Db;
use std::process::ExitCode;
fn main() -> Result<ExitCode> {
    let mut args = std::env::args().skip(1);
    let id = args.next().context("Missing job ID")?.parse()?;
    let revision = args.next().context("Missing revision")?.parse()?;
    let flag = args.next();
    ensure!(
        revision > 0 && matches!(flag.as_deref(), None | Some("--manual")) && args.next().is_none(),
        "Usage: cronix-run UUID REVISION [--manual]"
    );
    Ok(ExitCode::from(
        Db::current()?.run(id, revision, flag.is_some())? as u8,
    ))
}
