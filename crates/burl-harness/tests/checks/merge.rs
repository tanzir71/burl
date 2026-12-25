use super::*;

const NAME: &str = "a [1] file.txt";
fn conflict(test_ok: bool) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    repo(root);
    git(root, &["config", "core.autocrlf", "false"]);
    git(root, &["config", "merge.conflictStyle", "diff3"]);
    fs::write(root.join("test_merge.py"),format!(
        "import unittest\nclass Test(unittest.TestCase):\n    def test_merge(self): self.assertTrue({})\n",
        if test_ok {"True"} else {"False"})).unwrap();
    for (branch, content) in [
        ("base", "shared"),
        ("incoming", "incoming text"),
        ("main", "my text"),
    ] {
        if branch == "incoming" {
            git(root, &["switch", "-qc", branch]);
        }
        if branch == "main" {
            git(root, &["switch", "-q", branch]);
        }
        fs::write(root.join(NAME), format!("header\n{content}\nfooter\n")).unwrap();
        fs::write(root.join("other.txt"), format!("{content}\n")).unwrap();
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", branch]);
    }
    let merge = Process::new("git")
        .args(["merge", "incoming"])
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(merge.status.code(), Some(1));
    assert!(root.join(".git/MERGE_HEAD").exists());
    temp
}

fn resolve(q: &Question) -> Command {
    if q.preview {
        return Command::Run;
    }
    if q.input {
        if q.text.starts_with("Type resolve") {
            assert!(q.target.contains(NAME) && q.target.contains("other.txt"));
            return Command::Fill("resolve".into());
        }
        assert!(q.target.contains("my text") && q.target.contains("incoming text"));
        assert!(!q.target.contains("shared"));
        return Command::Fill(
            if q.text.starts_with(NAME) {
                "both"
            } else {
                "theirs"
            }
            .into(),
        );
    }
    if q.risk.level == Level::H {
        assert!(
            q.target.starts_with("git reset --hard ")
                || q.target == "python -m unittest discover -v",
            "{q:?}"
        );
        return Command::ConfirmHard;
    }
    Command::Approve
}

#[test]
#[ignore = "local Qwen and a disposable Git merge"]
fn local_suggestion_is_advisory() {
    use burl_harness::models::{self, Kind};
    let temp = conflict(true);
    let root = temp.path();
    let original = fs::read(root.join(NAME)).unwrap();
    let mut req = Request::new("help me with this conflict", root);
    req.model = models::probe(Kind::Ollama, &std::env::var("OLLAMA_HOST").unwrap())
        .unwrap()
        .models
        .into_iter()
        .find(|m| m.name == burl_core::model::DEFAULT_MODEL);
    assert!(req.model.is_some());
    let mut suggestion = false;
    let result = respond(
        req,
        |q| {
            if q.preview {
                return Command::Run;
            }
            assert!(q.input && !q.risk.network);
            if q.text.starts_with("Type resolve") {
                assert!(q.text.contains("suggest"));
                return Command::Fill("suggest".into());
            }
            assert!(q.target.contains("my text") && q.target.contains("incoming text"));
            suggestion = q.target.starts_with("Local suggestion · ");
            Command::No
        },
        false,
    );
    assert!(
        suggestion && result.completed == Some(false),
        "{}",
        result.message
    );
    assert_eq!(fs::read(root.join(NAME)).unwrap(), original);
    assert!(root.join(".git/MERGE_HEAD").exists());
}

#[test]
fn review_test_commit_and_undo() {
    let temp = conflict(true);
    let root = temp.path();
    let base = git(root, &["rev-parse", "HEAD"]);
    let mut req = Request::new("", root);
    req.error = Some((
        "CONFLICT (content): Merge conflict in other.txt".into(),
        1,
        "git merge incoming".into(),
    ));
    let mut asked = false;
    let final_sheet = respond(
        req,
        |q| {
            if q.target.starts_with("git commit") {
                assert!(q.target.contains(NAME) && q.target.contains("other.txt"));
                assert!(q.text.contains("Tests passed · 1"));
                assert_eq!(
                    fs::read_to_string(root.join(NAME)).unwrap(),
                    "header\nmy text\nincoming text\nfooter\n"
                );
                assert_eq!(
                    fs::read_to_string(root.join("other.txt")).unwrap(),
                    "incoming text\n"
                );
                asked = true;
            }
            if q.target.starts_with("git reset") {
                assert_eq!(git(root, &["rev-parse", "HEAD^1"]), base);
                assert_eq!(
                    git(root, &["rev-parse", "HEAD^2"]),
                    git(root, &["rev-parse", "incoming"])
                );
            }
            resolve(q)
        },
        true,
    );
    assert_eq!(final_sheet.completed, Some(true), "{final_sheet:?}");
    assert!(asked);
    assert_eq!(git(root, &["rev-parse", "HEAD"]), base);
    assert_eq!(git(root, &["status", "--porcelain"]), "");
}

#[test]
fn decline_stale_review_and_abort() {
    let temp = conflict(true);
    let root = temp.path();
    let request = Request::new("help me with this conflict", root);
    let before = fs::read(root.join(NAME)).unwrap();
    let result = respond(
        request.clone(),
        |q| {
            if q.input && q.text.starts_with("other.txt") {
                Command::No
            } else {
                resolve(q)
            }
        },
        false,
    );
    assert_eq!(result.completed, Some(false));
    assert_eq!(fs::read(root.join(NAME)).unwrap(), before);
    let changed = respond(
        request.clone(),
        |q| {
            if q.text.starts_with("Apply these") {
                fs::write(root.join(NAME), "a later change\n").unwrap();
            }
            resolve(q)
        },
        false,
    );
    assert!(
        changed.message.contains("File changed"),
        "{}",
        changed.message
    );
    assert_eq!(fs::read(root.join(NAME)).unwrap(), b"a later change\n");
    fs::write(root.join(NAME), before).unwrap();
    let abort = respond(
        request,
        |q| {
            if q.preview {
                Command::Run
            } else if q.input {
                Command::Fill("abort".into())
            } else {
                assert_eq!(q.risk.level, Level::H);
                assert_eq!(q.target, "git merge --abort");
                Command::ConfirmHard
            }
        },
        false,
    );
    assert_eq!(abort.completed, Some(true), "{}", abort.message);
    assert!(!abort.undo && !root.join(".git/MERGE_HEAD").exists());
}

#[test]
fn edited_file_and_failed_tests_leave_merge_open() {
    let temp = conflict(false);
    let root = temp.path();
    let original = git(root, &["rev-parse", "HEAD"]);
    let result = respond(
        Request::new("resolve merge conflicts", root),
        |q| {
            assert!(!q.target.starts_with("git commit"));
            if q.input && q.text.starts_with(NAME) {
                fs::write(root.join(NAME), "edited manually\n").unwrap();
                return Command::Fill("edited".into());
            }
            resolve(q)
        },
        false,
    );
    assert_eq!(result.completed, Some(false));
    assert!(result.message.contains("test_merge"), "{}", result.message);
    assert!(root.join(".git/MERGE_HEAD").exists());
    assert_eq!(git(root, &["rev-parse", "HEAD"]), original);
    assert_eq!(git(root, &["show", &format!(":{NAME}")]), "edited manually");
}

#[test]
fn changed_index_at_final_prompt_prevents_commit() {
    let temp = conflict(true);
    let root = temp.path();
    let result = respond(
        Request::new("resolve a merge conflict", root),
        |q| {
            if q.target.starts_with("git commit") {
                fs::write(root.join("later.txt"), "later\n").unwrap();
                git(root, &["add", "later.txt"]);
            }
            resolve(q)
        },
        false,
    );
    assert!(
        result.message.contains("index changed"),
        "{}",
        result.message
    );
    assert!(root.join(".git/MERGE_HEAD").exists());
}
