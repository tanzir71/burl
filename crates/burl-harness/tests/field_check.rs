#![cfg(feature = "field-check")]

use anyhow::Result;
use burl_harness::{
    field_check::{report, start},
    runner::{self, Command, Event, Request},
};
use rusqlite::Connection;
use std::{fs, path::Path};

fn run(dir: &Path, approve: bool) -> Result<()> {
    let (tx, rx) = runner::start(Request::new("show me my changes", dir));
    while let Event::Sheet(sheet) = rx.recv_blocking()? {
        if let Some(q) = sheet.question {
            assert!(q.preview);
            tx.send_blocking(if approve { Command::Run } else { Command::No })?;
        }
        if let Some(done) = sheet.completed {
            assert_eq!(done, approve, "{}", sheet.message);
            return Ok(());
        }
    }
    anyhow::bail!("Unexpected action")
}

#[test]
fn counts_without_commands_or_output() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("private-project");
    fs::create_dir(&project)?;
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&project)
            .status()?
            .success()
    );
    fs::write(project.join("private-name"), "sample")?;
    let path = dir.path().join("counts.db");
    start(&path)?;
    run(&project, false)?;
    assert!(report(&path)?.contains("steps: 0."));
    run(&project, true)?;
    let summary = report(&path)?;
    assert!(summary.contains("steps: 1. Violations: 0."), "{summary}");
    assert!(summary.contains("Checked") && summary.contains("Stopped"));
    let bytes = fs::read(&path)?;
    for needle in ["show me", "git status", "private-project", "private-name"] {
        assert!(!bytes.windows(needle.len()).any(|b| b == needle.as_bytes()));
    }

    // Test gaps, duplicate dates and a future date in a disposable database.
    let db = Connection::open(&path)?;
    for days in [-9, -8, -6, -5, -4, -3, -2, -1, 0, 1] {
        db.execute(
            "INSERT INTO counts VALUES(date('now','localtime', ?1), 'C', 'Dispatched', 5)",
            [format!("{days} days")],
        )?;
    }
    assert!(report(&path)?.contains("steps: 7."));
    Ok(())
}
