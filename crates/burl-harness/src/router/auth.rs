use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
};
use url::Url;

fn nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("Cannot start sign-in"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// One use only. Neither the verifier nor the authorization code goes through
/// the composer, its history, a process argument, or the settings file.
pub struct SignIn {
    pub url: String,
    verifier: String,
    state: String,
    listener: Option<TcpListener>,
    revision: u64,
    start: Instant,
}
impl SignIn {
    pub fn begin(router: &Router, paste: bool) -> Result<Self> {
        let revision = router.enabled()?;
        let verifier = nonce()?;
        let state = nonce()?;
        let mut url = Url::parse("https://openrouter.ai/auth")?;
        url.query_pairs_mut()
            .append_pair("key_label", "Burl")
            .append_pair("limit", "10")
            .append_pair("expiration", "90-days")
            .append_pair("code_challenge_method", "S256")
            .append_pair(
                "code_challenge",
                &URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
            );
        let listener = if paste {
            None
        } else {
            let socket = TcpListener::bind(("127.0.0.1", 0))?;
            socket.set_nonblocking(true)?;
            url.query_pairs_mut()
                .append_pair("state", &state)
                .append_pair(
                    "callback_url",
                    &format!("http://localhost:{}/callback", socket.local_addr()?.port()),
                );
            Some(socket)
        };
        Ok(Self {
            url: url.to_string(),
            verifier,
            state,
            listener,
            revision,
            start: Instant::now(),
        })
    }
    fn callback(&self, first: &str) -> Option<String> {
        let target = first.strip_prefix("GET ")?.split_once(" HTTP/")?.0;
        let query = target.strip_prefix("/callback?")?;
        let values = url::form_urlencoded::parse(query.as_bytes()).collect::<Vec<_>>();
        let single = |k: &str| {
            let mut iter = values.iter().filter(|(name, _)| name == k);
            let v = iter.next()?.1.to_string();
            iter.next().is_none().then_some(v)
        };
        if single("state")? != self.state {
            return None;
        }
        single("code")
    }
    fn wait(&self, router: &Router, socket: &TcpListener) -> Result<String> {
        while self.start.elapsed() < Duration::from_secs(600) {
            router.check(self.revision)?;
            let (mut conn, peer) = match socket.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(75));
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            if !peer.ip().is_loopback() {
                continue;
            }
            conn.set_read_timeout(Some(Duration::from_secs(1)))?;
            conn.set_write_timeout(Some(Duration::from_secs(1)))?;
            let mut line = String::new();
            if BufReader::new((&conn).take(8192))
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let code = self.callback(&line);
            let (status, body) = if code.is_some() {
                ("200 OK", "Return to Burl to finish signing in.")
            } else {
                ("400 Bad Request", "Invalid callback.")
            };
            let _ = write!(
                conn,
                "HTTP/1.1 {status}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Type: text/plain\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            if let Some(c) = code {
                return Ok(c);
            }
        }
        bail!("Sign-in expired")
    }
    pub fn finish(self, router: &Router, pasted: Option<String>) -> Result<()> {
        let code = match &self.listener {
            Some(listener) => self.wait(router, listener)?,
            None => pasted
                .context("Copy the single-use code first")?
                .trim()
                .to_string(),
        };
        ensure!(
            self.start.elapsed() < Duration::from_secs(600)
                && !code.is_empty()
                && code.len() <= 2048
                && !code.contains(char::is_whitespace),
            "Invalid or expired authorization code"
        );
        let body =
            json!({"code":code,"code_verifier":self.verifier,"code_challenge_method":"S256"});
        let v = router.call(self.revision, "auth/keys", None, Some(&body), false)?;
        let key = v["key"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("No key returned")?;
        router.connect(self.revision, key, true)
    }
}
