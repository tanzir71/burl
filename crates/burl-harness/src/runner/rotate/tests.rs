use super::*;
fn identity(seed: u8) -> String {
    format!("ssh-ed25519 {}", STANDARD.encode([seed; 51]))
}

#[test]
fn interactive_prompts_do_not_accept_a_passphrase_or_connect_before_approval() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let local = dir.path().join(".ssh");
    fs::create_dir(&local)?;
    fs::write(local.join("Old.pub"), identity(1))?;
    let (events, output) = async_channel::unbounded();
    let (input, commands) = async_channel::unbounded();
    let mut worker = prepare(
        Request::new("rotate my ssh key", dir.path()),
        commands,
        events,
    )?;
    worker.home = dir.path().to_owned();
    let job = thread::spawn(move || worker.execute());
    let mut answers = ["web@burl.invalid", "Old", "New"].into_iter();
    let mut tabs = vec![];
    while let Ok(event) = output.recv_blocking() {
        match event {
            Event::NewTab { cwd, command, .. } => {
                assert_eq!(cwd, local);
                if tabs.is_empty() {
                    fs::write(local.join("New"), b"unread fixture value")?;
                    fs::write(local.join("New.pub"), identity(2))?;
                }
                tabs.push(command);
            }
            Event::Sheet(state) => {
                let Some(q) = &state.question else { continue };
                let c = if q.preview {
                    Command::Run
                } else if q.input {
                    Command::Fill(answers.next().unwrap().into())
                } else if q.risk.network {
                    assert_eq!(q.risk.level, Level::H);
                    assert_eq!(tabs.len(), 2);
                    assert!(!q.target.contains("unread fixture value"));
                    Command::No
                } else {
                    Command::Approve
                };
                input.try_send(c)?;
            }
            _ => panic!("Unexpected runtime switch"),
        }
    }
    assert!(
        job.join()
            .unwrap()
            .unwrap_err()
            .to_string()
            .contains("Stopped before")
    );
    assert_eq!(
        tabs,
        ["ssh-keygen -t ed25519 -f ./New -C burl", "ssh-add ./New"]
    );
    assert!(answers.next().is_none());
    assert!(!local.join("config").exists());
    Ok(())
}
#[test]
fn only_one_plain_identity_can_be_retired() -> Result<()> {
    let old = identity(1);
    let new = identity(2);
    let other = identity(3);
    let original = format!("# personal\n{other} retain\r\n{old} comment");
    let (both, after) = prepare_lists(&original, &old, &new)?;
    assert_eq!(both, format!("{original}\n{new} burl\n"));
    assert_eq!(after, format!("# personal\n{other} retain\r\n{new} burl\n"));
    for invalid in [
        format!("restrict {old}"),
        format!("{old}\n{old}\n"),
        format!("{old}\n{new}"),
        other,
    ] {
        assert!(prepare_lists(&invalid, &old, &new).is_err());
    }
    assert!(prepare_lists(&original, &new, &new).is_err());
    Ok(())
}
#[test]
fn rejection_has_to_be_authentication_specific() {
    assert!(login_refused(
        255,
        "user@host: Permission denied (publickey)."
    ));
    for err in [
        "Permission denied",
        "Connection refused",
        "Connection closed",
        "Host key verification failed.",
        "Permission denied (password).",
    ] {
        assert!(!login_refused(255, err));
    }
    assert!(!login_refused(1, "Permission denied (publickey)."));
}
#[test]
fn conservative_config_and_stale_guard() -> Result<()> {
    let d = tempfile::tempdir()?;
    let file = d.path().join("config");
    let target = "web@burl.invalid";
    let revise = |s| revise_config(s, target, "before", "after");
    let added = revise("")?;
    assert!(added.contains("User web\n") && added.contains("IdentityFile ~/.ssh/after\n"));
    update_config(&file, None, Some(&added))?;
    assert!(update_config(&file, None, Some(&added)).is_err());
    update_config(&file, Some(&added), None)?;
    let previous = "Host other\n IdentityFile ~/.ssh/before\nHost burl.invalid\r\n IdentityFile ~/.ssh/before # mine\r\n";
    let changed = revise(previous)?;
    assert_eq!(changed, previous.replace("before # mine", "after # mine"));
    fs::write(&file, previous)?;
    update_config(&file, Some(previous), Some(&changed))?;
    fs::write(&file, "# other edit")?;
    assert!(update_config(&file, Some(&changed), Some(previous)).is_err());
    assert_eq!(read_text(&file)?, "# other edit");
    for invalid in [
        "Host *",
        "Include ~/.ssh/*",
        "Host burl.invalid\n User other\n IdentityFile ~/.ssh/before",
        "Host burl.invalid\n IdentityFile ~/.ssh/not-selected",
    ] {
        assert!(revise(invalid).is_err());
    }
    Ok(())
}

#[cfg(windows)]
fn local_rotation(case: &str) -> Result<()> {
    // A real SFTP subsystem with no transport. Change to a unique scratch
    // root and verify a marker before doing anything to the fixture keys.
    let dir = tempfile::tempdir()?;
    let bin = dir.path().join("mock");
    fs::create_dir(&bin)?;
    fs::write(
        bin.join("ssh-add.ps1"),
        r#"
if ($args[0] -ne '-T' -or $args[1] -notin @('old.pub','new.pub')) { throw 'Agent arguments' }
"#,
    )?;
    fs::write(
        bin.join("ssh.ps1"),
        r#"
if ($args[-2] -ne 'web@burl.invalid' -or $args[-1] -ne 'true' -or 'IdentitiesOnly=yes' -notin $args -or 'none' -notin $args -or 'BatchMode=yes' -notin $args) { throw 'Wrong login probe' }
$which=$args[-3]
if ($which -notin @('old.pub','new.pub')) { throw 'Missing key' }
$keys=Get-Content -Raw ./remote/.ssh/authorized_keys
$present=$keys.Contains((Get-Content -Raw $which).Trim())
if ($which -eq 'new.pub' -and (Test-Path ./fail-new)) {$present=$false}
if ($present) {exit 0}
if (Test-Path ./disconnect){ [Console]::Error.WriteLine('Connection reset'); exit 255 }
[Console]::Error.WriteLine('web@burl.invalid: Permission denied (publickey).')
exit 255
"#,
    )?;
    let paths = std::env::var_os("PATH").unwrap();
    let mut req = Request::new("replace my server key", dir.path());
    req.path = Some(
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&paths)))?
            .into_string()
            .unwrap(),
    );
    let (events, _output) = async_channel::unbounded();
    let (_input, commands) = async_channel::unbounded();
    let mut w = prepare(req, commands, events)?;
    w.home = dir.path().join("client");
    let client = w.home.join(".ssh");
    fs::create_dir_all(&client)?;
    let temp = w._temp.path().to_owned();
    let server = temp.join("remote");
    let remote = server.join(".ssh");
    fs::create_dir_all(&remote)?;
    let before = format!("{} other\n{} machine\n", identity(3), identity(1));
    let auth = remote.join("authorized_keys");
    fs::write(&auth, &before)?;
    let key = json!({"old":"old","name":"new","file":"./new","tag":"burl-test","target":"web@burl.invalid"});
    w.b.vars["key"] = key.clone();
    for (name, seed) in [("old.pub", 1), ("new.pub", 2)] {
        fs::write(client.join(name), identity(seed))?;
        fs::write(temp.join(name), identity(seed))?;
    }
    let probe = w.rotation_review(&w.recipe["steps"][3])?;
    assert!(
        probe.contains("sftp -b -") && probe.contains("new.pub") && !probe.contains(&identity(1))
    );
    let mut cmd = Process::new("sftp");
    cmd.args([
        "-b",
        "-",
        "-D",
        "C:/Windows/System32/OpenSSH/sftp-server.exe",
    ]);
    let mut channel = Channel::connect(cmd, &temp, &key)?;
    let location = server.to_str().unwrap().replace('\\', "/");
    channel.checked(&format!("cd \"{location}\""))?;
    fs::write(server.join("disposable"), "burl local check")?;
    channel.checked("get disposable confirmed")?;
    ensure!(
        read_text(&temp.join("confirmed"))? == "burl local check",
        "Not the scratch server"
    );
    w.check_key("old", false)?;
    let mut r = w.read_keys(channel)?;
    assert_eq!(
        read_text(&remote.join("authorized_keys.burl-test"))?,
        before
    );
    if case == "fail-new" {
        fs::write(temp.join(case), "")?;
        let error = w.apply_keys(&mut r, false).unwrap_err().to_string();
        assert!(error.contains("Original access restored"), "{error}");
        assert_eq!(read_text(&auth)?, before);
        return Ok(());
    }
    w.apply_keys(&mut r, false)?;
    assert_eq!(read_text(&auth)?, r.both);
    if case == "changed" {
        let changed = format!("{}# another operator\n", r.both);
        fs::write(&auth, &changed)?;
        assert!(w.apply_keys(&mut r, true).is_err());
        assert_eq!(read_text(&auth)?, changed);
        return Ok(());
    }
    if case == "disconnect" {
        fs::write(temp.join(case), "")?;
        let error = w.apply_keys(&mut r, true).unwrap_err().to_string();
        assert!(error.contains("Original access restored"), "{error}");
        assert_eq!(read_text(&auth)?, before);
        assert!(!client.join("config").exists());
        return Ok(());
    }
    if case != "keep" {
        w.apply_keys(&mut r, true)?;
        assert_eq!(read_text(&auth)?, r.after);
        assert!(read_text(&client.join("config"))?.contains("IdentityFile ~/.ssh/new"));
    }
    w.rotation = Some(r);
    w.undoing = true;
    w.rotate_step(&json!({"do":"rotate"}), None)?;
    assert_eq!(read_text(&auth)?, before);
    assert!(!client.join("config").exists());
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "Windows OpenSSH local SFTP subsystem with disposable public entries and scripted login checks"]
fn sftp_rotation_undo_and_recovery() -> Result<()> {
    for case in ["normal", "keep", "fail-new", "disconnect", "changed"] {
        println!("SFTP case · {case}");
        local_rotation(case)?;
    }
    Ok(())
}
