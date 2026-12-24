//! A step owns its process tree. Drain both pipes independently even when
//! the caller has cancelled or the in-memory output limit has been reached.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use process_wrap::std::*;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::Read,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub struct Output {
    pub code: i32,
    pub out: String,
    pub err: String,
}
pub type Env = BTreeMap<OsString, OsString>;

type Tail = Arc<Mutex<Vec<u8>>>;
fn read(
    mut stream: impl Read + Send + 'static,
    tail: Option<Tail>,
) -> thread::JoinHandle<Result<String>> {
    thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0; 16384];
        let mut overflow = false;
        loop {
            let n = stream.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if let Some(tail) = &tail {
                let mut pending = tail.lock().unwrap();
                pending.extend_from_slice(&buf[..n]);
                let excess = pending.len().saturating_sub(65536);
                pending.drain(..excess);
                continue;
            }
            if out.len() + n > 16 * 1024 * 1024 {
                overflow = true;
            } else {
                out.extend_from_slice(&buf[..n]);
            }
        }
        ensure!(!overflow, "Step output exceeded 16 MiB");
        Ok(String::from_utf8_lossy(&out)
            .trim_matches(['\r', '\n'])
            .to_owned())
    })
}
pub fn run(
    cwd: &Path,
    env: &Env,
    line: &str,
    timeout: Duration,
    stream: bool,
    mut poll: impl FnMut(&[u8]) -> Result<()>,
) -> Result<Output> {
    let mut command = CommandWrap::with_new(if cfg!(windows) { "pwsh" } else { "bash" }, |c| {
        if cfg!(windows) {
            let script = include_str!("../../../shell/step.ps1").replace("__BURL_STEP__", line);
            let encoded = STANDARD.encode(
                script
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<u8>>(),
            );
            c.args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
                &encoded,
            ]);
        } else {
            c.args(["-c", line]);
        }
        c.current_dir(cwd)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
    });
    #[cfg(windows)]
    command.wrap(CreationFlags(0x08000000)).wrap(JobObject);
    #[cfg(unix)]
    command.wrap(ProcessGroup::leader());
    command.wrap(KillOnDrop);
    poll(&[])?;
    let mut child = command.spawn().context("Could not start the step")?;
    let tail = stream.then(Tail::default);
    let out = read(child.stdout().take().unwrap(), tail.clone());
    let err = read(child.stderr().take().unwrap(), None);
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let chunk = tail
            .as_ref()
            .map(|tail| std::mem::take(&mut *tail.lock().unwrap()))
            .unwrap_or_default();
        if let Err(e) = poll(&chunk) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!("The step timed out")
        }
        thread::sleep(Duration::from_millis(20));
    };
    let output = Output {
        code: status.code().unwrap_or(-1),
        out: out
            .join()
            .map_err(|_| anyhow::anyhow!("Reading output failed"))??,
        err: err
            .join()
            .map_err(|_| anyhow::anyhow!("Reading errors failed"))??,
    };
    if let Some(tail) = tail {
        poll(&tail.lock().unwrap())?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shell_transport() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let test = |line| {
            run(
                folder.path(),
                &Env::new(),
                line,
                Duration::from_secs(10),
                false,
                |_| Ok(()),
            )
        };
        let out = test(if cfg!(windows) {
            "Write-Output 'one; $two''s'"
        } else {
            "echo 'one; $two'\\''s'"
        })?;
        assert_eq!(out.code, 0, "{}", out.err);
        assert_eq!(out.out, "one; $two's");
        assert_ne!(
            test(if cfg!(windows) {
                "Get-Item ./missing"
            } else {
                "false"
            })?
            .code,
            0
        );
        Ok(())
    }
}
