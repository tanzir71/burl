#[cfg(not(burl_vt_trial))]
use super::engine::Grid;
#[cfg(burl_vt_trial)]
use super::trial::Ghost as Grid;
use super::{Block, Engine, Frame, Palette, Size, Update, blocks::Recorder, scripts::Scripts};
use anyhow::{Context, Result};
use async_channel::Receiver;
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

type Screen = Arc<Mutex<Box<dyn Engine>>>;

enum Control {
    Snapshot,
    Resize(Size),
    Update(Update),
    Copy(bool),
    Submit(String),
    Stop,
    Exited,
}
pub enum Notice {
    Started(String),
    Prompt(String),
    Running(String),
    Finished(Arc<Block>),
    Rejected(String),
    Clipboard(String),
    Failed(String),
    Closed,
}

pub struct Session {
    screen: Screen,
    requested: AtomicBool,
    snapshots: Receiver<Frame>,
    control: mpsc::Sender<Control>,
    writer: mpsc::Sender<Vec<u8>>,
}

impl Session {
    pub fn launch(size: Size, palette: Palette) -> (Self, Receiver<()>, Receiver<Notice>) {
        Self::start(size, palette, false, None, None)
    }
    pub fn integrated(size: Size, palette: Palette) -> (Self, Receiver<()>, Receiver<Notice>) {
        Self::start(size, palette, true, None, None)
    }
    pub fn in_folder(
        size: Size,
        palette: Palette,
        folder: PathBuf,
    ) -> (Self, Receiver<()>, Receiver<Notice>) {
        Self::in_folder_with_path(size, palette, folder, None)
    }
    pub fn in_folder_with_path(
        size: Size,
        palette: Palette,
        folder: PathBuf,
        path: Option<String>,
    ) -> (Self, Receiver<()>, Receiver<Notice>) {
        Self::start(size, palette, true, Some(folder), path)
    }
    fn start(
        size: Size,
        palette: Palette,
        integrated: bool,
        folder: Option<PathBuf>,
        path: Option<String>,
    ) -> (Self, Receiver<()>, Receiver<Notice>) {
        let (writer, bytes) = mpsc::channel();
        let (control, commands) = mpsc::channel();
        let (events, notices) = async_channel::unbounded();
        let (wake, dirty) = async_channel::bounded(1);
        let (publish, snapshots) = async_channel::bounded(1);
        let screen: Screen = Arc::new(Mutex::new(Box::new(Grid::new(
            size,
            palette,
            writer.clone(),
        ))));
        let session = Self {
            screen: screen.clone(),
            requested: AtomicBool::new(false),
            snapshots,
            control: control.clone(),
            writer: writer.clone(),
        };
        thread::spawn(move || {
            let result = (|| -> Result<()> {
                let pty = native_pty_system()
                    .openpty(pty_size(size))
                    .context("opening the terminal")?;
                let mut reader = pty.master.try_clone_reader()?;
                let mut sink = pty.master.take_writer()?;
                let mut launched = None;
                let mut failure = None;
                let mut scripts = integrated.then(Scripts::new).transpose()?;
                for (name, args) in shells(integrated) {
                    let Some(executable) = shell_path(name) else {
                        continue;
                    };
                    let mut command = CommandBuilder::new(executable);
                    // portable-pty refreshes PATH from the registry on Windows.
                    // Keep overrides from the parent shell, including toolchains.
                    if let Some(path) = path
                        .as_ref()
                        .map(std::ffi::OsString::from)
                        .or_else(|| std::env::var_os("PATH"))
                    {
                        command.env("PATH", path);
                    }
                    if let Some(cwd) = folder.as_ref().filter(|dir| dir.is_dir()) {
                        command.cwd(cwd);
                    } else if let Ok(cwd) = std::env::current_dir() {
                        command.cwd(cwd);
                    }
                    let hooked = match scripts.as_mut() {
                        Some(hooks) => hooks.configure(name, &mut command)?,
                        None => false,
                    };
                    if !hooked {
                        command.args(args);
                    }
                    command.env("TERM", "xterm-256color");
                    command.env("COLORTERM", "truecolor");
                    command.env("TERM_PROGRAM", "burl");
                    match pty.slave.spawn_command(command) {
                        Ok(child) => {
                            if !hooked {
                                scripts = None;
                            }
                            launched = Some((name, child));
                            break;
                        }
                        Err(error) => failure = Some(error),
                    }
                }
                let Some((name, mut child)) = launched else {
                    return Err(failure.unwrap_or_else(|| anyhow::anyhow!("no shell found")))
                        .context("starting the shell");
                };
                drop(pty.slave);
                let _ = events.try_send(Notice::Started(name.to_string()));
                let feed = screen.clone();
                let changed = wake.clone();
                let ready = Arc::new(AtomicBool::new(false));
                let mut recorder = scripts
                    .as_ref()
                    .map(|hooks| Recorder::new(hooks.nonce.clone(), ready.clone(), events.clone()));
                // Neither a blocked pipe nor a ConPTY resize may stall its reader.
                thread::spawn(move || {
                    let mut buffer = [0u8; 32768];
                    loop {
                        match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(count) => {
                                let bytes = &buffer[..count];
                                let mut grid = feed.lock();
                                if let Some(recorder) = &mut recorder {
                                    recorder.feed(&mut **grid, bytes);
                                } else {
                                    grid.advance(bytes);
                                }
                                drop(grid);
                                let _ = changed.try_send(());
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                                continue;
                            }
                            Err(_) => break,
                        }
                    }
                });
                thread::spawn(move || {
                    for chunk in bytes {
                        if sink.write_all(&chunk).is_err() {
                            break;
                        }
                    }
                });
                let mut killer = child.clone_killer();
                thread::spawn(move || {
                    let _ = child.wait();
                    let _ = control.send(Control::Exited);
                });
                for action in commands {
                    match action {
                        Control::Exited => {
                            // The child has already been reaped. Its PID may be
                            // reused on Unix, so never signal it on normal exit.
                            let _ = events.try_send(Notice::Closed);
                            return Ok(());
                        }
                        Control::Stop => break,
                        Control::Submit(line) => {
                            if let Some(hooks) = &scripts
                                && ready.swap(false, Ordering::AcqRel)
                            {
                                match hooks.submit(&line) {
                                    Ok(bytes) => {
                                        let _ = writer.send(bytes);
                                    }
                                    Err(e) => {
                                        ready.store(true, Ordering::Release);
                                        let _ = events.try_send(Notice::Rejected(e.to_string()));
                                    }
                                }
                            } else {
                                let _ =
                                    events.try_send(Notice::Rejected("The shell is busy".into()));
                            }
                        }
                        Control::Snapshot => {
                            let _ = publish.try_send(screen.lock().frame());
                        }
                        Control::Resize(next) => {
                            screen.lock().resize(next);
                            pty.master.resize(pty_size(next))?;
                        }
                        Control::Update(update) => screen.lock().update(update),
                        Control::Copy(interrupt) => {
                            if let Some(text) = screen.lock().copy() {
                                let _ = events.try_send(Notice::Clipboard(text));
                            } else if interrupt {
                                let _ = writer.send(vec![3]);
                            }
                        }
                    }
                    let _ = wake.try_send(());
                }
                let _ = killer.kill();
                Ok(())
            })();
            if let Err(error) = result {
                let _ = events.try_send(Notice::Failed(format!("{error:#}")));
            }
        });
        (session, dirty, notices)
    }
    /// A sustained stream may never leave the grid unlocked at paint time. In that
    /// case queue one fair lock acquisition on the worker, never on the UI thread.
    pub fn try_frame(&self) -> Option<Frame> {
        let cached = self.snapshots.try_recv().ok();
        if cached.is_some() {
            self.requested.store(false, Ordering::Relaxed);
        }
        if let Some(screen) = self.screen.try_lock() {
            return Some(screen.frame());
        }
        if !self.requested.swap(true, Ordering::Relaxed) {
            let _ = self.control.send(Control::Snapshot);
        }
        cached
    }
    pub fn update(&self, action: Update) {
        let _ = self.control.send(Control::Update(action));
    }
    pub fn resize(&self, size: Size) {
        if size.rows > 0 && size.cols >= 2 {
            let _ = self.control.send(Control::Resize(size));
        }
    }
    pub fn copy(&self, interrupt: bool) {
        let _ = self.control.send(Control::Copy(interrupt));
    }
    pub fn submit(&self, command: String) {
        let _ = self.control.send(Control::Submit(command));
    }
    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.writer.send(bytes);
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.control.send(Control::Stop);
    }
}

fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows,
        cols: size.cols,
        pixel_width: size.cell_width.saturating_mul(size.cols),
        pixel_height: size.cell_height.saturating_mul(size.rows),
    }
}

fn shell_path(name: &str) -> Option<PathBuf> {
    if !cfg!(windows) {
        return Some(PathBuf::from(name));
    }
    // A project directory should never supply the shell. Windows PowerShell
    // ships with the OS, even on machines with a minimal PATH.
    if name == "git-bash" {
        return ["ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(|key| {
                let base = PathBuf::from(std::env::var_os(key)?);
                let base = if key == "LOCALAPPDATA" {
                    base.join("Programs")
                } else {
                    base
                };
                Some(base.join(r"Git\bin\bash.exe"))
            })
            .find(|path| path.is_absolute() && path.is_file());
    }
    if name == "wsl.exe" {
        let root = PathBuf::from(std::env::var_os("SystemRoot")?);
        return root.is_absolute().then(|| root.join("System32").join(name));
    }
    if name == "powershell.exe" {
        let root = PathBuf::from(std::env::var_os("SystemRoot")?);
        return root
            .is_absolute()
            .then(|| root.join(r"System32\WindowsPowerShell\v1.0").join(name));
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|exe| exe.is_file())
}

fn shells(integrated: bool) -> Vec<(&'static str, Vec<&'static str>)> {
    if cfg!(windows) {
        // Explicit choices must never silently run input in another shell.
        match std::env::var("BURL_SHELL").as_deref() {
            Ok("powershell.exe") => return vec![("powershell.exe", vec!["-NoLogo"])],
            Ok("git-bash") => return vec![("git-bash", vec!["-i"])],
            Ok("wsl.exe") if integrated => return vec![("wsl.exe", vec![])],
            _ => {}
        }
        vec![
            ("pwsh.exe", vec!["-NoLogo"]),
            ("powershell.exe", vec!["-NoLogo"]),
        ]
    } else if cfg!(target_os = "macos") {
        vec![("/bin/zsh", vec!["-i"]), ("/bin/bash", vec!["-i"])]
    } else {
        let mut options = vec![("/bin/bash", vec!["-i"]), ("/bin/sh", vec!["-i"])];
        if let Ok(shell) = std::env::var("SHELL")
            && let Some(name) = ["/bin/zsh", "/usr/bin/zsh", "/bin/fish", "/usr/bin/fish"]
                .into_iter()
                .find(|s| *s == shell)
        {
            options.insert(0, (name, vec!["-i"]));
        }
        options
    }
}
