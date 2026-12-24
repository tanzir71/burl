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
            assert_eq!(request, "POST /api/chat HTTP/1.1\r\n");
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
            let body =
                json!({"message":{"content":answer},"prompt_eval_cached_count":520}).to_string();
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
