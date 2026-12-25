//! One SQLite connection on a worker. Layout changes and the block that
//! caused them commit together. Pane output is paged in only when requested.
use crate::threads::{Book, Id};
use anyhow::{Result, ensure};
use async_channel::{Receiver, Sender};
use burl_term::Block;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    path::Path,
    sync::{Arc, mpsc},
    thread,
};

pub struct Page {
    pub before: usize,
    pub blocks: Vec<Arc<Block>>,
}
const PAGE: usize = 64;
type Addition = Option<(Id, Arc<Block>)>;
#[derive(Debug, Clone, Copy)]
pub enum Cache {
    Recall,
    Help,
    Events,
}
impl Cache {
    fn table(self) -> &'static str {
        match self {
            Self::Recall => "recall",
            Self::Help => "help",
            Self::Events => "events",
        }
    }
}
#[derive(Debug, Default)]
pub struct Usage {
    pub requests: i64,
    pub input: i64,
    pub output: i64,
    pub spent: f64,
    pub unreported: i64,
}
enum Work {
    Charge(String, u64, u64, Option<f64>),
    Usage(Sender<Result<Usage>>),
    Lookup(Cache, String, Sender<Result<Option<String>>>),
    Cache(Cache, String, Option<String>),
    Write(Book, Addition),
    Read(Id, Option<usize>, Sender<Result<Page>>),
    Flush(Sender<Result<()>>),
}

#[derive(Clone, Debug)]
pub struct Store(mpsc::Sender<Work>);
impl Store {
    /// Called before the window loop. A failed open never replaces an existing database.
    pub fn start(path: &Path) -> Result<(Self, Book, Receiver<String>)> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let db = Connection::open(path)?;
        let version: i32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version <= 4, "History needs a newer Burl");
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
            PRAGMA foreign_keys=ON;
            BEGIN;
            CREATE TABLE IF NOT EXISTS workspace(id INTEGER PRIMARY KEY, state TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS blocks(pane INTEGER NOT NULL, seq INTEGER NOT NULL,
                body BLOB NOT NULL, PRIMARY KEY(pane, seq));
            CREATE TABLE IF NOT EXISTS recall(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS help(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS usage(at INTEGER,model TEXT,input INTEGER,output INTEGER,cost REAL);
            CREATE TABLE IF NOT EXISTS events(key TEXT PRIMARY KEY, value TEXT NOT NULL);
            PRAGMA user_version=4;
            COMMIT;",
        )?;
        let json: Option<String> = db
            .query_row("SELECT state FROM workspace WHERE id=1", [], |r| r.get(0))
            .optional()?;
        let book = json
            .map(|s| serde_json::from_str(&s))
            .transpose()?
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let (errors, report) = async_channel::bounded(1);
        thread::spawn(move || worker(db, rx, errors));
        Ok((Self(tx), book, report))
    }
    pub fn save(&self, book: &Book, append: Addition) {
        let _ = self.0.send(Work::Write(book.clone(), append));
    }
    pub fn load(&self, id: Id, before: Option<usize>) -> Receiver<Result<Page>> {
        let (tx, rx) = async_channel::bounded(1);
        let _ = self.0.send(Work::Read(id, before, tx));
        rx
    }
    // Only background workers wait for these reads.
    pub(crate) fn lookup(&self, table: Cache, key: String) -> Option<String> {
        let (tx, rx) = async_channel::bounded(1);
        self.0.send(Work::Lookup(table, key, tx)).ok()?;
        rx.recv_blocking().ok()?.ok()?
    }
    pub(crate) fn cache(&self, table: Cache, key: String, value: Option<String>) {
        let _ = self.0.send(Work::Cache(table, key, value));
    }
    pub(crate) fn charge(&self, model: &str, input: u64, output: u64, cost: Option<f64>) {
        let _ = self.0.send(Work::Charge(model.into(), input, output, cost));
    }
    pub fn usage(&self) -> Result<Usage> {
        let (tx, rx) = async_channel::bounded(1);
        self.0
            .send(Work::Usage(tx))
            .map_err(|_| anyhow::anyhow!("History unavailable"))?;
        rx.recv_blocking()?
    }
    pub fn flush(&self) -> Receiver<Result<()>> {
        let (tx, rx) = async_channel::bounded(1);
        let _ = self.0.send(Work::Flush(tx));
        rx
    }
}
fn worker(mut db: Connection, rx: mpsc::Receiver<Work>, errors: Sender<String>) {
    let mut failure = None;
    for work in rx {
        match work {
            Work::Charge(model, input, output, cost) => {
                if let Err(e) = db.execute(
                    "INSERT INTO usage VALUES(unixepoch(),?1,?2,?3,?4)",
                    params![
                        model,
                        i64::try_from(input).ok(),
                        i64::try_from(output).ok(),
                        cost
                    ],
                ) {
                    let _ = errors.try_send(format!("Could not save usage: {e}"));
                    failure = Some(e.into());
                }
            }
            Work::Usage(tx) => {
                let _=tx.try_send(db.query_row("SELECT COUNT(*), COALESCE(SUM(input),0), COALESCE(SUM(output),0), TOTAL(cost), COUNT(*)-COUNT(cost) FROM usage",[],|row| Ok(Usage{requests:row.get(0)?,input:row.get(1)?,output:row.get(2)?,spent:row.get(3)?,unreported:row.get(4)?})).map_err(Into::into));
            }
            Work::Write(book, append) => {
                if let Err(e) = write(&mut db, &book, append) {
                    let _ = errors.try_send(format!("Could not save history: {e}"));
                    failure = Some(e);
                }
            }
            Work::Read(id, before, tx) => {
                let _ = tx.try_send(read(&db, id, before));
            }
            Work::Lookup(table, key, tx) => {
                let sql = format!("SELECT value FROM {} WHERE key=?1", table.table());
                let _ = tx.try_send(
                    db.query_row(&sql, [key], |row| row.get(0))
                        .optional()
                        .map_err(Into::into),
                );
            }
            Work::Cache(table, key, value) => {
                let t = table.table();
                let result = if let Some(value) = value {
                    db.execute(
                        &format!("INSERT OR REPLACE INTO {t} VALUES(?1,?2)"),
                        [key, value],
                    )
                } else {
                    db.execute(&format!("DELETE FROM {t} WHERE key=?1"), [key])
                };
                if let Err(e) = result {
                    let _ = errors.try_send(format!("Could not save model cache: {e}"));
                    failure = Some(e.into());
                }
            }
            Work::Flush(tx) => {
                let _ = tx.try_send(failure.take().map_or(Ok(()), Err));
            }
        }
    }
}
fn write(db: &mut Connection, book: &Book, append: Addition) -> Result<()> {
    let tx = db.transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO workspace VALUES(1, ?)",
        [serde_json::to_string(book)?],
    )?;
    if let Some((id, block)) = append {
        tx.execute(
            "INSERT INTO blocks SELECT ?1, COALESCE(MAX(seq)+1,0), ?2 FROM blocks WHERE pane=?1",
            params![i64::try_from(id)?, serde_json::to_vec(&*block)?],
        )?;
    }
    tx.commit()?;
    Ok(())
}
fn read(db: &Connection, id: Id, before: Option<usize>) -> Result<Page> {
    let mut query = db.prepare_cached(
        "SELECT seq,body FROM blocks WHERE pane=?1 AND seq<?2 ORDER BY seq DESC LIMIT ?3",
    )?;
    let mut rows = query.query(params![
        i64::try_from(id)?,
        before.map(i64::try_from).transpose()?.unwrap_or(i64::MAX),
        PAGE as i64
    ])?;
    let mut page = Page {
        blocks: Vec::new(),
        before: 0,
    };
    while let Some(row) = rows.next()? {
        page.before = row.get::<_, i64>(0)?.try_into()?;
        let data: Vec<u8> = row.get(1)?;
        page.blocks.push(Arc::new(serde_json::from_slice(&data)?));
    }
    page.blocks.reverse();
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threads::Axis;
    use burl_term::{Frame, Palette, Size};
    fn block(i: usize) -> Arc<Block> {
        Arc::new(Block {
            command: format!("echo {i}"),
            folder: "sample".into(),
            exit: Some(0),
            elapsed: std::time::Duration::from_millis(15),
            output: Frame::transcript(
                Size {
                    cols: 30,
                    rows: 1,
                    cell_width: 8,
                    cell_height: 21,
                },
                Palette::default(),
                format!("\x1b[31mresult {i}").as_bytes(),
            ),
        })
    }
    #[test]
    fn restart_eight_threads() -> Result<()> {
        // Separate processes detect missing shutdown flushes and accidental in-memory restores.
        if let Ok(path) = std::env::var("BURL_HISTORY_TEST_CHILD") {
            let (store, mut book, _) = Store::start(Path::new(&path))?;
            for n in 0..8 {
                let id = book.new_thread(format!("folder {n}"));
                book.thread_mut(id).rename(&format!("task {n}"));
                store.save(&book, Some((id, block(n))));
            }
            let id = book.split(Axis::Right);
            book.split(Axis::Down);
            book.set_group(1, "Build");
            book.set_group(4, "Build");
            book.toggle_group(1);
            book.thread_mut(8).panes[0].running = Some("do not restart".into());
            for i in 0..70 {
                store.save(&book, Some((id, block(i))));
            }
            store.flush().recv_blocking()??;
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("burl.db");
        let status = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "history::tests::restart_eight_threads"])
            .env("BURL_HISTORY_TEST_CHILD", &file)
            .status()?;
        assert!(status.success());
        let (store, book, _) = Store::start(&file)?;
        assert_eq!(book.list.len(), 8);
        assert_eq!(book.active, 8);
        assert!(book.folded_groups.contains("Build"));
        assert_eq!(book.order("build"), [4, 1]);
        for (n, t) in book.list.iter().enumerate() {
            assert_eq!(t.title, format!("task {n}"));
            assert_eq!(t.panes[0].folder, format!("folder {n}"));
            assert!(!t.busy());
            let page = store.load(t.id, None).recv_blocking()??;
            assert_eq!(page.blocks[0].output.text(), format!("result {n}"));
            assert_eq!(page.blocks[0].command, format!("echo {n}"));
        }
        assert_eq!(book.current().tree.neighbor(9, "down"), Some(10));
        let page = store.load(9, None).recv_blocking()??;
        assert_eq!(page.before, 6);
        assert_eq!(page.blocks.last().unwrap().output.text(), "result 69");
        assert_eq!(
            store
                .load(9, Some(page.before))
                .recv_blocking()??
                .blocks
                .len(),
            6
        );
        Ok(())
    }
}
