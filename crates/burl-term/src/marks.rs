//! Finds shell marks in the raw byte stream, ahead of the terminal engine.
//! A sequence can be cut anywhere between two reads, so the scanner keeps the open part.
//!
//! The scripts in `shell/` seal every mark with `;burl=<nonce>`. When a nonce is set, a mark without it is dropped:
//! any program can print a mark, so an unsealed one proves nothing.

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    PromptStart,
    InputStart,
    /// The line the shell is about to run, as the shell saw it.
    Command(String),
    OutputStart,
    Done(Option<i32>),
    Folder(String),
}

/// Long enough for a long command. A longer open sequence is something else and is dropped.
const LIMIT: usize = 64 * 1024;

#[derive(Default)]
pub struct Scanner {
    nonce: Option<String>,
    open: Option<Vec<u8>>,
    escape: bool,
}

impl Scanner {
    pub fn sealed(nonce: impl Into<String>) -> Self {
        Self {
            nonce: Some(nonce.into()),
            ..Self::default()
        }
    }

    /// Each mark comes with the place in `bytes` just after it, so the caller can split what goes to the screen.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<(usize, Mark)> {
        let mut found = Vec::new();
        for (at, &byte) in bytes.iter().enumerate() {
            if self.escape {
                self.escape = false;
                match (byte, self.open.take()) {
                    (b']', _) => self.open = Some(Vec::new()),
                    (b'\\', Some(body)) => {
                        found.extend(self.parse(&body).map(|mark| (at + 1, mark)))
                    }
                    _ => {}
                }
                continue;
            }
            match (byte, self.open.as_mut()) {
                (0x1b, _) => self.escape = true,
                (0x07, Some(_)) => {
                    let body = self.open.take().unwrap_or_default();
                    found.extend(self.parse(&body).map(|mark| (at + 1, mark)));
                }
                (_, Some(body)) if body.len() < LIMIT => body.push(byte),
                (_, Some(_)) => self.open = None,
                _ => {}
            }
        }
        found
    }

    fn parse(&self, body: &[u8]) -> Option<Mark> {
        let mut text = std::str::from_utf8(body).ok()?;
        if let Some(nonce) = &self.nonce {
            text = text.strip_suffix(nonce.as_str())?.strip_suffix(";burl=")?;
        }
        if let Some(rest) = text.strip_prefix("633;E;") {
            return Some(Mark::Command(unescape(rest)));
        }
        if let Some(rest) = text.strip_prefix("633;P;Cwd=") {
            return Some(Mark::Folder(unescape(rest)));
        }
        let mut parts = text.strip_prefix("133;")?.split(';');
        match parts.next()? {
            "A" => Some(Mark::PromptStart),
            "B" => Some(Mark::InputStart),
            "C" => Some(Mark::OutputStart),
            "D" => Some(Mark::Done(parts.next().and_then(|code| code.parse().ok()))),
            _ => None,
        }
    }
}

/// `\\` is a backslash, `\x3b` a semicolon, `\x0a` a line break.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let (piece, used) = match rest.as_bytes() {
            [_, b'\\', ..] => ('\\', 2),
            [_, b'x', b'3', b'b', ..] => (';', 4),
            [_, b'x', b'0', b'a', ..] => ('\n', 4),
            _ => ('\\', 1),
        };
        out.push(piece);
        rest = &rest[used..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(scanner: &mut Scanner, bytes: &[u8]) -> Vec<Mark> {
        scanner
            .push(bytes)
            .into_iter()
            .map(|(_, mark)| mark)
            .collect()
    }

    const STREAM: &[u8] = b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x1b\\a b\r\n\x1b]0;title\x07\x1b]133;D;2\x07";
    const SEALED: &[u8] = b"\x1b]633;E;echo 'a\\x3bb\\\\c';burl=n1\x07\x1b]133;C;burl=n1\x07\x1b]133;D;0\x07\x1b]133;D;0;burl=no\x07\x1b]133;D;3;burl=n1\x07\x1b]633;P;Cwd=/tmp;burl=n1\x07";

    #[test]
    fn reads_a_whole_command() {
        let marks = marks(&mut Scanner::default(), STREAM);
        assert_eq!(
            marks,
            [
                Mark::PromptStart,
                Mark::InputStart,
                Mark::OutputStart,
                Mark::Done(Some(2))
            ]
        );
    }

    #[test]
    fn drops_marks_that_are_not_sealed() {
        let marks = marks(&mut Scanner::sealed("n1"), SEALED);
        let command = Mark::Command("echo 'a;b\\c'".into());
        assert_eq!(
            marks,
            [
                command,
                Mark::OutputStart,
                Mark::Done(Some(3)),
                Mark::Folder("/tmp".into())
            ]
        );
    }

    #[test]
    fn survives_any_split() {
        for (nonce, stream) in [(None, STREAM), (Some("n1"), SEALED)] {
            let fresh = || nonce.map(Scanner::sealed).unwrap_or_default();
            let whole = marks(&mut fresh(), stream);
            for cut in 0..stream.len() {
                let mut scanner = fresh();
                let mut seen = marks(&mut scanner, &stream[..cut]);
                seen.extend(marks(&mut scanner, &stream[cut..]));
                assert_eq!(seen, whole, "cut at {cut}");
            }
        }
    }

    #[test]
    fn ignores_colour_codes_and_endless_sequences() {
        let mut scanner = Scanner::default();
        assert!(scanner.push(b"\x1b[31mred\x1b[0m").is_empty());
        assert!(
            scanner
                .push(&[b"\x1b]133;".as_slice(), &vec![b'x'; LIMIT + 9]].concat())
                .is_empty()
        );
        assert_eq!(
            scanner.push(b"ab\x1b]133;A\x07cd"),
            [(10, Mark::PromptStart)]
        );
    }
}
