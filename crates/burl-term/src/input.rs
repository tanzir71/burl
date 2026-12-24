use crate::{Modes, Position};

#[derive(Default, Clone, Copy)]
pub struct Modifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}
impl Modifiers {
    fn bits(self) -> u8 {
        self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
}

pub struct Key<'a> {
    pub key: &'a str,
    pub text: Option<&'a str>,
    pub modifiers: Modifiers,
}
impl Key<'_> {
    pub fn encode(&self, modes: Modes) -> Vec<u8> {
        let key = self.key;
        let m = self.modifiers;
        let modifier = m.bits() + 1;
        let suffix = match key {
            "up" => "A",
            "down" => "B",
            "right" => "C",
            "left" => "D",
            "home" => "H",
            "end" => "F",
            "f1" => "P",
            "f2" => "Q",
            "f3" => "R",
            "f4" => "S",
            _ => "",
        };
        if !suffix.is_empty() {
            return if modifier > 1 {
                format!("\x1b[1;{modifier}{suffix}")
            } else if modes.app_cursor || key.starts_with('f') {
                format!("\x1bO{suffix}")
            } else {
                format!("\x1b[{suffix}")
            }
            .into_bytes();
        }
        let num = match key {
            "insert" => 2,
            "delete" => 3,
            "pageup" | "page-up" => 5,
            "pagedown" | "page-down" => 6,
            "f5" => 15,
            "f6" => 17,
            "f7" => 18,
            "f8" => 19,
            "f9" => 20,
            "f10" => 21,
            "f11" => 23,
            "f12" => 24,
            _ => 0,
        };
        if num != 0 {
            return if modifier > 1 {
                format!("\x1b[{num};{modifier}~")
            } else {
                format!("\x1b[{num}~")
            }
            .into_bytes();
        }
        let mut bytes = match key {
            "enter" => vec![13],
            "escape" => vec![27],
            "backspace" => vec![if m.ctrl { 8 } else { 127 }],
            "tab" if m.shift => b"\x1b[Z".to_vec(),
            "tab" => vec![9],
            "space" if m.ctrl => vec![0],
            "space" => vec![32],
            _ if m.ctrl && !m.alt && key.len() == 1 => match key.as_bytes()[0] {
                b'?' | b'8' => vec![127],
                b'2' => vec![0],
                n @ b'3'..=b'7' => vec![27 + n - b'3'],
                n @ (b'a'..=b'z' | b'@'..=b'_') => vec![n & 31],
                _ => Vec::new(),
            },
            _ => self.text.unwrap_or_default().as_bytes().to_vec(),
        };
        if m.alt && !m.ctrl && !bytes.is_empty() {
            bytes.insert(0, 27);
        }
        bytes
    }
}

pub struct Mouse {
    /// Xterm button number, with 64 and 65 for the wheel.
    pub button: u8,
    pub position: Position,
    pub modifiers: Modifiers,
    pub release: bool,
    pub motion: bool,
}

/// Only report drags and releases for presses delivered to the program.
/// The window may handle a press itself (links, selection, title bar).
#[derive(Default)]
pub struct MouseReporter {
    pressed: [bool; 3],
    last_motion: Option<(Position, u8)>,
}
impl MouseReporter {
    pub fn report(&mut self, event: Mouse, modes: Modes) -> Vec<u8> {
        let button = event.button as usize;
        if !event.motion {
            self.last_motion = None;
        }
        if let Some(pressed) = self.pressed.get_mut(button) {
            if event.release {
                if !std::mem::take(pressed) {
                    return Vec::new();
                }
            } else if event.motion && !*pressed {
                return Vec::new();
            }
        }
        let motion = (event.position, event.button);
        if event.motion && self.last_motion == Some(motion) {
            return Vec::new();
        }
        let bytes = event.encode(modes);
        if !bytes.is_empty() {
            if event.motion {
                self.last_motion = Some(motion);
            } else if !event.release && button < 3 {
                self.pressed[button] = true;
            }
        }
        bytes
    }
}
impl Mouse {
    pub(crate) fn encode(&self, m: Modes) -> Vec<u8> {
        if !m.mouse
            || self.modifiers.shift && !self.release
            || (self.motion && !(m.motion || m.drag && self.button < 3))
        {
            return Vec::new();
        }
        let mut code = if self.release && !m.sgr {
            3
        } else {
            self.button
        };
        code += self.modifiers.bits() * 4 + if self.motion { 32 } else { 0 };
        let x = self.position.col + 1;
        let y = self.position.row + 1;
        if m.sgr {
            let end = if self.release { 'm' } else { 'M' };
            return format!("\x1b[<{code};{x};{y}{end}").into_bytes();
        }
        if x.max(y) > if m.utf8 { 2015 } else { 223 } {
            return Vec::new();
        }
        let mut out = vec![27, b'[', b'M', 32 + code];
        for coord in [x, y] {
            if m.utf8 {
                out.extend(
                    char::from_u32(coord as u32 + 32)
                        .unwrap()
                        .encode_utf8(&mut [0; 4])
                        .as_bytes(),
                );
            } else {
                out.push((coord + 32) as u8);
            }
        }
        out
    }
}
impl Modes {
    pub fn paste_bytes(self, text: &str) -> Vec<u8> {
        let mut clean = text.replace("\r\n", "\n").replace('\r', "\n");
        clean.retain(|c| !c.is_control() || matches!(c, '\n' | '\t'));
        if self.paste {
            format!("\x1b[200~{clean}\x1b[201~").into_bytes()
        } else {
            clean.replace('\n', "\r").into_bytes()
        }
    }
}
