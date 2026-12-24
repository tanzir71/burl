//! Blocking loopback client. Discovery never loads a model, follows a
//! redirect, uses an environment proxy, or sends any part of a prompt.
use anyhow::{Context, Result, ensure};
use burl_core::model::{ANSWER, Ask, DEFAULT_MODEL, Prompt, WINDOW};
use serde_json::{Value as V, json};
use std::{
    io::Read,
    net::SocketAddr,
    thread,
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ollama,
    Studio,
    Llama,
    Other,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::Studio => "LM Studio",
            Self::Llama => "llama.cpp",
            Self::Other => "Another address",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Server {
    pub kind: Kind,
    pub addr: SocketAddr,
    pub models: Vec<Model>,
}
#[derive(Clone, Debug)]
pub struct Model {
    pub kind: Kind,
    pub addr: SocketAddr,
    pub name: String,
    pub window: Option<usize>,
    pub maximum: Option<usize>,
    pub bytes: Option<u64>,
}
#[derive(Debug)]
pub struct Reply {
    pub content: String,
    pub cached: Option<u64>,
    pub evaluated: Option<u64>,
    pub time: Duration,
}
fn local(s: &str) -> Result<SocketAddr> {
    let s = s.trim().trim_end_matches('/');
    let s = s.strip_prefix("http://").unwrap_or(s);
    let s = s
        .strip_prefix("localhost:")
        .map_or_else(|| s.to_owned(), |port| format!("127.0.0.1:{port}"));
    let addr: SocketAddr = s
        .parse()
        .context("Use a loopback address and port, such as 127.0.0.1:8080")?;
    ensure!(
        addr.ip().is_loopback() && addr.port() != 0,
        "Local models must use a loopback address"
    );
    Ok(addr)
}
fn request(addr: SocketAddr, path: &str, post: Option<V>, timeout: Duration) -> Result<V> {
    ensure!(addr.ip().is_loopback(), "This is not a local server");
    let config = ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .build();
    let agent: ureq::Agent = config.into();
    let url = format!("http://{addr}{path}");
    let response = if let Some(body) = post {
        agent
            .post(&url)
            .header("Content-Type", "application/json")
            .send(body.to_string().as_str())?
    } else {
        agent.get(&url).call()?
    };
    ensure!(
        response.status().is_success(),
        "Unexpected model server response"
    );
    let mut data = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut data)?;
    let data: V = serde_json::from_slice(&data)?;
    ensure!(
        data["error"].is_null(),
        "The server could not handle the request"
    );
    Ok(data)
}
fn size(v: &V) -> Option<usize> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .filter(|n| *n > 0)
}
pub fn probe(kind: Kind, address: &str) -> Result<Server> {
    let addr = local(address)?;
    let get = |path: &str| request(addr, path, None, Duration::from_millis(300));
    let data = match kind {
        Kind::Ollama => {
            ensure!(
                get("/api/version")?["version"].is_string(),
                "Expected Ollama"
            );
            get("/api/tags")?["models"].clone()
        }
        Kind::Studio => get("/api/v0/models")?["data"].clone(),
        Kind::Other => get("/v1/models")?["data"].clone(),
        Kind::Llama => {
            let props = get("/props")?;
            let defaults = &props["default_generation_settings"];
            let id = props["model_alias"]
                .as_str()
                .or_else(|| props["model_path"].as_str())
                .or_else(|| defaults["model"].as_str())
                .context("Expected llama.cpp")?;
            json!([{"id":id,"loaded_context_length":defaults["n_ctx"],"max_context_length":props["n_ctx_train"]}])
        }
    };
    let models = data
        .as_array()
        .context("Missing model list")?
        .iter()
        .filter_map(|v| {
            let name = v["id"].as_str().or_else(|| v["name"].as_str())?;
            if name.is_empty()
                || name.chars().any(char::is_control)
                || name.len() > 512
                || matches!(
                    v["type"].as_str(),
                    Some("embeddings" | "embedding" | "reranker")
                )
                || v["remote_host"].is_string()
                || v["remote_model"].is_string()
                || name.to_lowercase().contains("cloud")
            {
                return None;
            }
            let maximum =
                size(&v["max_context_length"]).or_else(|| size(&v["details"]["context_length"]));
            let window = if kind == Kind::Ollama {
                Some(WINDOW)
            } else {
                size(&v["loaded_context_length"])
            };
            Some(Model {
                kind,
                addr,
                name: name.into(),
                window,
                maximum,
                bytes: v["size"].as_u64(),
            })
        })
        .collect();
    Ok(Server { kind, addr, models })
}
/// Load only the shell's own modules, away from the project and the UI.
pub fn shell_inventory(programs: &mut burl_core::Programs) {
    if !cfg!(windows) {
        return;
    }
    let Ok(dir) = tempfile::tempdir() else { return };
    if let Ok(out) = crate::process::run(
        dir.path(),
        &crate::process::Env::new(),
        include_str!("../../../shell/programs.ps1"),
        Duration::from_secs(8),
        false,
        |_| Ok(()),
    ) && out.code == 0
    {
        programs.import_shell(&out.out);
    }
}
pub fn downloads() -> Vec<(&'static str, &'static str)> {
    let mut list = vec![(DEFAULT_MODEL, "4.0 GB")];
    if let Ok(mut system) = sysinfo::System::new() {
        system.refresh_memory();
        let gb = system.total_memory() / 1_000_000_000;
        if gb >= 16 {
            list.push(("qwen3.5:9b", "7.6 GB"));
        }
        if cfg!(target_os = "macos") && gb >= 32 {
            list.extend([("qwen3.6:27b", "19 GB"), ("gemma4:26b", "19 GB")]);
        }
        if cfg!(target_os = "macos") && gb >= 64 {
            list.push(("qwen4:35b-a3b", "37 GB"));
        }
    }
    list
}
pub fn discover() -> Vec<Server> {
    let host = std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "127.0.0.1:11434".into());
    thread::scope(|scope| {
        let ollama = scope.spawn(|| probe(Kind::Ollama, &host));
        let studio = scope.spawn(|| probe(Kind::Studio, "localhost:1234"));
        let llama = scope.spawn(|| {
            probe(Kind::Llama, "127.0.0.1:9931").or_else(|_| probe(Kind::Llama, "127.0.0.1:8080"))
        });
        [ollama, studio, llama]
            .into_iter()
            .filter_map(|h| h.join().ok()?.ok())
            .collect()
    })
}
pub fn preferred(servers: &[Server]) -> Option<Model> {
    servers
        .iter()
        .flat_map(|s| &s.models)
        .find(|m| m.kind == Kind::Ollama && m.name == DEFAULT_MODEL)
        .cloned()
}
impl Server {
    pub fn pull(&self, name: &str) -> Result<()> {
        ensure!(
            self.kind == Kind::Ollama
                && [
                    "qwen3.5:4b",
                    "qwen3.5:9b",
                    "qwen3.6:27b",
                    "gemma4:26b",
                    "qwen4:35b-a3b"
                ]
                .contains(&name),
            "Unknown download"
        );
        let r = request(
            self.addr,
            "/api/pull",
            Some(json!({"model":name,"stream":false})),
            Duration::from_secs(3600),
        )?;
        ensure!(r["status"] == "success", "Download incomplete");
        Ok(())
    }
}
impl Model {
    fn post(&self, path: &str, body: V) -> Result<V> {
        // A cold GPU can take longer than 90 seconds to initialize.
        // The run sheet remains cancellable while the server loads.
        request(self.addr, path, Some(body), Duration::from_secs(300))
    }
    pub fn warm(&mut self) -> Result<()> {
        if self.kind == Kind::Ollama {
            let _=self.post("/api/chat",json!({"model":self.name,"messages":[],"stream":false,"think":false,"keep_alive":"15m","options":{"num_ctx":WINDOW}}))?;
            let data = self.post("/api/show", json!({"model":self.name}))?;
            self.maximum = data["model_info"]
                .as_object()
                .into_iter()
                .flatten()
                .find_map(|(k, v)| k.ends_with(".context_length").then(|| size(v)).flatten());
            self.window = Some(self.maximum.unwrap_or(WINDOW).min(WINDOW));
        } else {
            self.post("/v1/chat/completions",json!({"model":self.name,"messages":[{"role":"user","content":"."}],"max_tokens":1,"stream":false}))?;
            if self.kind == Kind::Studio
                && let Ok(s) = probe(Kind::Studio, &self.addr.to_string())
                && let Some(loaded) = s.models.iter().find(|m| m.name == self.name)
            {
                self.window = loaded.window;
            }
        }
        Ok(())
    }
    pub fn ask(&self, p: &Prompt, ask: Ask) -> Result<Reply> {
        let started = Instant::now();
        let limit = self.window.unwrap_or(WINDOW).min(WINDOW);
        let budget = limit.saturating_sub(p.sizes.iter().sum::<usize>());
        ensure!(
            budget >= 128,
            "Model window is too small. Load with 8,192 tokens and look again."
        );
        let cap = budget.min(ANSWER);
        let mut body = json!({"model":self.name,"stream":false,"messages":p.messages()});
        let ollama = self.kind == Kind::Ollama;
        let path = if ollama {
            body["keep_alive"] = "15m".into();
            body["think"] = false.into();
            body["options"] = json!({"num_ctx":WINDOW,"temperature":0,"num_predict":cap});
            if ask == Ask::Pick {
                body["format"] = p.schema();
            }
            "/api/chat"
        } else {
            body["temperature"] = 0.into();
            body["max_tokens"] = cap.into();
            if ask == Ask::Pick {
                body["response_format"] = json!({"type":"json_schema","json_schema":{"name":"skill","schema":p.schema()}});
            }
            "/v1/chat/completions"
        };
        let v = self.post(path, body)?;
        let msg = if ollama {
            &v["message"]
        } else {
            &v["choices"][0]["message"]
        };
        ensure!(
            v["done_reason"] != "length" && v["choices"][0]["finish_reason"] != "length",
            "Model answer was cut short"
        );
        let content = msg["content"]
            .as_str()
            .context("Missing model response")?
            .to_string();
        let cached = [
            &v["prompt_eval_cached_count"],
            &v["timings"]["cache_n"],
            &v["cache_n"],
            &v["usage"]["prompt_tokens_details"]["cached_tokens"],
        ]
        .iter()
        .find_map(|n| n.as_u64());
        let evaluated = v["prompt_eval_count"]
            .as_u64()
            .or_else(|| v["usage"]["prompt_tokens"].as_u64());
        Ok(Reply {
            content,
            cached,
            evaluated,
            time: started.elapsed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };
    #[test]
    fn loopback_only() {
        for wrong in [
            "localhost:0",
            "http://localhost:1234@other:42",
            "0.0.0.0:5",
            "https://example.com",
            "192.168.1.2:8000",
            "127.0.0.1:80/path",
        ] {
            assert!(local(wrong).is_err(), "{wrong}");
        }
        assert!(local("http://localhost:1234/").is_ok());
    }
    #[test]
    fn probe_protocols() -> Result<()> {
        for (kind, replies) in [
            (
                Kind::Ollama,
                vec![
                    ("/api/version", json!({"version":"1"})),
                    (
                        "/api/tags",
                        json!({"models":[{"name":"other:cloud"},{"name":"demo"}]}),
                    ),
                ],
            ),
            (
                Kind::Studio,
                vec![(
                    "/api/v0/models",
                    json!({"data":[{"id":"demo","loaded_context_length":4096,"max_context_length":16384}]}),
                )],
            ),
            (
                Kind::Llama,
                vec![(
                    "/props",
                    json!({"model_path":"demo","default_generation_settings":{"n_ctx":4096}}),
                )],
            ),
            (
                Kind::Other,
                vec![("/v1/models", json!({"data":[{"id":"demo"}]}))],
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let addr = listener.local_addr()?;
            let job = thread::spawn(move || {
                for (path, v) in replies {
                    let (mut conn, _) = listener.accept().unwrap();
                    let mut lines = BufReader::new(&conn).lines();
                    assert_eq!(
                        lines.next().unwrap().unwrap(),
                        format!("GET {path} HTTP/1.1")
                    );
                    for l in lines {
                        if l.unwrap().is_empty() {
                            break;
                        }
                    }
                    write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{v}",
                        v.to_string().len()
                    )
                    .unwrap();
                }
            });
            let server = probe(kind, &addr.to_string())?;
            job.join().unwrap();
            assert_eq!(server.models.len(), 1);
            assert!(preferred(std::slice::from_ref(&server)).is_none());
            let m = &server.models[0];
            assert_eq!(m.name, "demo");
            if matches!(kind, Kind::Studio | Kind::Llama) {
                assert_eq!(m.window, Some(4096));
            }
        }
        Ok(())
    }
}
