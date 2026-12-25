use super::*;
use std::{fs, path::Path};

struct Example {
    path: &'static str,
    src: &'static str,
    files: &'static [(&'static str, &'static str)],
    patch: &'static str,
}
const RUST: Example = Example {
    path: "src/lib.rs",
    src: "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n\n#[test]\nfn adds() {\n    assert_eq!(add(3, 2), 5);\n}\n\n#[test]\nfn zeros() {\n    assert_eq!(add(0, 0), 0);\n}\n",
    files: &[(
        "Cargo.toml",
        "[package]\nname = \"sum_demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )],
    patch: "--- a/src/lib.rs\n+++ b/src/lib.rs\n@@ -2 +2 @@\n-    a - b\n+    a + b\n",
};
const JS: Example = Example {
    path: "sum.js",
    src: "function add(a, b) {\n  return a - b;\n}\nmodule.exports = {add};\n",
    files: &[
        ("package.json", r#"{"scripts":{"test":"node --test"}}"#),
        (
            "sum.test.js",
            "const {test} = require('node:test');\nconst assert = require('node:assert/strict');\nconst {add} = require('./sum');\ntest('adds', () => assert.equal(add(3,2), 5));\ntest('zeros', () => assert.equal(add(0,0), 0));\n",
        ),
    ],
    patch: "--- a/sum.js\n+++ b/sum.js\n@@ -2 +2 @@\n-  return a - b;\n+  return a + b;\n",
};
const PY: Example = Example {
    path: "adder.py",
    src: "# Simplified example\ndef add(a, b):\n    return a - b\n",
    files: &[
        (
            "test_adder.py",
            "import unittest\nfrom adder import add\nclass Sum(unittest.TestCase):\n    def test_adds(self):\n        self.assertEqual(add(3, 2), 5)\n    def test_zero(self):\n        self.assertEqual(add(0, 0), 0)\n",
        ),
        (
            ".burl/memory.md",
            "Tests run with python -m unittest discover, about 1 s\n",
        ),
    ],
    patch: "--- a/adder.py\n+++ b/adder.py\n@@ -3 +3 @@\n-    return a - b\n+    return a + b\n",
};
fn git(dir: &Path, args: &[&str]) {
    assert!(
        std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    );
}
fn init(ex: &Example) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (path, contents) in ex.files.iter().copied().chain([(ex.path, ex.src)]) {
        let dest = root.join(path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, contents).unwrap();
    }
    git(root, &["init", "-q"]);
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "user.name=Tests",
            "-c",
            "user.email=tests@example.invalid",
            "commit",
            "--no-gpg-sign",
            "-qm",
            "initial",
        ],
    );
    dir
}
fn exercise(ex: &Example, answers: Vec<&'static str>, accept: bool, real: bool) {
    let d = init(ex);
    let root = d.path();
    let file = root.join(ex.path);
    let original = format!("{}\n", ex.src);
    fs::write(&file, &original).unwrap();
    let line = if real || ex.path == PY.path {
        "fix the failing test"
    } else {
        "/fix"
    };
    let mut req = Request::new(line, root);
    let job = if real {
        let addr = std::env::var("OLLAMA_HOST").unwrap();
        req.model = models::probe(Kind::Ollama, &addr)
            .unwrap()
            .models
            .into_iter()
            .find(|m| m.name == DEFAULT_MODEL);
        None
    } else {
        let (model, job) = scripted(answers);
        req.model = Some(model);
        Some(job)
    };
    let (tx, rx) = start(req);
    let mut undo = false;
    let mut reviews = 0;
    while let Ok(event) = rx.recv_blocking() {
        let Event::Sheet(s) = event else { panic!() };
        if let Some(result) = s.completed {
            println!("{} · {} · {}", ex.path, s.message, s.checks);
            if undo {
                assert!(result, "{s:?}");
                break;
            }
            assert_eq!(result, accept, "{} {:?}", s.message, s.rows);
            if !accept {
                break;
            }
            assert!(s.undo && reviews > 0 && fs::read_to_string(&file).unwrap().contains("a + b"));
            assert!(
                s.rows
                    .iter()
                    .any(|r| r.title == "Run everything" && r.detail.contains("2 passed"))
            );
            tx.send_blocking(Command::Undo).unwrap();
            undo = true;
        } else if let Some(q) = &s.question {
            assert!(!q.risk.network && !q.risk.blocked());
            if s.patch {
                reviews += 1;
                assert!(q.target.contains(ex.path));
                if real {
                    let changes = |s: &str| {
                        s.lines()
                            .skip(2)
                            .filter(|line| line.starts_with(['+', '-']))
                            .map(String::from)
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(
                        changes(&q.target),
                        changes(ex.patch),
                        "Only the expected synthetic change may run"
                    );
                }
                if !accept {
                    tx.send_blocking(Command::No).unwrap();
                    continue;
                }
            }
            tx.send_blocking(if q.risk.level == burl_core::risk::Level::H {
                Command::ConfirmHard
            } else {
                Command::Approve
            })
            .unwrap()
        }
    }
    assert_eq!(undo, accept);
    assert_eq!(fs::read_to_string(file).unwrap(), original);
    if let Some(job) = job {
        assert!(job.is_finished() || reviews > 0);
        for v in job.join().unwrap() {
            let user = v["messages"][1]["content"].as_str().unwrap();
            assert!(!user.contains(ex.src) && !user.contains("module.exports"));
        }
    }
}
#[test]
fn plain_request_asks_before_running_project_code() {
    let dir = init(&JS);
    let (tx, rx) = start(Request::new("Fix the failing test", dir.path()));
    let mut asked = false;
    loop {
        let Event::Sheet(s) = rx.recv_blocking().unwrap() else {
            panic!()
        };
        if let Some(success) = s.completed {
            assert!(asked && !success && !s.needs_model && !s.undo);
            break;
        }
        if let Some(q) = &s.question {
            assert!(!asked && !q.preview && !q.risk.network && q.target.contains("node --test"));
            asked = true;
            tx.send_blocking(Command::No).unwrap();
        }
    }
    assert_eq!(
        fs::read_to_string(dir.path().join(JS.path)).unwrap(),
        JS.src
    );
}

#[test]
#[ignore = "requires git, node and the platform shell"]
fn passing_suite_stops_without_a_model() {
    let dir = init(&JS);
    let fixed = JS.src.replace("a - b", "a + b");
    fs::write(dir.path().join(JS.path), &fixed).unwrap();
    let (tx, rx) = start(Request::new("Fix the failing test", dir.path()));
    loop {
        let Event::Sheet(s) = rx.recv_blocking().unwrap() else {
            panic!()
        };
        if let Some(success) = s.completed {
            assert!(
                success && s.message.contains("Nothing to fix") && !s.undo,
                "{}",
                s.message
            );
            break;
        }
        if let Some(q) = &s.question {
            assert!(!s.patch && !q.risk.network && q.target.contains("node --test"));
            tx.send_blocking(if q.risk.level == burl_core::risk::Level::H {
                Command::ConfirmHard
            } else {
                Command::Approve
            })
            .unwrap();
        }
    }
    assert_eq!(fs::read_to_string(dir.path().join(JS.path)).unwrap(), fixed);
}

#[test]
#[ignore = "requires git, cargo, node, python and the platform shell"]
fn repair_three_projects() {
    for ex in [&RUST, &JS, &PY] {
        exercise(ex, vec![ex.patch], true, false)
    }
}
#[test]
#[ignore = "requires git, node and the platform shell"]
fn refuse_retry_and_rollback() {
    exercise(&JS, vec![JS.patch], false, false);
    exercise(
        &JS,
        vec![
            "--- a/sum.test.js\n+++ b/sum.test.js\n@@ -1 +1 @@\n-x\n+y\n",
            JS.patch,
        ],
        true,
        false,
    );
    exercise(
        &JS,
        vec![
            "--- a/sum.js\n+++ b/sum.js\n@@ -2 +2 @@\n-  return a - b;\n+  return 5;\n",
            JS.patch,
        ],
        true,
        false,
    );
}
#[test]
#[ignore = "local test model, git, node and the platform shell"]
fn repeated_failure_restores_source() {
    let root = init(&JS);
    let bad = "--- a/sum.js\n+++ b/sum.js\n@@ -2 +2 @@\n-  return a - b;\n+  return a * b;\n";
    let (model, job) = scripted(vec![bad, bad]);
    let mut req = Request::new("please fix the failing test", root.path());
    req.model = Some(model);
    let (tx, rx) = start(req);
    let mut approvals = 0;
    loop {
        let Event::Sheet(s) = rx.recv_blocking().unwrap() else {
            panic!()
        };
        if let Some(success) = s.completed {
            assert!(
                !success && !s.undo && s.message.contains("failed twice"),
                "{}",
                s.message
            );
            break;
        }
        if let Some(q) = &s.question {
            assert!(!q.risk.network && !q.preview);
            if s.patch {
                approvals += 1;
            }
            tx.send_blocking(if q.risk.level == burl_core::risk::Level::H {
                Command::ConfirmHard
            } else {
                Command::Approve
            })
            .unwrap();
        }
    }
    assert_eq!(approvals, 2);
    assert_eq!(job.join().unwrap().len(), 2);
    assert_eq!(
        fs::read_to_string(root.path().join(JS.path)).unwrap(),
        JS.src
    );
}
#[test]
#[ignore = "local Qwen and disposable Rust, JavaScript and Python projects"]
fn repair_with_qwen() {
    for ex in [&RUST, &JS, &PY] {
        exercise(ex, vec![], true, true)
    }
}
