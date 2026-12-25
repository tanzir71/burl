//! Requires an explicitly supplied disposable loopback PostgreSQL cluster.
//! Every scenario creates new databases. No existing database is dropped.
use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const MIGRATION: &str = "ALTER TABLE items ADD COLUMN label text DEFAULT 'ready';\nCREATE INDEX by_label ON items (label);";
fn exercise(scenario: &str) {
    let port = std::env::var("BURL_TEST_PG_PORT").expect("use a disposable local cluster");
    assert!(port.parse::<u16>().is_ok_and(|n| n > 1024));
    let db = format!("burl_{scenario}_{}", std::process::id());
    let sql = |database: &str, line: &str| {
        let out = Process::new("psql")
            .args([
                "-X",
                "-qAt",
                "-w",
                "-h",
                "127.0.0.1",
                "-p",
                &port,
                "-U",
                "burl_test",
                "-v",
                "ON_ERROR_STOP=1",
                "-d",
                database,
                "-c",
                line,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    sql("postgres", &format!("CREATE DATABASE {db}"));
    sql(
        &db,
        "CREATE TABLE items(id integer PRIMARY KEY); INSERT INTO items VALUES (1),(2)",
    );
    let columns = "SELECT count(*) FROM information_schema.columns WHERE table_name='items'";
    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("project");
    let backups = tmp.path().join("local backups");
    fs::create_dir(&folder).unwrap();
    let file = folder.join("change.sql");
    let data = if scenario == "bad" {
        format!("{MIGRATION}\nALTER TABLE missing ADD id integer;")
    } else {
        MIGRATION.into()
    };
    fs::write(&file, &data).unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let health = format!("http://{}/ready", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let (done, n) = (stop.clone(), count.clone());
    let server = thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        while !done.load(Ordering::Relaxed) {
            if let Ok((mut c, _)) = listener.accept() {
                c.set_nonblocking(false).unwrap();
                c.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let mut read = [0; 1024];
                let size = c.read(&mut read).unwrap();
                assert!(read[..size].starts_with(b"GET /ready "));
                n.fetch_add(1, Ordering::Relaxed);
                c.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                    .unwrap();
            } else {
                thread::sleep(Duration::from_millis(10))
            }
        }
    });
    let mut req = Request::new("run the migration", &folder);
    req.backup_root = Some(backups.clone());
    let address = format!("burl_test@127.0.0.1:{port}/{db}");
    let mut answers = [address.clone(), "change.sql".into(), health.clone()].into_iter();
    let mut live = false;
    let mut kept = String::new();
    let mut trial = String::new();
    let sheet = respond(
        req,
        |q| {
            if q.preview {
                return Command::Run;
            }
            if q.input {
                return Command::Fill(answers.next().unwrap());
            }
            assert!(q.risk.network && q.risk.level == Level::H && q.target.contains(&address));
            if q.text.starts_with("Restore the backup as") {
                trial = q.text.split_whitespace().nth(4).unwrap().into();
                assert!(trial.starts_with(&format!("{db}_check_")));
                assert!(q.target.contains(&data));
                assert!(!q.target.contains("PGPASSWORD"));
            }
            if q.text.starts_with("The rehearsal passed") {
                assert!(q.text.contains(&address) && q.target.contains(MIGRATION));
                live = true;
                assert_eq!(sql(&db, columns), "1");
                assert_eq!(sql(&trial, columns), "2");
                assert_eq!(
                    sql(&trial, "SELECT count(*) FROM items WHERE label='ready'"),
                    "2"
                );
                match scenario {
                    "decline" => return Command::No,
                    "edited" => {
                        fs::write(&file, "ALTER TABLE items ADD COLUMN newer boolean;").unwrap()
                    }
                    "rows" => {
                        sql(&db, "INSERT INTO items VALUES (3)");
                    }
                    "archive" => {
                        let dir = fs::read_dir(&backups)
                            .unwrap()
                            .next()
                            .unwrap()
                            .unwrap()
                            .path();
                        let dump = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
                        fs::write(dump, b"changed").unwrap();
                    }
                    _ => {}
                }
            }
            if q.text.starts_with("Verify the migrated") && scenario == "stop" {
                return Command::No;
            }
            if q.text.starts_with("Restore burl_test@") {
                assert!(q.text.contains("Later writes"));
                assert_eq!(sql(&db, columns), "2");
                sql(&db, "INSERT INTO items(id) VALUES (3)");
                kept = q
                    .target
                    .split_whitespace()
                    .map(|s| s.trim_matches(['"', ';']))
                    .find(|s| s.starts_with(&format!("{db}_kept_")))
                    .unwrap()
                    .into();
            }
            Command::ConfirmHard
        },
        scenario == "success",
    );
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(
        sheet.completed,
        Some(scenario == "success"),
        "{}",
        sheet.message
    );
    assert_eq!(live, scenario != "bad", "{}", sheet.message);
    if scenario == "stop" {
        assert_eq!(sql(&db, columns), "2");
        assert!(
            sheet.undo && sheet.message.contains("migration committed"),
            "{}",
            sheet.message
        );
        assert_eq!(count.load(Ordering::Relaxed), 0);
        return;
    }
    assert_eq!(sql(&db, columns), "1");
    assert_eq!(
        sql(&db, "SELECT count(*) FROM items"),
        if scenario == "rows" { "3" } else { "2" }
    );
    match scenario {
        "bad" => {
            assert!(
                sheet.message.contains("operation apply failed"),
                "{}",
                sheet.message
            );
            assert_eq!(sql(&trial, columns), "1");
        }
        "success" => {
            assert_eq!(sql(&kept, columns), "2");
            assert_eq!(sql(&kept, "SELECT count(*) FROM items"), "3");
            assert_eq!(count.load(Ordering::Relaxed), 6);
        }
        "decline" => assert!(sheet.message.contains("Stopped before")),
        "rows" => assert!(sheet.message.contains("row counts differ")),
        "edited" => assert!(sheet.message.contains("SQL changed")),
        "archive" => assert!(sheet.message.contains("Backup changed")),
        _ => unreachable!(),
    }
}

#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn verified_migration_and_undo() {
    exercise("success")
}
#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn rehearsal_error_aborts_transaction() {
    exercise("bad")
}
#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn decline_original() {
    exercise("decline")
}
#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn stale_sql() {
    exercise("edited")
}
#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn new_row_before_approval() {
    exercise("rows")
}
#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn changed_archive() {
    exercise("archive")
}
#[test]
#[ignore = "disposable PostgreSQL cluster"]
fn cancelled_application_check_still_offers_restore() {
    exercise("stop")
}
