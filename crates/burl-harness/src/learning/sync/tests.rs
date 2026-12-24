use super::*;
use std::process::Command;
fn profile(root: &Path, id: &str) -> Result<Library> {
    let home = root.join(id).join(".burl");
    let db = Store::start(&home.join("history.db"))?.0;
    Ok(Library::new(home, id.to_string(), db))
}
fn setup(root: &Path) -> Result<String> {
    let bare = root.join("shared.git");
    let status = Command::new("git")
        .args(["init", "-q", "--bare", "-b", "main"])
        .arg(&bare)
        .status()?;
    ensure!(status.success(), "git init");
    Ok(bare.display().to_string())
}
const SHARED: &str = "npm install>pnpm install";
fn teach(lib: &Library) -> Result<()> {
    let project = lib.home.parent().unwrap().join("work");
    fs::create_dir_all(project.join(".git"))?;
    let (a, b) = if lib.device == "desktop" {
        ("git status", "git status -s")
    } else {
        ("cargo test", "cargo test -q")
    };
    for (from, to) in [("npm install", "pnpm install"), (a, b)] {
        for _ in 0..4 {
            lib.record(&project, from, to, 0, None)?;
        }
        let dir = lib.inspect(&project)?;
        let h = dir.project.habits.first().context("Missing local choice")?;
        lib.edit(&project, Edit::Everywhere(h.id.clone()))?;
    }
    lib.edit(&project, Edit::Memory("".into(), "private note".into()))?;
    lib.edit(&project, Edit::Teach("git log>git log --oneline".into()))?;
    Ok(())
}
fn exchange(lib: &Library, url: &str) -> Result<()> {
    let preview = lib.transfer("test/private", url, Mode::Preview, false)?;
    assert!(!preview.done);
    let finished = lib.transfer("test/private", url, Mode::Approve(preview), false)?;
    ensure!(finished.done, "Review changed · {:?}", finished.changes);
    Ok(())
}
fn verify(lib: &Library) -> Result<()> {
    let dir = lib.thread().inspect(lib.home.parent().unwrap())?;
    assert_eq!(dir.global.habits.len(), 3);
    let h = dir.global.habits.iter().find(|h| h.swap == SHARED).unwrap();
    assert_eq!(h.totals(), (8, 0));
    assert_eq!(h.counts.len(), 2);
    for body in lib.last()?.shared.values() {
        assert!(
            !body.contains("private note")
                && !body.contains("git log")
                && !body.contains("history.db")
        );
    }
    println!(
        "{} · 3 habits · 8 independent votes · 2 computers",
        lib.device
    );
    Ok(())
}
#[test]
fn two_orders() -> Result<()> {
    for reverse in [false, true] {
        let tmp = tempfile::tempdir()?;
        let url = setup(tmp.path())?;
        let mut a = profile(tmp.path(), "desktop")?;
        let mut b = profile(tmp.path(), "laptop")?;
        if reverse {
            std::mem::swap(&mut a, &mut b);
        }
        teach(&a)?;
        teach(&b)?;
        let open = a.thread();
        assert_eq!(open.inspect(tmp.path())?.global.habits.len(), 2);
        exchange(&a, &url)?;
        exchange(&b, &url)?;
        exchange(&a, &url)?;
        assert_eq!(open.inspect(tmp.path())?.global.habits.len(), 2);
        verify(&a)?;
        verify(&b)?;
        let dir = b.thread().inspect(tmp.path())?;
        let id = dir
            .global
            .habits
            .iter()
            .find(|h| h.swap == SHARED)
            .unwrap()
            .id
            .clone();
        b.edit(tmp.path(), Edit::Forget(id))?;
        exchange(&b, &url)?;
        exchange(&a, &url)?;
        assert!(a.thread().inspect(tmp.path())?.global.ignored(SHARED));
    }
    Ok(())
}
#[test]
fn export_mask_approval_and_skill_conflicts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let url = setup(tmp.path())?;
    let a = profile(tmp.path(), "desktop")?;
    let b = profile(tmp.path(), "laptop")?;
    let file = "skills/check/SKILL.md";
    files::write(&a.home, file, "private@example.org\nTOKEN=example")?;
    files::write(&a.home, "skills/check/.env", "private data")?;
    let dest = a.export(Some("check"), &tmp.path().join("export"))?;
    assert!(!dest.join(".env").exists());
    assert_eq!(
        files::read(&dest, "SKILL.md")?,
        "[an email]\nTOKEN=[a value]"
    );
    let old = a.transfer("test/private", &url, Mode::Preview, false)?;
    files::write(&a.home, file, "first")?;
    assert!(
        !a.transfer("test/private", &url, Mode::Approve(old), false)?
            .done
    );
    exchange(&a, &url)?;
    exchange(&b, &url)?;
    files::write(&a.home, file, "desktop")?;
    files::write(&b.home, file, "laptop")?;
    exchange(&a, &url)?;
    let mut review = b.transfer("test/private", &url, Mode::Auto, false)?;
    let change = review.changes.iter_mut().find(|c| c.path == file).unwrap();
    assert!(change.conflict && !review.done);
    assert_eq!(change.remote.as_deref(), Some("desktop"));
    change.choice = Some(false);
    assert!(
        b.transfer("test/private", &url, Mode::Approve(review), false)?
            .done
    );
    assert_eq!(files::read(&b.home, file)?, "desktop");
    files::write(&b.home, "skills/new/SKILL.md", "test")?;
    assert!(!b.transfer("test/private", &url, Mode::Auto, false)?.done);
    Ok(())
}
#[test]
#[ignore = "Run under separate Linux accounts with a temporary shared bare repository"]
fn account_cycle() -> Result<()> {
    let home = std::env::home_dir().context("HOME")?;
    let device = std::env::var("BURL_DEVICE")?;
    let lib = profile(&home, &device)?;
    match std::env::var("BURL_STAGE")?.as_str() {
        "teach" => teach(&lib)?,
        "sync" => exchange(&lib, &std::env::var("BURL_TEST_REMOTE")?)?,
        "verify" => verify(&lib)?,
        _ => bail!("Unknown isolated test step"),
    }
    Ok(())
}
