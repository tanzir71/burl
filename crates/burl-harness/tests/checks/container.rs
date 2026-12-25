//! No Docker daemon or host volumes. The private CLI fixture records
//! approved changes inside a disposable Compose project.
use super::*;
const BEFORE: &str = "FROM scratch\nCMD [\"/missing\"]\n";
const AFTER: &str = "FROM scratch\nCMD [\"/app\"]\n";
const DOCKER: &str = r#"
$ErrorActionPreference='Stop'
$old='a'*64
$next='b'*64
$image='sha256:'+('c'*64)
$built=Test-Path ./built
$service=if($built){$next}else{$old}
switch($args[0]){
  'context' {'npipe:////./pipe/fixture'}
  'info' {if(Test-Path ./moved){'another'}else{'test-engine'}}
  'ps' {"$old web-1 restarting"; "$next other exited"}
  'inspect' {
    if ($args[-1] -ne $service) {throw 'Unexpected container ID'}
    if (!$built) { "$old|$image|127|false|9|restarting|first|web|" + '""' }
    else{
      $restart=if ((Test-Path ./restart) -and (Test-Path ./seen)) {1} else {0}
      Set-Content ./seen -Value 1
      "$next|$image|0|false|$restart|running|second|web|"+'""'
    }
  }
  'logs' {
    if ($args[-1] -ne $old -or '100' -notin $args) {throw 'Wrong log'}
    Write-Output 'Starting'
    [Console]::Error.WriteLine('missing entrypoint · PASSWORD=private-fixture')
  }
  'compose' {
    if ($args[-1] -ne 'web') {throw 'Wrong service'}
    if ($args[1] -eq 'ps') {$service}
    elseif ($args[1] -eq 'up' -and '--no-deps' -in $args -and '--build' -in $args -and '--wait' -in $args) {
      if(!$built){ Set-Content ./built -Value 'ok' }
      else{Set-Content ./undone -Value 'ok'}
    } else {throw 'Unknown Compose action'}
  }
  default { throw 'Unapproved Docker command' }
}
"#;
fn exercise(case: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let bin = root.join("tools");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("docker.ps1"), DOCKER).unwrap();
    let file = root.join("Dockerfile");
    fs::write(&file, BEFORE).unwrap();
    if case == "restart" {
        fs::write(root.join("restart"), "1").unwrap()
    }
    let mut req = Request::new("my container keeps restarting", root);
    let paths = std::env::var_os("PATH").unwrap();
    req.path = Some(
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&paths)))
            .unwrap()
            .into_string()
            .unwrap(),
    );
    let mut reviewed = false;
    let mut rebuild = false;
    let started = Instant::now();
    let sheet = respond(
        req,
        |q| {
            assert!(!q.target.contains("private-fixture"));
            if q.preview {
                return Command::Run;
            }
            if q.input {
                if q.text.starts_with("Which container") {
                    assert!(q.target.contains("web-1"));
                    return Command::Fill("1".into());
                }
                if q.text.starts_with("Which project") {
                    assert!(reviewed);
                    return Command::Fill("Dockerfile".into());
                }
                assert!(q.text.starts_with("Backed up"));
                fs::write(&file, AFTER).unwrap();
                return Command::Fill("ready".into());
            }
            assert!(q.risk.network && q.risk.level == Level::H);
            if q.target.starts_with("docker run ") {
                assert!(
                    q.target.contains("--network none")
                        && q.target.contains("--entrypoint sh sha256:")
                );
                assert!(
                    q.target.contains("Command not found")
                        && q.target.contains("missing entrypoint")
                        && q.target.contains("[a value]")
                );
                reviewed = true;
                return Command::No;
            }
            assert!(
                q.target.contains("docker compose up")
                    && q.target.contains("CMD")
                    && q.target.contains("/app")
            );
            if q.text.starts_with("Apply ") {
                rebuild = true;
                match case {
                    "decline" => return Command::No,
                    "changed" => fs::write(&file, "another edit").unwrap(),
                    "engine" => fs::write(root.join("moved"), "yes").unwrap(),
                    _ => {}
                }
            } else {
                assert!(q.text.starts_with("Restore Dockerfile"))
            }
            Command::ConfirmHard
        },
        case == "success",
    );
    assert!(reviewed && rebuild, "{}", sheet.message);
    assert_eq!(
        sheet.completed,
        Some(case == "success"),
        "{}",
        sheet.message
    );
    assert!(!sheet.output.contains("private-fixture"));
    match case {
        "success" => {
            assert!(started.elapsed() >= Duration::from_secs(60));
            assert_eq!(fs::read_to_string(file).unwrap(), BEFORE);
            assert!(root.join("undone").exists());
        }
        "restart" => assert!(
            sheet.undo && sheet.message.contains("restarted"),
            "{}",
            sheet.message
        ),
        "changed" => {
            assert!(!root.join("built").exists());
            assert_eq!(fs::read_to_string(file).unwrap(), "another edit");
        }
        "engine" | "decline" => {
            assert!(!root.join("built").exists());
            assert_eq!(fs::read_to_string(file).unwrap(), AFTER);
        }
        _ => unreachable!(),
    }
}
#[test]
#[ignore = "simulated local Docker Engine and a full 60-second observation"]
fn stable_service_and_undo() {
    exercise("success")
}
#[test]
#[ignore = "isolated Docker CLI fixture"]
fn changed_restart_count() {
    exercise("restart")
}
#[test]
#[ignore = "isolated Docker CLI fixture"]
fn changed_file() {
    exercise("changed")
}
#[test]
#[ignore = "isolated Docker CLI fixture"]
fn changed_engine() {
    exercise("engine")
}
#[test]
#[ignore = "isolated Docker CLI fixture"]
fn decline_rebuild() {
    exercise("decline")
}
