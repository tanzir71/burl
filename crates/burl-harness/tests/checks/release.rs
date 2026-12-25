//! Real local Git, Cargo and npm projects. Only our temporary shims can
//! report GitHub as the destination. Every Git transport is a local file.
use super::*;
use std::path::PathBuf;

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    hub: PathBuf,
    req: Request,
    base: String,
}

fn fixture(node: bool) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("work");
    let tools = tmp.path().join("tools");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&tools).unwrap();
    repo(&root);
    git(&root, &["config", "tag.gpgsign", "false"]);
    git(&root, &["tag", "-a", "v1.0.0", "-m", "initial"]);
    if node {
        fs::write(
            root.join(".npmrc"),
            "offline=true\naudit=false\nupdate-notifier=false\n",
        )
        .unwrap();
        fs::write(root.join("package.json"),r#"{"name":"burl-release-fixture","version":"1.0.0","scripts":{"test":"node --test","build":"node --check example.test.js"}}"#).unwrap();
        fs::write(
            root.join("example.test.js"),
            "require('node:test')('example',()=>{});\n",
        )
        .unwrap();
    } else {
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/lib.rs"), "#[test]\nfn example() {}\n").unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname=\"fixture\"\nversion=\"1.0.1\"\nedition=\"2021\"\n",
        )
        .unwrap();
        fs::write(root.join(".gitignore"), "/target\n").unwrap();
        assert!(
            Process::new("cargo")
                .args(["generate-lockfile", "--offline"])
                .current_dir(&root)
                .status()
                .unwrap()
                .success()
        );
    }
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "A small change"]);
    let base = git(&root, &["rev-parse", "HEAD"]);
    git(&root, &["clone", "--bare", "-q", ".", "../origin.git"]);
    let hub = tmp.path().join("origin.git");
    git(&root, &["remote", "add", "origin", "../origin.git"]);
    fs::write(
        tools.join("git.ps1"),
        r#"
$env:GIT_ALLOW_PROTOCOL="file"
if (($args -join ' ') -match '^remote get-url (?:--push )?--all origin$') {
    'https://github.com/example/project.git'
} else { & git.exe @args }
"#,
    )
    .unwrap();
    fs::write(tools.join("gh.ps1"),r#"
$env:GIT_ALLOW_PROTOCOL="file"
$cmd=$args -join ' '
if ($cmd -eq 'auth status --hostname github.com') { 'ok';return }
if (!$cmd.Contains('--repo github.com/example/project')) { throw 'Unexpected destination' }
$state='.git/mock-draft'
switch -Wildcard ($cmd) {
  'release create v1.0.1 *--verify-tag --generate-notes --draft' {
    if(Test-Path $state){throw 'Duplicate draft'}
    Set-Content $state 'draft'
  }
  'release view v1.0.1 *' {
    $status=Get-Content $state
    $body=if(Test-Path '.git/changed'){'Changed'}else{'Generated release notes'}
    @{id='abc';name='Example';tagName='v1.0.1';isDraft=($status -eq 'draft');body=$body;isImmutable=$false;assets=@()} | ConvertTo-Json -Compress
  }
  'release edit v1.0.1 *--draft=false' {Set-Content $state 'published'}
  'release delete v1.0.1 *--cleanup-tag --yes' {
    Set-Content $state 'deleted'
    & git.exe --git-dir=../origin.git tag -d v1.0.1
  }
  default {throw 'Unexpected gh call'}
}
"#).unwrap();
    fs::write(tools.join("npm.ps1"),r#"
$env:NPM_CONFIG_OFFLINE='true'
$env:NPM_CONFIG_AUDIT='false'
$env:NPM_CONFIG_UPDATE_NOTIFIER='false'
$env:NPM_CONFIG_CACHE=(Join-Path $PSScriptRoot 'cache')
if ($args[0] -eq 'publish') {
    if (!$args[1].EndsWith('.tgz') -or !(Test-Path -LiteralPath $args[1]) -or !$args.Contains('--ignore-scripts')){throw 'Expected an archive'}
    Set-Content .git/mock-npm 'simulated'
} elseif ($args[0] -in @('test','run','version','pack')) {
    if ($args[0] -eq 'pack') {Set-Content .git/mock-pack 'simulated'}
    & npm.cmd @args
} else {throw 'Unexpected npm command'}
"#).unwrap();
    let mut req = Request::new("release a new version", &root);
    let paths = std::env::var_os("PATH").unwrap();
    req.path = Some(
        std::env::join_paths(
            std::iter::once(tools)
                .chain(std::env::split_paths(&paths).filter(|p| !p.join("gh.exe").exists())),
        )
        .unwrap()
        .into_string()
        .unwrap(),
    );
    Fixture {
        _tmp: tmp,
        root,
        hub,
        req,
        base,
    }
}

fn approve(q: &Question) -> Command {
    if q.preview {
        return Command::Run;
    }
    if q.input {
        assert!(q.target.contains("A small change"));
        return Command::Fill("patch".into());
    }
    if q.target.starts_with("gh release edit") {
        assert!(q.target.contains("Generated release notes"));
        assert!(q.risk.network && q.risk.level == Level::H);
    }
    if q.risk.level == Level::H {
        Command::ConfirmHard
    } else {
        Command::Approve
    }
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn local_version_and_two_step_undo() {
    let f = fixture(true);
    let mut undo_steps = 0;
    let result = respond(
        f.req,
        |q| {
            if q.target.starts_with("git push") {
                assert_ne!(git(&f.root, &["rev-parse", "HEAD"]), f.base);
                assert_eq!(git(&f.root, &["tag", "-l", "v1.0.1"]), "v1.0.1");
                return Command::No;
            }
            if q.target.starts_with("git tag -d") || q.target.starts_with("git reset --keep") {
                assert_eq!(q.risk.level, Level::H);
                undo_steps += 1;
            }
            approve(q)
        },
        true,
    );
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert_eq!(undo_steps, 2);
    assert_eq!(git(&f.root, &["rev-parse", "HEAD"]), f.base);
    assert_eq!(git(&f.root, &["status", "--porcelain"]), "");
    assert_eq!(git(&f.root, &["tag", "-l", "v1.0.1"]), "");
    assert_eq!(git(&f.hub, &["tag", "-l", "v1.0.1"]), "");
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn rust_release_and_checked_removal() {
    let f = fixture(false);
    let result = respond(f.req, approve, true);
    assert_eq!(result.completed, Some(true), "{}", result.message);
    assert_eq!(
        fs::read_to_string(f.root.join(".git/mock-draft"))
            .unwrap()
            .trim(),
        "deleted"
    );
    assert_eq!(git(&f.hub, &["tag", "-l", "v1.0.1"]), "");
    assert_eq!(git(&f.root, &["rev-parse", "HEAD"]), f.base);
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn changed_draft_stays_unpublished() {
    let f = fixture(true);
    let result = respond(
        f.req,
        |q| {
            if q.target.starts_with("gh release edit") {
                fs::write(f.root.join(".git/changed"), "changed").unwrap();
            }
            approve(q)
        },
        false,
    );
    assert!(
        result.message.contains("Draft changed"),
        "{}",
        result.message
    );
    assert_eq!(
        fs::read_to_string(f.root.join(".git/mock-draft"))
            .unwrap()
            .trim(),
        "draft"
    );
    assert_eq!(
        git(&f.hub, &["rev-parse", "v1.0.1"]),
        git(&f.root, &["rev-parse", "v1.0.1"])
    );
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn changed_package_never_publishes() {
    let f = fixture(true);
    let result = respond(
        f.req,
        |q| {
            if q.target.starts_with("npm publish") {
                assert!(q.target.contains("package.json") && q.target.contains("example.test.js"));
                assert!(q.risk.network && q.risk.level == Level::H);
                let (path, _) = q
                    .target
                    .strip_prefix("npm publish ")
                    .unwrap()
                    .split_once(" --ignore-scripts")
                    .unwrap();
                fs::write(path.trim_matches('\''), "changed").unwrap();
            }
            approve(q)
        },
        false,
    );
    assert!(
        result.message.contains("Package changed"),
        "{}",
        result.message
    );
    assert!(!f.root.join(".git/mock-npm").exists());
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn simulated_npm_is_separate_and_final() {
    let f = fixture(true);
    let mut asked = false;
    let result = respond(
        f.req,
        |q| {
            if q.target.starts_with("npm publish") {
                assert!(f.root.join(".git/mock-pack").exists());
                assert!(q.risk.network && q.risk.level == Level::H);
                assert!(q.text.contains("cannot be reused") && q.target.contains("package.json"));
                asked = true;
            }
            approve(q)
        },
        false,
    );
    assert!(
        result.completed == Some(true) && asked && !result.undo,
        "{}",
        result.message
    );
    assert_eq!(
        fs::read_to_string(f.root.join(".git/mock-npm"))
            .unwrap()
            .trim(),
        "simulated"
    );
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn moved_tag_blocks_draft_publication() {
    let f = fixture(true);
    let result = respond(
        f.req,
        |q| {
            if q.target.starts_with("gh release edit") {
                git(&f.hub, &["tag", "-f", "v1.0.1", "v1.0.0^{}"]);
            }
            approve(q)
        },
        false,
    );
    assert!(
        result.message.contains("remote tag is missing or changed"),
        "{}",
        result.message
    );
    assert_eq!(
        fs::read_to_string(f.root.join(".git/mock-draft"))
            .unwrap()
            .trim(),
        "draft"
    );
}

#[test]
#[ignore = "disposable Windows Git remotes, real local builds and simulated publication"]
fn failing_build_leaves_no_tag() {
    let f = fixture(true);
    let path = f.root.join("package.json");
    let src = fs::read_to_string(&path)
        .unwrap()
        .replace("node --check example.test.js", "node --check missing.js");
    fs::write(path, src).unwrap();
    git(&f.root, &["commit", "-qam", "Break the build"]);
    git(&f.root, &["push", "origin", "main"]);
    let result = respond(f.req, approve, false);
    assert!(
        result.completed == Some(false) && result.message.contains("Build the package"),
        "{}",
        result.message
    );
    assert!(git(&f.root, &["tag", "-l", "v1.0.1"]).is_empty());
    assert!(git(&f.hub, &["tag", "-l", "v1.0.1"]).is_empty());
}
