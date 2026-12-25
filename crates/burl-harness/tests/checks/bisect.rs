use super::*;

fn history() -> (tempfile::TempDir, String) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    repo(root);
    fs::write(
        root.join("package.json"),
        r#"{"scripts":{"test":"node --test"}}"#,
    )
    .unwrap();
    fs::write(root.join("check.test.js"),"require('node:test')('add',()=>require('node:assert').strictEqual(require('./answer'),42));\n").unwrap();
    fs::write(root.join("answer.js"), "module.exports=42;\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Passing baseline"]);
    git(root, &["tag", "z-passing"]);
    let mut bad = String::new();
    for n in 1..=7 {
        let title = if n == 3 {
            fs::write(root.join("answer.js"), "module.exports=41;\n").unwrap();
            "Planted regression"
        } else {
            fs::write(root.join("file.txt"), format!("Revision {n}")).unwrap();
            "Harmless edit"
        };
        git(root, &["commit", "-qam", title]);
        if n == 3 {
            bad = git(root, &["rev-parse", "HEAD"]);
        }
        if n == 5 {
            git(root, &["tag", "-a", "a-broken", "-m", "Newer tag fails"]);
        }
    }
    fs::write(root.join("file.txt"), "local work").unwrap();
    fs::write(root.join("untracked"), "local file").unwrap();
    (temp, bad)
}

fn accept(q: &Question) -> Command {
    if q.preview {
        return Command::Run;
    }
    if q.target.contains("node --test") && !q.target.contains("git show") {
        assert_eq!(q.risk.level, Level::H);
    }
    if q.risk.level == Level::H {
        Command::ConfirmHard
    } else {
        Command::Approve
    }
}

fn unchanged(root: &Path, head: &str) {
    assert_eq!(git(root, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(root, &["branch", "--show-current"]), "main");
    assert_eq!(fs::read(root.join("file.txt")).unwrap(), b"local work");
    assert_eq!(fs::read(root.join("untracked")).unwrap(), b"local file");
    assert!(!root.join(".git/BISECT_START").exists());
    assert!(git(root, &["stash", "list"]).is_empty());
}

#[test]
#[ignore = "disposable local Git histories and Node test runner"]
fn finds_regression_and_reverts_only_on_new_branch() {
    let (temp, bad) = history();
    let root = temp.path();
    let head = git(root, &["rev-parse", "HEAD"]);
    let mut checked = 0;
    let mut reverted = false;
    let mut restored = false;
    let result = respond(
        Request::new("this used to work", root),
        |q| {
            if q.text.starts_with("Run the same tests on") {
                checked += 1;
            }
            if q.target.starts_with("git revert") {
                assert!(q.target.contains(&bad) && q.target.contains("Planted regression"));
                reverted = true;
            }
            if q.target.starts_with("git branch -D") {
                let branch = q.target.split_whitespace().last().unwrap();
                assert!(branch.starts_with("burl-revert-"));
                assert_eq!(
                    git(root, &["show", &format!("{branch}:answer.js")]),
                    "module.exports=42;"
                );
                unchanged(root, &head);
                restored = true;
            }
            accept(q)
        },
        true,
    );
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert_eq!(checked, 2);
    assert!(reverted && restored);
    unchanged(root, &head);
    assert_eq!(git(root, &["branch", "--list"]), "* main");
}

#[test]
#[ignore = "disposable local Git histories and Node test runner"]
fn decline_revert_keeps_the_result() {
    let (temp, bad) = history();
    let root = temp.path();
    let head = git(root, &["rev-parse", "HEAD"]);
    let result = respond(
        Request::new("find what broke it", root),
        |q| {
            if q.target.starts_with("git revert") {
                Command::No
            } else {
                accept(q)
            }
        },
        false,
    );
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert!(result.output.contains(&bad) && result.message.contains(&bad) && !result.undo);
    unchanged(root, &head);
}

#[test]
#[ignore = "disposable local Git histories and Node test runner"]
fn cancellation_resets_private_bisect() {
    let (temp, _) = history();
    let root = temp.path();
    let head = git(root, &["rev-parse", "HEAD"]);
    let result = respond(
        Request::new("identify the first bad commit", root),
        |q| {
            if q.target.starts_with("git bisect run") {
                Command::No
            } else {
                accept(q)
            }
        },
        false,
    );
    assert_eq!(result.completed, Some(false));
    assert!(
        result
            .rows
            .iter()
            .any(|r| r.title.starts_with("Always close") && r.state == State::Passed),
        "{}",
        result.message
    );
    unchanged(root, &head);
}

fn interrupted_commit(code: u8) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    repo(root);
    let test = root.join("test_math.py");
    let suite = |ok| {
        format!(
            "import unittest\nclass Example(unittest.TestCase):\n    def test_answer(self): self.assertTrue({ok})\n"
        )
    };
    for (n, data) in [
        suite("True"),
        format!("import os\nos._exit({code})\n"),
        suite("False"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&test, data).unwrap();
        git(root, &["add", "test_math.py"]);
        git(root, &["commit", "-qm", &format!("Test version {n}")]);
        if n == 0 {
            git(root, &["tag", "good"]);
        }
    }
    let head = git(root, &["rev-parse", "HEAD"]);
    fs::write(root.join("file.txt"), "local work").unwrap();
    fs::write(root.join("untracked"), "local file").unwrap();
    let mut ran = false;
    let result = respond(
        Request::new("bisect the repo", root),
        |q| {
            ran |= q.target.starts_with("git bisect run");
            assert!(!q.target.starts_with("git revert"));
            accept(q)
        },
        false,
    );
    assert!(ran && result.completed == Some(false), "{}", result.message);
    assert!(!result.message.contains("First bad commit"));
    assert!(
        result
            .rows
            .iter()
            .any(|r| r.title.starts_with("Always close") && r.state == State::Passed)
    );
    unchanged(root, &head);
}

#[test]
#[ignore = "disposable local Git history with a skipped commit"]
fn ambiguous_bisect_never_names_a_culprit() {
    interrupted_commit(125);
}

#[test]
#[ignore = "disposable local Git history with an interrupted test"]
fn exit_130_aborts_the_search() {
    interrupted_commit(130);
}
