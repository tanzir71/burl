use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
};
use url::Url;

fn metadata() -> V {
    let expiry = OffsetDateTime::now_utc() + time::Duration::days(89);
    json!({"data":{"limit":10,"usage":1,"limit_remaining":9,"expires_at":format!("{}T00:00:00Z",expiry.date())}})
}
fn sample<'a>(errors: &'a str) -> Excerpt<'a> {
    Excerpt {
        goal: "Fix one failing test",
        step: "one",
        command: "cargo test",
        exit: 101,
        errors,
        function: None,
    }
}
#[test]
fn every_mask_and_limited_lines() -> Result<()> {
    for line in include_str!("../../../../fixtures/mask.jsonl").lines() {
        let v: V = serde_json::from_str(line)?;
        let raw = v["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<String>();
        let t = sample(&raw).redact(v["home"].as_str().unwrap_or(""))?;
        assert_eq!(
            t.user.split_once("Error:\n").unwrap().1,
            v["expect"].as_str().unwrap()
        );
    }
    let lines = (0..50)
        .map(|n| format!("line {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let text = sample(&lines).redact("")?;
    assert!(text.user.ends_with("line 39"));
    let raw = format!(r#"{{"api_key": "{}"}}"#, "demo");
    assert!(!sample(&raw).redact("")?.user.contains("demo"));
    Ok(())
}
#[test]
fn disconnected_and_local_stay_silent() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let r = Router {
        api: format!("http://{}", listener.local_addr()?),
        ..Default::default()
    };
    let t = sample("failed").redact("")?;
    assert!(r.preview(&t, 1, false).is_err());
    let auth = SignIn::begin(&r, true)?;
    assert!(!auth.url.contains("callback_url"));
    r.policy(true, false);
    assert!(auth.finish(&r, Some("unused".into())).is_err());
    assert!(r.refresh().is_err() && SignIn::begin(&r, false).is_err());
    assert!(!r.choose(DEFAULT));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}
#[test]
fn bounded_key_and_free_only() -> Result<()> {
    let mut v = metadata();
    Balance::checked(&v)?;
    for (field, bad) in [
        ("limit", json!(11)),
        ("limit_reset", json!("daily")),
        ("expires_at", V::Null),
        ("expires_at", json!("2000-01-01T00:00:00Z")),
    ] {
        v["data"][field] = bad;
        assert!(Balance::checked(&v).is_err());
        v = metadata();
    }
    let router = Router::default();
    {
        let mut s = router.inner.lock().unwrap();
        s.account.balance = Some(Balance::checked(&v)?);
        for (id, p) in [
            (DEFAULT, "0.001"),
            ("never/paid:free", "0.001"),
            ("always/zero:free", "0"),
        ] {
            s.account.models.push(
                Price::parse(&json!({"id":id,"pricing":{"prompt":p,"completion":p}})).unwrap(),
            )
        }
    }
    router.policy(false, false);
    let t = sample("error").redact("")?;
    let first = router.preview(&t, 1, true)?;
    router.policy(false, true);
    assert!(router.send(first, None).is_err());
    assert!(!router.choose(DEFAULT) && !router.choose("never/paid:free"));
    assert_eq!(router.account().selected.unwrap().name, "always/zero:free");
    let free = router.preview(&t, 1, true)?;
    router.policy(true, true);
    assert!(router.send(free, None).is_err());
    let mut state = State::default();
    let now = Instant::now();
    for _ in 0..20 {
        state.reserve_free(now)?;
    }
    assert!(state.reserve_free(now + Duration::from_secs(59)).is_err());
    state.reserve_free(now + Duration::from_secs(60))?;
    Ok(())
}

#[test]
#[ignore = "writes a unique temporary OS credential, local provider only"]
fn loopback_oauth_keychain_and_billing() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let r = Router {
        api: format!("http://{}", listener.local_addr()?),
        user: format!("Burl-test-{}-{}", std::process::id(), crate::threads::now()),
        ..Default::default()
    };
    assert!(matches!(
        r.entry()?.get_password(),
        Err(keyring::Error::NoEntry)
    ));
    struct Clean(Router);
    impl Drop for Clean {
        fn drop(&mut self) {
            let _ = self.0.entry().unwrap().delete_credential();
        }
    }
    let _cleanup = Clean(r.clone());
    let login = SignIn::begin(&r, false)?;
    let u = Url::parse(&login.url)?;
    let query = u
        .query_pairs()
        .into_owned()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(query["expiration"], "90-days");
    assert_eq!(query["limit"], "10");
    let callback = Url::parse(&query["callback_url"])?;
    let state = query["state"].clone();
    let challenge = query["code_challenge"].clone();
    let code_thread = std::thread::spawn(move || {
        for state in ["incorrect", &state] {
            let mut c = TcpStream::connect(("127.0.0.1", callback.port().unwrap())).unwrap();
            write!(c, "GET /callback?state={state}&code=once HTTP/1.1\r\n\r\n").unwrap();
            let mut answer = String::new();
            let _ = c.read_to_string(&mut answer);
            assert!(answer.contains(if state == "incorrect" {
                "400 Bad"
            } else {
                "200 OK"
            }));
        }
    });
    let fake = std::thread::spawn(move || {
        for path in [
            "auth/keys",
            "key",
            "models",
            "key",
            "chat/completions",
            "key",
            "chat/completions",
        ] {
            let mut stream = listener.accept().unwrap().0;
            let mut reader = BufReader::new(&mut stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0)
            }
            let h = headers.to_lowercase();
            assert!(h.lines().next().unwrap().contains(&format!(" /{path} ")));
            let n = h
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap_or("0")
                .parse()
                .unwrap();
            let mut body = vec![0; n];
            reader.read_exact(&mut body).unwrap();
            let v: V = serde_json::from_slice(&body).unwrap_or_default();
            assert_eq!(
                h.contains("authorization: bearer synthetic"),
                matches!(path, "key" | "chat/completions")
            );
            let data = match path {
                "auth/keys" => {
                    assert_eq!(v["code"], "once");
                    assert_eq!(
                        URL_SAFE_NO_PAD.encode(Sha256::digest(
                            v["code_verifier"].as_str().unwrap().as_bytes()
                        )),
                        challenge
                    );
                    json!({"key":"synthetic"})
                }
                "key" => metadata(),
                "models" => {
                    json!({"data":[{"id":DEFAULT,"pricing":{"prompt":"0.000001","completion":"0.000002"}}]})
                }
                _ => {
                    assert_eq!(v["provider"]["allow_fallbacks"], false);
                    assert_eq!(v["provider"]["data_collection"], "deny");
                    assert_eq!(v["provider"]["require_parameters"], true);
                    assert_eq!(v["session_id"], "burl-44");
                    assert!(
                        v["messages"][1]["content"]
                            .as_str()
                            .unwrap()
                            .contains("[an email]")
                    );
                    if h.contains("x-openrouter-cache: true") {
                        json!({"choices":[{"message":{"content":"Explanation"}}],"usage":{"prompt_tokens":22,"completion_tokens":7,"cost":0.002,"prompt_tokens_details":{"cached_tokens":9}}})
                    } else {
                        json!({"error":{"message":"synthetic failure"}})
                    }
                }
            };
            let body = data.to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    login.finish(&r, None)?;
    code_thread.join().unwrap();
    assert_eq!(r.key()?, "synthetic");
    let dir = tempfile::tempdir()?;
    let store = crate::history::Store::start(&dir.path().join("history.db"))?.0;
    let t = sample("person@example.org").redact("")?;
    use crate::runner::{self, Command, Event, Request};
    for yes in [false, true] {
        let mut request = Request::new("/explain --remote echo person@example.org", dir.path());
        request.thread_id = 44;
        request.router = r.clone();
        request.store = Some(store.clone());
        request.context.output = "unrelated scrollback".into();
        request.context.conversation.push(burl_core::model::Turn {
            request: "previous question".into(),
            command: String::new(),
            output: String::new(),
        });
        let (tx, rx) = runner::start(request);
        let mut reviewed = false;
        loop {
            let Event::Sheet(sheet) = rx.recv_blocking()? else {
                panic!("Unexpected execution")
            };
            if let Some(success) = sheet.completed {
                assert!(reviewed);
                assert_eq!(success, yes, "{}", sheet.message);
                if yes {
                    assert_eq!(sheet.cached, Some(9));
                    assert_eq!(sheet.output, "Explanation");
                }
                break;
            }
            if let Some(q) = sheet.question {
                assert!(!reviewed && q.risk.network && q.text.contains("USD"));
                assert!(
                    q.target.contains("echo [an email]")
                        && !q.target.contains("previous question")
                        && !q.target.contains("unrelated scrollback")
                );
                reviewed = true;
                tx.send_blocking(if yes { Command::Approve } else { Command::No })?;
            }
        }
    }
    assert!(r.send(r.preview(&t, 44, false)?, Some(&store)).is_err());
    let usage = store.usage()?;
    assert_eq!(
        (usage.requests, usage.input, usage.output, usage.spent),
        (1, 22, 7, 0.002)
    );
    fake.join().unwrap();
    r.disconnect()?;
    assert!(!r.connected() && r.key().is_err());
    Ok(())
}
