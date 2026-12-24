use crate::{
    Engine, Frame, Notice,
    marks::{Mark, Scanner},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct Block {
    pub command: String,
    pub folder: String,
    pub output: Frame,
    pub elapsed: Duration,
    pub exit: Option<i32>,
}

/// Only the PTY reader owns this state. A prompt enables one submission.
pub(crate) struct Recorder {
    scanner: Scanner,
    ready: Arc<AtomicBool>,
    events: async_channel::Sender<Notice>,
    folder: String,
    command: Option<String>,
    started: Option<Instant>,
}
impl Recorder {
    pub fn new(
        nonce: String,
        ready: Arc<AtomicBool>,
        events: async_channel::Sender<Notice>,
    ) -> Self {
        Self {
            scanner: Scanner::sealed(nonce),
            ready,
            events,
            folder: String::new(),
            command: None,
            started: None,
        }
    }

    pub fn feed(&mut self, grid: &mut dyn Engine, bytes: &[u8]) {
        let mut start = 0;
        for (end, mark) in self.scanner.push(bytes) {
            grid.advance(&bytes[start..end]);
            start = end;
            match mark {
                Mark::Folder(path) => self.folder = path,
                Mark::PromptStart => self.ready.store(false, Ordering::Release),
                Mark::InputStart => {
                    self.ready.store(true, Ordering::Release);
                    let _ = self.events.try_send(Notice::Prompt(self.folder.clone()));
                }
                Mark::Command(line) => self.command = Some(line),
                Mark::OutputStart => {
                    self.ready.store(false, Ordering::Release);
                    self.started = Some(Instant::now());
                    // Discard PSReadLine/readline echo, including its scrollback.
                    grid.advance(b"\x1b[2J\x1b[3J\x1b[H");
                    let _ = self
                        .events
                        .try_send(Notice::Running(self.command.clone().unwrap_or_default()));
                }
                Mark::Done(exit) => {
                    let Some(when) = self.started.take() else {
                        continue;
                    };
                    let block = Block {
                        command: self.command.take().unwrap_or_default(),
                        folder: self.folder.clone(),
                        elapsed: when.elapsed(),
                        exit,
                        output: grid.freeze(),
                    };
                    let _ = self.events.try_send(Notice::Finished(Arc::new(block)));
                    grid.advance(b"\x1b[2J\x1b[3J\x1b[H");
                }
            }
        }
        grid.advance(&bytes[start..]);
    }
}
