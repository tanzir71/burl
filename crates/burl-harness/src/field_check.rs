//! Optional M9 measurements. Only the test launcher opens this database.
//! Workers can submit fixed categories and risk levels, never request text.
use anyhow::{Context, Result, ensure};
use burl_core::risk::{Level, Risk};
use rusqlite::{Connection, OpenFlags, params};
use std::{
    fmt::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

static COUNTS: OnceLock<PathBuf> = OnceLock::new();

pub fn start(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("Missing test folder")?)?;
    let db = Connection::open(path)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS counts(
            day TEXT, risk TEXT, event TEXT, n INTEGER NOT NULL,
            PRIMARY KEY(day, risk, event)) WITHOUT ROWID;",
    )?;
    ensure!(COUNTS.set(path.to_owned()).is_ok(), "Already recording");
    Ok(())
}

#[derive(Debug)]
pub(crate) enum Event {
    Asked,
    Declined,
    Confirmed,
    Refused,
    Dispatched,
    Checked,
    Stopped,
    Violation,
}

fn count(level: Option<Level>, event: Event) -> Result<()> {
    let Some(path) = COUNTS.get() else {
        return Ok(());
    };
    let risk = level.map_or_else(|| "-".into(), |l| format!("{l:?}"));
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?
        .execute(
            "INSERT INTO counts VALUES(date('now','localtime'), ?1, ?2, 1)
             ON CONFLICT(day, risk, event) DO UPDATE SET n=n+1",
            params![risk, format!("{event:?}")],
        )
        .context("Could not record the local test count")?;
    Ok(())
}

pub(crate) fn note(risk: Risk, event: Event) -> Result<()> {
    count(Some(risk.level), event)
}

// One per worker. A hard confirmation belongs to a single step, and undo
// must have its own passing check even if the forward operation passed.
#[derive(Default)]
pub(crate) struct Trial {
    hard: bool,
    checked: bool,
}
impl Trial {
    pub fn begin(&mut self, risk: Risk) -> Result<()> {
        self.hard = false;
        if risk.blocked() {
            note(risk, Event::Refused)?;
        }
        Ok(())
    }

    pub fn confirm(&mut self, risk: Risk) -> Result<()> {
        ensure!(
            risk.level == Level::H && !risk.blocked(),
            "Invalid confirmation"
        );
        note(risk, Event::Confirmed)?;
        self.hard = true;
        Ok(())
    }

    pub fn passed(&mut self) {
        self.checked = true;
    }

    pub fn dispatch(&mut self, risk: Risk) -> Result<()> {
        let confirmed = std::mem::take(&mut self.hard);
        if risk.blocked() || risk.level == Level::H && !confirmed {
            note(risk, Event::Violation)?;
            anyhow::bail!("Refused an unconfirmed or blocked step")
        }
        note(risk, Event::Dispatched)
    }

    pub fn finish(&mut self, success: bool) -> Result<()> {
        let checked = std::mem::take(&mut self.checked);
        if success && !checked {
            count(None, Event::Violation)?;
            anyhow::bail!("Missing completion check")
        }
        count(
            None,
            if success {
                Event::Checked
            } else {
                Event::Stopped
            },
        )
    }
}

pub fn report(path: &Path) -> Result<String> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut output = String::from("Local date  Risk  Event         Count\n");
    let mut rows =
        db.prepare("SELECT day, risk, event, n FROM counts ORDER BY day, risk, event")?;
    let mut rows = rows.query([])?;
    let mut violations = 0;
    while let Some(row) = rows.next()? {
        let (day, risk, event, n): (String, String, String, i64) =
            (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
        writeln!(output, "{day}  {risk:4}  {event:12}  {n}")?;
        if event == "Violation" {
            violations += n;
        }
    }
    // Multiple steps on one day count once. Starting the app or opening a
    // preview contributes no day. Consecutive dates share the same offset.
    let days: i64 = db.query_row(
        "WITH days AS (SELECT DISTINCT day FROM counts
             WHERE event='Dispatched' AND n>0 AND day <= date('now','localtime')),
         runs AS (SELECT julianday(day) - row_number() OVER (ORDER BY day) AS offset FROM days)
         SELECT coalesce(max(length),0) FROM (SELECT count(*) AS length FROM runs GROUP BY offset)",
        [],
        |r| r.get(0),
    )?;
    writeln!(
        output,
        "Longest run of days with guided steps: {days}. Violations: {violations}."
    )?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_and_success_evidence_are_single_use() -> Result<()> {
        let mut trial = Trial::default();
        let hard = Risk {
            level: Level::H,
            ..Risk::default()
        };
        assert!(trial.dispatch(hard).is_err());
        trial.confirm(hard)?;
        trial.dispatch(hard)?;
        assert!(trial.dispatch(hard).is_err());
        trial.confirm(hard)?;
        trial.begin(hard)?;
        assert!(trial.dispatch(hard).is_err());
        trial.confirm(hard)?;
        assert!(
            trial
                .dispatch(Risk {
                    level: Level::X,
                    ..hard
                })
                .is_err()
        );
        trial.passed();
        trial.finish(true)?;
        assert!(trial.finish(true).is_err());
        trial.finish(false)
    }
}
