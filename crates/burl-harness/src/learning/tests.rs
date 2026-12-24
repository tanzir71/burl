use super::*;
fn setup() -> (tempfile::TempDir, Library, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("user/.burl");
    let db = Store::start(&home.join("history.db")).unwrap().0;
    let cwd = tmp.path().join("project");
    fs::create_dir_all(cwd.join(".git")).unwrap();
    (tmp, Library::new(home, "pc".into(), db), cwd)
}
const SWAP: &str = "npm install>pnpm install";
#[test]
fn learn_mask_and_forget() -> Result<()> {
    let (_tmp, lib, cwd) = setup();
    let gate = Gate::new(cfg!(windows), "", "");
    let offer = |exit| lib.record(&cwd, "npm install", "pnpm install", exit, None);
    assert!(offer(1)?.is_none());
    lib.record(&cwd, "echo TOKEN=value", "echo TOKEN=value", 0, None)?;
    for _ in 0..3 {
        assert!(offer(0)?.is_none())
    }
    let dir = lib.inspect(&cwd)?;
    assert!(!dir.evidence[1].offered.contains("=value"));
    assert_eq!(dir.project.habits[0].totals(), (3, 0));
    assert!(
        dir.apply(&gate, "npm install", "install dependencies")
            .is_none()
    );
    assert_eq!(offer(0)?.unwrap().swap, SWAP);
    assert!(
        lib.record(&cwd, "pnpm install", "pnpm install", 0, Some(SWAP))?
            .is_none()
    );
    let dir = lib.inspect(&cwd)?;
    assert_eq!(
        dir.apply(&gate, "npm install", "install dependencies")
            .unwrap()
            .0,
        "pnpm install"
    );
    assert!(dir.apply(&gate, "npm install", "use npm").is_none());
    fs::write(cwd.join("AGENTS.md"), "Use npm")?;
    assert!(
        lib.inspect(&cwd)?
            .apply(&gate, "npm install", "install dependencies")
            .is_none()
    );
    fs::write(cwd.join(".burl/taste/packages.md"), "## packages\n")?;
    for _ in 0..4 {
        offer(0)?;
    }
    let project = lib.inspect(&cwd)?.project;
    assert!(project.habits.is_empty() && project.ignored(SWAP));
    assert!(cwd.join(".burl/taste/forgotten.md").exists());
    Ok(())
}
#[test]
fn projects_and_memory() -> Result<()> {
    let (tmp, lib, cwd) = setup();
    for name in ["another", "third", "project"] {
        let dir = tmp.path().join(name);
        fs::create_dir_all(dir.join(".git"))?;
        lib.record(&dir, "npm install", "pnpm install", 0, None)?;
    }
    let id = lib.inspect(&cwd)?.suggestions[0].clone();
    let dir = lib.edit(&cwd, Edit::Everywhere(id))?;
    assert!(dir.project.habits.is_empty());
    assert_eq!(
        dir.global.habits[0].active("pc", day()).as_deref(),
        Some(SWAP)
    );
    lib.edit(
        &cwd,
        Edit::Memory("".into(), "Tests run with my script".into()),
    )?;
    for _ in 0..3 {
        lib.observe(&cwd, "pnpm dev", "http://localhost:3030", Some(0))?;
        lib.observe(&cwd, "cargo test", "", Some(0))?;
    }
    let dir = lib.inspect(&cwd)?;
    assert_eq!(
        dir.memory,
        "Tests run with my script\n- Dev server is pnpm dev on port 3030\n"
    );
    assert_eq!(dir.server(), Some(("pnpm dev".into(), 3030)));
    Ok(())
}
#[test]
fn routine_is_reviewed_before_saving() -> Result<()> {
    let (_tmp, lib, cwd) = setup();
    for run in 0..5 {
        assert!(lib.inspect(&cwd)?.draft.is_none());
        for cmd in [
            "git status",
            "git log --oneline",
            &format!("git show item{run}"),
        ] {
            lib.observe(&cwd, cmd, "", Some(0))?;
        }
    }
    let dir = lib.inspect(&cwd)?;
    assert!(dir.personal.is_empty());
    let draft = dir.draft.context("missing suggestion")?;
    assert!(draft.toml.contains("{value_3_2}") && !draft.toml.contains("item4"));
    let dir = lib.edit(&cwd, Edit::Save(draft))?;
    assert_eq!(dir.personal[0].id, "git-routine");
    assert!(dir.draft.is_none());
    Ok(())
}
#[test]
fn preview_uses_project_defaults_but_lockfile_wins() -> Result<()> {
    use crate::runner::{self, Command, Event, Request};
    let (_tmp, lib, cwd) = setup();
    fs::write(cwd.join("package.json"), "{}")?;
    lib.edit(&cwd, Edit::Teach(SWAP.into()))?;
    lib.edit(
        &cwd,
        Edit::Memory("".into(), "Dev server is pnpm dev on port 3000".into()),
    )?;
    let preview = || -> Result<_> {
        let mut req = Request::new("set up this project", &cwd);
        req.library = Some(lib.clone());
        let (tx, rx) = runner::start(req);
        let Event::Sheet(sheet) = rx.recv_blocking()? else {
            panic!()
        };
        assert!(
            sheet.question.as_ref().is_some_and(|q| q.preview),
            "{sheet:?}"
        );
        tx.send_blocking(Command::Cancel)?;
        Ok(sheet)
    };
    let sheet = preview()?;
    assert!(sheet.rows.iter().any(|r| r.detail == "pnpm install"));
    assert!(sheet.rows.iter().any(|r| r.detail == "pnpm dev"));
    assert!(sheet.checks.contains("Project memory") && sheet.checks.contains("This project"));
    fs::write(cwd.join("package-lock.json"), "{}")?;
    let sheet = preview()?;
    assert!(sheet.rows.iter().any(|r| r.detail == "npm ci"));
    assert!(!sheet.rows.iter().any(|r| r.detail == "pnpm dev"));
    Ok(())
}
#[test]
fn accepted_proposals_count_and_project_skills_ask_before_running() -> Result<()> {
    use crate::runner::{self, Command, Event, Request};
    let (_tmp, lib, cwd) = setup();
    lib.record(&cwd, "npm install", "pnpm install", 0, None)?;
    for _ in 0..2 {
        lib.record(&cwd, "pnpm install", "pnpm install", 0, None)?;
    }
    assert!(
        lib.record(&cwd, "pnpm install", "pnpm install", 0, None)?
            .is_some()
    );
    let commands = ["git status", "git log --oneline", "git status -s"].repeat(5);
    let draft =
        skills::suggest(&commands.iter().map(|v| v.to_string()).collect::<Vec<_>>()).unwrap();
    skills::save(&cwd.join(".burl"), &draft)?;
    let mut request = Request::new("/skill git-routine", &cwd);
    request.library = Some(lib);
    let (tx, rx) = runner::start(request);
    let Event::Sheet(sheet) = rx.recv_blocking()? else {
        panic!()
    };
    assert!(
        sheet.personal && sheet.rows.len() == 3 && sheet.rows.iter().all(|r| r.asks),
        "{sheet:?}"
    );
    tx.send_blocking(Command::Run)?;
    loop {
        let Event::Sheet(sheet) = rx.recv_blocking()? else {
            panic!()
        };
        assert!(sheet.output.is_empty());
        if let Some(q) = sheet.question {
            assert!(!q.preview && q.target == "git status");
            tx.send_blocking(Command::No)?;
            break;
        }
    }
    Ok(())
}
