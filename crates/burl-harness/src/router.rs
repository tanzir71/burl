//! OpenRouter is opt-in. Only an approved, masked Exchange can reach chat.
//! All blocking operations (including Credential Manager) run on workers.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value as V, json};
use std::{
    collections::VecDeque,
    io::Read,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

mod auth;
pub use auth::SignIn;
mod exchange;
pub(crate) use exchange::{Excerpt, Text};
const DEFAULT: &str = "z-ai/glm-5.2";
#[derive(Default, Debug, Clone)]
pub struct Balance {
    pub usage: f64,
    pub limit: f64,
    pub remaining: f64,
    pub expires: String,
}
impl Balance {
    fn checked(v: &V) -> Result<Self> {
        let d = &v["data"];
        let limit = d["limit"]
            .as_f64()
            .context("Choose a key with a $10 limit or less")?;
        let usage = d["usage"].as_f64().context("No usage information")?;
        ensure!(
            limit > 0.0 && limit <= 10.0 && d["limit_reset"].is_null() && usage >= 0.0,
            "Use a non-renewing limit of $10 or less"
        );
        let expires = d["expires_at"]
            .as_str()
            .context("Choose an expiry within 90 days")?;
        let end = OffsetDateTime::parse(expires, &Rfc3339)?;
        let now = OffsetDateTime::now_utc();
        ensure!(
            end > now && end <= now + time::Duration::days(90) + time::Duration::minutes(1),
            "Use a valid key expiring within 90 days"
        );
        let remaining = d["limit_remaining"]
            .as_f64()
            .unwrap_or(limit - usage)
            .min(limit - usage)
            .max(0.);
        Ok(Self {
            limit,
            usage,
            remaining,
            expires: expires[..10].into(),
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    pub name: String,
    pub input: f64,
    pub output: f64,
    request: f64,
}
impl Price {
    fn parse(v: &V) -> Option<Self> {
        let p = &v["pricing"];
        let rate = |k: &str| {
            p[k].as_str()?
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.)
        };
        let name = v["id"].as_str()?.to_owned();
        if !name.contains('/') || name.chars().any(char::is_whitespace) {
            return None;
        }
        Some(Self {
            name,
            input: rate("prompt")?,
            output: rate("completion")?,
            request: if p["request"].is_null() {
                0.
            } else {
                rate("request")?
            },
        })
    }
    pub fn free(&self) -> bool {
        self.name.ends_with(":free") && self.input == 0. && self.output == 0. && self.request == 0.
    }
}
#[derive(Debug, Clone, Default)]
pub struct Account {
    pub local: bool,
    pub free: bool,
    pub balance: Option<Balance>,
    pub selected: Option<Price>,
    pub models: Vec<Price>,
}
impl Account {
    fn select(&mut self, name: &str) {
        self.selected = self
            .models
            .iter()
            .find(|p| p.name == name && (!self.free || p.free()))
            .or_else(|| self.models.iter().find(|p| p.free()))
            .cloned()
    }
}
#[derive(Debug, Default)]
struct State {
    account: Account,
    revision: u64,
    free_calls: VecDeque<Instant>,
}
#[derive(Debug, Clone)]
pub struct Router {
    inner: Arc<Mutex<State>>,
    // Serialize credential changes and spend checks, never hold the UI lock over I/O.
    worker: Arc<Mutex<()>>,
    api: String,
    user: String,
}
impl Default for Router {
    fn default() -> Self {
        Self {
            inner: Default::default(),
            worker: Default::default(),
            api: "https://openrouter.ai/api/v1".into(),
            user: "OpenRouter".into(),
        }
    }
}
impl Router {
    pub fn account(&self) -> Account {
        self.inner.lock().unwrap().account.clone()
    }
    pub fn connected(&self) -> bool {
        let s = self.inner.lock().unwrap();
        !s.account.local && s.account.balance.is_some() && s.account.selected.is_some()
    }
    pub fn policy(&self, local: bool, free: bool) {
        let mut s = self.inner.lock().unwrap();
        s.revision += 1;
        s.account.local = local;
        s.account.free = free;
        s.account.select(DEFAULT);
    }
    pub fn choose(&self, name: &str) -> bool {
        let mut s = self.inner.lock().unwrap();
        if s.account.local
            || !s
                .account
                .models
                .iter()
                .any(|p| p.name == name && (!s.account.free || p.free()))
        {
            return false;
        }
        s.revision += 1;
        s.account.select(name);
        true
    }
    pub fn cancel(&self) {
        self.inner.lock().unwrap().revision += 1;
    }
    fn enabled(&self) -> Result<u64> {
        let s = self.inner.lock().unwrap();
        ensure!(!s.account.local, "Stay on this machine is on");
        Ok(s.revision)
    }
    fn check(&self, revision: u64) -> Result<()> {
        ensure!(
            self.enabled()? == revision,
            "OpenRouter settings changed. Review again."
        );
        Ok(())
    }
    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new("Burl", &self.user)
            .map_err(|_| anyhow::anyhow!("OS keychain unavailable"))
    }
    fn key(&self) -> Result<String> {
        self.entry()?
            .get_password()
            .map_err(|_| anyhow::anyhow!("No accessible key. Sign in with OpenRouter."))
    }
    pub fn disconnect(&self) -> Result<()> {
        let _worker = self.worker.lock().unwrap();
        {
            let mut s = self.inner.lock().unwrap();
            s.revision += 1;
            s.account.balance = None;
            s.account.selected = None;
            s.account.models.clear();
        }
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            _ => bail!("Could not remove the key from the OS keychain"),
        }
    }
    pub fn refresh(&self) -> Result<()> {
        let revision = self.enabled()?;
        self.connect(revision, &self.key()?, false)
    }
    fn connect(&self, revision: u64, key: &str, save: bool) -> Result<()> {
        let _worker = self.worker.lock().unwrap();
        let balance = Balance::checked(&self.call(revision, "key", Some(key), None, false)?)?;
        let list = self.call(revision, "models", None, None, false)?;
        let models: Vec<_> = list["data"]
            .as_array()
            .context("No model list")?
            .iter()
            .filter_map(Price::parse)
            .collect();
        ensure!(!models.is_empty(), "No models with valid prices");
        self.check(revision)?;
        if save {
            self.entry()?
                .set_password(key)
                .map_err(|_| anyhow::anyhow!("Could not save to the OS keychain"))?;
        }
        let mut s = self.inner.lock().unwrap();
        ensure!(s.revision == revision, "OpenRouter settings changed");
        s.revision += 1;
        let a = &mut s.account;
        a.models = models;
        a.balance = Some(balance);
        let name = a
            .selected
            .take()
            .map_or_else(|| DEFAULT.to_owned(), |p| p.name);
        a.select(&name);
        Ok(())
    }
    fn call(
        &self,
        revision: u64,
        path: &str,
        key: Option<&str>,
        body: Option<&V>,
        cache: bool,
    ) -> Result<V> {
        let url = format!("{}/{path}", self.api);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(if path == "chat/completions" {
                90
            } else {
                15
            })))
            .build()
            .into();
        self.check(revision)?;
        let result = if let Some(data) = body {
            let mut req = agent.post(&url).header("Content-Type", "application/json");
            if cache {
                req = req.header("X-OpenRouter-Cache", "true")
            }
            if let Some(k) = key {
                req = req.header("Authorization", format!("Bearer {k}"))
            }
            req.send(data.to_string().as_str())
        } else {
            let mut req = agent.get(&url);
            if let Some(k) = key {
                req = req.header("Authorization", format!("Bearer {k}"))
            }
            req.call()
        };
        let response = result.map_err(|_| {
            let mut s = self.inner.lock().unwrap();
            if s.revision == revision {
                s.revision += 1;
                s.account.balance = None;
                s.account.models.clear();
                s.account.selected = None;
            }
            anyhow::anyhow!("OpenRouter unavailable. Check the connection and key.")
        })?;
        ensure!(
            response.status().is_success(),
            "Unexpected OpenRouter response"
        );
        let mut bytes = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(12 * 1024 * 1024)
            .read_to_end(&mut bytes)?;
        let data: V = serde_json::from_slice(&bytes).context("Invalid OpenRouter response")?;
        ensure!(
            data["error"].is_null() && data["choices"][0]["error"].is_null(),
            "OpenRouter declined the request"
        );
        Ok(data)
    }
}
#[cfg(test)]
mod tests;
