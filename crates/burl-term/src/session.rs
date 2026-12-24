use super::{Engine, Frame, Palette, Size, Update, engine::Grid};
use anyhow::{Context, Result};
use async_channel::Receiver;
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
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
    Stop,
    Exited,
}
pub enum Notice {
    Started(String),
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
                for (name, args) in shells() {
                    let mut command = CommandBuilder::new(name);
                    // portable-pty refreshes PATH from the registry on Windows.
                    // Keep overrides from the parent shell, including toolchains.
                    if let Some(path) = std::env::var_os("PATH") {
                        command.env("PATH", path);
                    }
                    command.args(args);
                    command.env("TERM", "xterm-256color");
                    command.env("COLORTERM", "truecolor");
                    command.env("TERM_PROGRAM", "burl");
                    if let Ok(cwd) = std::env::current_dir() {
                        command.cwd(cwd);
                    }
                    match pty.slave.spawn_command(command) {
                        Ok(child) => {
                            launched = Some((name, child));
                            break;
                        }
                        Err(error) => failure = Some(error),
                    }
                }
                let Some((name, mut child)) = launched else {
                    return Err(failure.unwrap()).context("starting the shell");
                };
                drop(pty.slave);
                let _ = events.try_send(Notice::Started(name.to_string()));
                let feed = screen.clone();
                let changed = wake.clone();
                // Neither a blocked pipe nor a ConPTY resize may stall its reader.
                thread::spawn(move || {
                    let mut buffer = [0u8; 32768];
                    loop {
                        match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(count) => {
                                feed.lock().advance(&buffer[..count]);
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

fn shells() -> Vec<(&'static str, Vec<&'static str>)> {
    if cfg!(windows) {
        vec![
            ("pwsh.exe", vec!["-NoLogo"]),
            ("powershell.exe", vec!["-NoLogo"]),
        ]
    } else if cfg!(target_os = "macos") {
        vec![("/bin/zsh", vec!["-i"]), ("/bin/bash", vec!["-i"])]
    } else {
        vec![("/bin/bash", vec!["-i"]), ("/bin/sh", vec!["-i"])]
    }
}
