//! Loopback-only protocol and end-to-end checks. The real model benchmark
//! uses only fixture text, never working files or session history.
use burl_core::{
    answers::read_answer,
    model::{self, Ask, Context, DEFAULT_MODEL},
};
use burl_harness::{
    history::Store,
    models::{self, Kind, Model},
    runner::*,
};
use serde_json::{Value as V, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};
fn scripted(answers: Vec<&'static str>) -> (Model, thread::JoinHandle<Vec<V>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let model = Model {
        kind: Kind::Ollama,
        addr: listener.local_addr().unwrap(),
        name: "demo".into(),
        window: Some(8192),
        maximum: None,
        bytes: None,
    };
    let job = thread::spawn(move || {
        let mut requests = vec![];
        for answer in answers {
            let (mut conn, _) = listener.accept().unwrap();
            let mut input = BufReader::new(&conn);
            let mut n = 0;
            let mut request = String::new();
            input.read_line(&mut request).unwrap();
            let openai = request == "POST /v1/chat/completions HTTP/1.1\r\n";
            assert!(openai || request == "POST /api/chat HTTP/1.1\r\n");
            loop {
                let mut line = String::new();
                if input.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(s) = line.to_lowercase().strip_prefix("content-length:") {
                    n = s.trim().parse().unwrap();
                }
            }
            let mut buf = vec![0; n];
            input.read_exact(&mut buf).unwrap();
            requests.push(serde_json::from_slice(&buf).unwrap());
            if answer == "disconnect" {
                continue;
            }
            if answer == "slow" {
                thread::sleep(Duration::from_millis(750));
            }
            let body=if openai{json!({"choices":[{"message":{"content":answer}}],"timings":{"cache_n":513},"usage":{"prompt_tokens":780}})}
            else{json!({"message":{"content":answer},"prompt_eval_cached_count":520})}.to_string();
            write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
        requests
    });
    (model, job)
}
fn run(req: Request, allow: bool) -> Sheet {
    let (tx, rx) = start(req);
    let began = Instant::now();
    loop {
        assert!(began.elapsed() < Duration::from_secs(15));
        let Ok(event) = rx.try_recv() else {
            assert!(!rx.is_closed());
            thread::sleep(Duration::from_millis(10));
            continue;
        };
        let Event::Sheet(s) = event else { panic!() };
        if s.completed.is_some() {
            return *s;
        }
        if let Some(q) = &s.question {
            assert!(q.preview && allow, "{q:?}");
            assert!(
                s.rows
                    .iter()
                    .all(|r| r.risk.level == burl_core::risk::Level::R)
            );
            tx.send_blocking(Command::Run).unwrap();
        }
    }
}
#[test]
fn checked_run_and_recall() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("please display these contents creatively", dir.path());
    req.store = Some(Store::start(&dir.path().join("db")).unwrap().0);
    req.context.pwsh = cfg!(windows);
    req.context.output = "password=unseen".into();
    std::fs::write(dir.path().join("memo.txt"), "first").unwrap();
    let (m, job) = scripted(vec![
        "broken",
        r#"{"skill":"none"}"#,
        "cat missing.txt",
        "cat memo.txt",
        "DONE",
    ]);
    req.model = Some(m);
    let s = run(req.clone(), true);
    assert_eq!(s.completed, Some(true), "{s:?}");
    assert_eq!(s.output, "first");
    assert_eq!(s.cached, Some(520));
    let messages = job.join().unwrap();
    assert_eq!(messages.len(), 5);
    assert!(messages[0]["format"].is_object());
    assert_eq!(messages[0]["options"]["num_ctx"], 8192);
    assert_eq!(messages[0]["think"], false);
    assert_eq!(messages[0]["keep_alive"], "15m");
    assert!(!messages[0].to_string().contains("unseen"));
    assert!(messages[1].to_string().contains("JSON object only"));
    assert!(messages[3].to_string().contains("Missing input"));
    assert_eq!(messages[0]["messages"][0], messages[4]["messages"][0]);
    req.model = None;
    req.line = req.line.to_uppercase();
    std::fs::write(dir.path().join("memo.txt"), "new").unwrap();
    let replay = run(req.clone(), true);
    assert_eq!(replay.output, "new");
    assert!(replay.source.contains("Recalled"));
    std::fs::remove_file(dir.path().join("memo.txt")).unwrap();
    assert!(run(req, false).needs_model);
}
#[test]
fn no_guess_and_explanation_never_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("show something unusual here", dir.path());
    for (input, answers, expected) in [
        (
            "show something unusual here",
            vec!["bad", "bad"],
            "Could not work",
        ),
        (
            "show something unusual here",
            vec![r#"{"skill":"none"}"#, "cat absent.txt", "cat absent.txt"],
            "Missing input",
        ),
        (
            "/explain echo hello",
            vec!["It writes a greeting."],
            "Explanation only",
        ),
    ] {
        let (m, job) = scripted(answers);
        req.line = input.into();
        req.model = Some(m);
        let s = run(req.clone(), false);
        assert!(s.rows.is_empty() && s.message.contains(expected), "{s:?}");
        if input.starts_with("/explain") {
            assert_eq!(s.output, "It writes a greeting.")
        }
        job.join().unwrap();
    }
}

#[test]
#[ignore = "requires a local Ollama with qwen3.5:4b, never executes generated text"]
fn measure_local_model() -> anyhow::Result<()> {
    let addr = std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "127.0.0.1:11434".into());
    let server = models::probe(Kind::Ollama, &addr)?;
    let model = server
        .models
        .iter()
        .find(|m| m.name == DEFAULT_MODEL)
        .expect("qwen3.5:4b");
    let context = Context {
        pwsh: true,
        shell: "PowerShell 7".into(),
        folder: "C:/project".into(),
        programs: "git node npm python cargo rg ffmpeg magick docker"
            .split_whitespace()
            .map(String::from)
            .collect(),
        ..Default::default()
    };
    let mut count = 0;
    for (label, src) in [
        ("match", include_str!("../../../fixtures/match.jsonl")),
        (
            "shortlist",
            include_str!("../../../fixtures/shortlist.jsonl"),
        ),
    ] {
        for case in src.lines() {
            let case: V = serde_json::from_str(case)?;
            let line = case["say"].as_str().unwrap();
            let prompt = context.prompt(line, Ask::Pick, &[], "")?;
            let reply = model.ask(&prompt, Ask::Pick)?;
            let value = read_answer(&reply.content);
            let pick = model::pick(&prompt, &value);
            let want = case["want"]
                .as_str()
                .or_else(|| case["expect"]["skill"].as_str());
            count += 1;
            println!(
                "M6 {}",
                json!({"n":count,"test":label,"line":line,"want":want,"slots":case["expect"]["slots"],"answer":value,"accepted":pick.as_ref().ok().and_then(|v|v.as_ref()).map(|p|&p.slots),"dropped":pick.as_ref().ok().and_then(|v|v.as_ref()).map_or(0,|p|p.dropped),"valid":pick.is_ok(),"ms":reply.time.as_millis(),"cached":reply.cached,"evaluated":reply.evaluated})
            );
        }
    }
    for line in include_str!("checks/write.txt").lines() {
        let p = context.prompt(line, Ask::Write, &[], "")?;
        let reply = model.ask(&p, Ask::Write)?;
        let value = read_answer(&reply.content);
        let parse = value["command"].as_str().is_some_and(|cmd| {
            burl_core::written::parse(
                &burl_core::risk::Gate::new(true, "C:/project", "C:/home"),
                cmd,
            )
            .is_ok()
        });
        println!(
            "M6 {}",
            json!({"test":"write","line":line,"answer":value,"literal":parse,"ms":reply.time.as_millis(),"cached":reply.cached})
        );
    }
    Ok(())
}
#[test]
fn glob_rechecked_and_help_cached() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("present each matching note creatively", dir.path());
    req.store = Some(Store::start(&dir.path().join("db")).unwrap().0);
    std::fs::write(dir.path().join("first note.txt"), "one").unwrap();
    std::fs::write(dir.path().join("second.txt"), "two").unwrap();
    req.edited = Some(vec!["cat *.txt".into()]);
    let first = run(req.clone(), true);
    assert_eq!(first.completed, Some(true), "{first:?}");
    assert!(first.output.contains("one") && first.output.contains("two"));
    std::fs::write(dir.path().join("third.txt"), "three").unwrap();
    req.edited = None;
    let next = run(req.clone(), true);
    assert!(
        next.source.contains("Recalled") && next.output.contains("three"),
        "{next:?}"
    );
    req.edited = Some(vec!["git --version".into()]);
    std::sync::Arc::make_mut(&mut req.programs).add("git");
    req.line = "check the git version".into();
    for _ in 0..2 {
        let s = run(req.clone(), true);
        assert!(s.output.contains("git version"), "{s:?}");
    }
    let db = rusqlite::Connection::open(dir.path().join("db")).unwrap();
    let n: i64 = db
        .query_row(
            "SELECT count(*) FROM help WHERE key LIKE 'git/%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}
#[test]
fn recall_an_inferred_skill_and_check_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("which file did I call budget something", dir.path());
    req.store = Some(Store::start(&dir.path().join("db")).unwrap().0);
    std::fs::write(dir.path().join("budget.md"), "one").unwrap();
    let (m, job) = scripted(vec![r#"{"skill":"find-file","slots":{"name":"budget"}}"#]);
    req.model = Some(m);
    let first = run(req.clone(), true);
    job.join().unwrap();
    assert!(first.output.contains("budget.md"), "{first:?}");
    req.model = None;
    std::fs::write(dir.path().join("budget-two.txt"), "two").unwrap();
    let next = run(req.clone(), true);
    assert!(
        next.source.contains("Recalled") && next.output.contains("budget-two.txt"),
        "{next:?}"
    );
}
#[test]
fn invented_port_requires_input_and_nothing_executes_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("my dev server says the port is busy", dir.path());
    let (m, job) = scripted(vec![r#"{"skill":"free-port","slots":{"port":3000}}"#]);
    req.model = Some(m);
    let (tx, rx) = start(req);
    loop {
        let Event::Sheet(sheet) = rx.recv_blocking().unwrap() else {
            panic!()
        };
        assert!(sheet.rows.is_empty());
        if let Some(q) = sheet.question {
            assert!(q.input && q.text.contains("port"));
            tx.send_blocking(Command::Cancel).unwrap();
        }
        if let Some(ok) = sheet.completed {
            assert!(!ok);
            break;
        }
    }
    job.join().unwrap();
}
#[test]
fn server_retry_is_delayed_and_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("/explain echo hi", dir.path());
    let (m, job) = scripted(vec!["disconnect", "disconnect"]);
    req.model = Some(m);
    let start = Instant::now();
    let sheet = run(req, false);
    assert!(start.elapsed() >= Duration::from_secs(1));
    assert!(sheet.message.contains("twice") && sheet.completed == Some(false));
    assert_eq!(job.join().unwrap().len(), 2);
}
#[test]
fn cancel_before_a_late_reply() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("/explain echo hi", dir.path());
    let (m, job) = scripted(vec!["slow"]);
    req.model = Some(m);
    let (tx, rx) = start(req);
    let Event::Sheet(first) = rx.recv_blocking().unwrap() else {
        panic!()
    };
    assert!(first.source.starts_with("Asking "));
    tx.send_blocking(Command::Cancel).unwrap();
    let Event::Sheet(last) = rx.recv_blocking().unwrap() else {
        panic!()
    };
    assert_eq!(last.message, "Stopped");
    assert_eq!(last.completed, Some(false));
    assert_eq!(job.join().unwrap().len(), 1);
    assert!(rx.recv_blocking().is_err());
}
#[test]
fn too_many_commands_never_reach_preview() {
    let dir = tempfile::tempdir().unwrap();
    let mut req = Request::new("show something unusual here", dir.path());
    let (m, job) = scripted(vec![
        r#"{"skill":"none"}"#,
        "echo one",
        "echo two",
        "echo three",
        "echo four",
    ]);
    req.model = Some(m);
    let sheet = run(req, false);
    assert!(
        sheet.rows.is_empty() && sheet.message.contains("three steps"),
        "{}",
        sheet.message
    );
    assert_eq!(job.join().unwrap().len(), 5);
}
#[test]
fn openai_format_sends_schema_only_for_pick() {
    let (mut model, job) = scripted(vec![r#"{"skill":"none"}"#, "echo yes"]);
    model.kind = Kind::Llama;
    for ask in [Ask::Pick, Ask::Write] {
        let p = Context::default()
            .prompt("a port is busy", ask, &[], "")
            .unwrap();
        let r = model.ask(&p, ask).unwrap();
        assert_eq!(r.cached, Some(513));
        assert_eq!(r.evaluated, Some(780));
    }
    let req = job.join().unwrap();
    assert_eq!(req[0]["response_format"]["type"], "json_schema");
    assert!(req[1]["response_format"].is_null());
    assert!(req[0]["options"].is_null());
}

#[path = "checks/repair.rs"]
mod repair;
