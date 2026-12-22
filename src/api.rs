use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
    time::Instant,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        #[serde(default)]
        is_error: bool,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: Value,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Health {
    pub loaded: bool,
    #[serde(default)]
    pub images: Option<bool>,
    pub model: String,
    pub max_context: usize,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_config: Option<Value>,
}
#[derive(Clone, Debug, Default)]
pub struct StreamResult {
    pub blocks: Vec<Block>,
    pub input: usize,
    pub cached: usize,
    pub output: usize,
    pub reason: String,
    pub ms: f64,
    pub first_ms: f64,
    pub decode_ms: f64,
}
pub struct Basalt {
    pub model: String,
    pub capacity: usize,
    pub images: Option<bool>,
    pub url: String,
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}
impl Basalt {
    pub fn new() -> Result<Self> {
        let addr = std::env::var("LITHO_URL")
            .ok()
            .or_else(|| std::env::var("BDEV_URL").ok())
            .unwrap_or_else(|| "http://127.0.0.1:8080".into());
        Self::at(&addr)
    }
    pub fn at(addr: &str) -> Result<Self> {
        let u = reqwest::Url::parse(addr)?;
        if u.scheme() != "http"
            || !matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            || !u.username().is_empty()
            || u.password().is_some()
        {
            bail!("Use a local HTTP loopback address for LITHO_URL.");
        }
        let url = u.origin().ascii_serialization();
        Ok(Self {
            model: String::new(),
            capacity: 0,
            images: None,
            url,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?,
            client: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(300))
                .build()?,
        })
    }
    // Keep synchronous callers while allowing cancellation during headers and body reads.
    fn wait<T>(&self, cancel: &AtomicBool, work: impl Future<Output = Result<T>>) -> Result<T> {
        self.runtime.block_on(async {
            let mut work = std::pin::pin!(work);
            loop {
                if cancel.load(Ordering::Acquire) {
                    bail!("Cancelled")
                }
                if let Ok(result) =
                    tokio::time::timeout(Duration::from_millis(25), work.as_mut()).await
                {
                    if cancel.load(Ordering::Acquire) {
                        bail!("Cancelled")
                    }
                    return result;
                }
            }
        })
    }
    async fn send(&self, path: &str, body: Option<Value>) -> Result<reqwest::Response> {
        let mut b = self
            .client
            .request(
                if body.is_some() {
                    reqwest::Method::POST
                } else {
                    reqwest::Method::GET
                },
                format!("{}{}", self.url, path),
            )
            .header("anthropic-version", "2023-06-01")
            .header("x-api-key", "local");
        if let Some(v) = body {
            b = b.json(&v);
        }
        if path == "/health" {
            b = b.timeout(Duration::from_secs(10));
        }
        let r = b.send().await.with_context(|| {
            format!("Cannot reach {}. Check Basalt or run qwen-start.", self.url)
        })?;
        if !r.status().is_success() {
            let status = r.status();
            let s = r.text().await.unwrap_or_default();
            bail!(
                "Basalt HTTP {} {}",
                status,
                s.chars().take(500).collect::<String>()
            );
        }
        Ok(r)
    }
    /// List model ids exposed by the local Basalt server.
    pub fn models(&self) -> Result<Vec<String>> {
        let v: Value = self.wait(&AtomicBool::new(false), async {
            Ok(self.send("/models", None).await?.json().await?)
        })?;
        let mut out = Vec::new();
        if let Some(data) = v.get("data").and_then(Value::as_array) {
            for item in data {
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    out.push(id.to_string());
                }
            }
        }
        if out.is_empty() {
            bail!("No models reported by Basalt");
        }
        Ok(out)
    }
    pub fn connect(&mut self) -> Result<Health> {
        self.connect_with_cancel(&AtomicBool::new(false))
    }
    pub fn connect_with_cancel(&mut self, cancel: &AtomicBool) -> Result<Health> {
        let h: Health = self.wait(cancel, async {
            Ok(self.send("/health", None).await?.json().await?)
        })?;
        if !h.loaded || h.max_context == 0 || h.model.is_empty() {
            bail!("Basalt is still loading. Check /health and retry.")
        }
        self.model = h.model.clone();
        self.capacity = h.max_context;
        self.images = h.images;
        Ok(h)
    }
    /// Poll `/health` with exponential backoff (200ms -> 3.2s, max 5 attempts)
    /// until the model reports loaded, so callers can start a turn safely.
    pub fn wait_ready(&mut self, cancel: &AtomicBool) -> Result<()> {
        let mut delay = Duration::from_millis(200);
        for attempt in 1..=5 {
            if cancel.load(Ordering::Acquire) {
                bail!("Cancelled")
            }
            let health: Result<Health> = self.wait(cancel, async {
                Ok(self.send("/health", None).await?.json().await?)
            });
            match health {
                Ok(h) if h.loaded && h.max_context > 0 && !h.model.is_empty() => {
                    self.model = h.model.clone();
                    self.capacity = h.max_context;
                    self.images = h.images;
                    return Ok(());
                }
                _ if attempt == 5 => {
                    bail!("Basalt is still loading after 5 attempts. Check /health and retry.")
                }
                _ => {}
            }
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_millis(3200));
        }
        unreachable!("loop returns or bails")
    }
    /// Trigger a model load by sending a minimal chat request, then wait for
    /// Basalt to report loaded. Used when the requested model is not yet loaded
    /// (e.g. after a swap with max-loaded-models=1).
    pub fn warmup(&mut self, cancel: &AtomicBool) -> Result<()> {
        if self.model.trim().is_empty() {
            return Ok(());
        }
        let body = json!({
            "model": self.model,
            "messages": [{"role": "user", "content": "hi"}],
            "max_tokens": 1
        });
        let _ = self.wait(cancel, async {
            let r = self.send("/v1/chat/completions", Some(body)).await?;
            let _ = r.json::<Value>().await;
            Ok(())
        });
        Ok(())
    }
    pub fn connect_or_load(&mut self) -> Result<Health> {
        let cancel = AtomicBool::new(false);
        if let Ok(h) = self.connect_with_cancel(&cancel)
            && h.loaded && h.max_context > 0 && !h.model.is_empty() {
            return Ok(h);
        }
        let _ = self.warmup(&cancel);
        self.wait_ready(&cancel)?;
        self.connect_with_cancel(&cancel)
    }
    pub fn count(&self, r: &Value) -> Result<usize> {
        self.count_with_cancel(r, &AtomicBool::new(false))
    }
    pub fn count_with_cancel(&self, r: &Value, cancel: &AtomicBool) -> Result<usize> {
        let mut v = r.clone();
        v["model"] = json!(self.model);
        let x: Value = self.wait(cancel, async {
            Ok(self
                .send("/v1/messages/count_tokens", Some(v))
                .await?
                .json()
                .await?)
        })?;
        let n = x["input_tokens"]
            .as_u64()
            .ok_or_else(|| anyhow!("Invalid token count"))? as usize;
        Ok(n)
    }
    pub fn stream(
        &self,
        r: &Value,
        cancel: &AtomicBool,
        mut write: impl FnMut(&str),
        mut tool: impl FnMut(&str, &str),
    ) -> Result<StreamResult> {
        let start = Instant::now();
        let mut v = r.clone();
        v["model"] = json!(self.model);
        v["stream"] = json!(true);
        self.wait(cancel, async {
            let mut resp = self.send("/v1/messages", Some(v)).await?;
            let mut out = StreamResult::default();
            let mut blocks: Vec<Option<Block>> = vec![];
            let mut partial = std::collections::HashMap::<usize, String>::new();
            let mut first = None;
            let mut done = false;
            // Keep incomplete UTF-8 sequences across arbitrary HTTP chunk boundaries.
            let mut pending = Vec::<u8>::new();
            let mut total = 0usize;
            'stream: loop {
                let chunk = resp.chunk().await?;
                if let Some(bytes) = &chunk {
                    total += bytes.len();
                    if total > 64 * 1024 * 1024 {
                        bail!("Model stream exceeds 64 MiB")
                    }
                    pending.extend_from_slice(bytes);
                } else if pending.is_empty() {
                    break;
                } else {
                    pending.push(b'\n')
                }
                let mut consumed = 0;
                while let Some(end) = pending[consumed..].iter().position(|&b| b == b'\n') {
                    if cancel.load(Ordering::Relaxed) {
                        bail!("Cancelled")
                    }
                    let line = std::str::from_utf8(&pending[consumed..consumed + end])?;
                    consumed += end + 1;
                    let Some(raw) = line.strip_prefix("data:") else {
                        continue;
                    };
                    let raw = raw.trim();
                    if raw.is_empty() || raw == "[DONE]" {
                        continue;
                    }
                    let e: Value = serde_json::from_str(raw)?;
                    let typ = e["type"].as_str().unwrap_or("");
                    match typ {
                        "error" => bail!(
                            "{}",
                            e["error"]["message"].as_str().unwrap_or("stream error")
                        ),
                        "message_start" => {
                            let u = &e["message"]["usage"];
                            out.cached =
                                u["cache_read_input_tokens"].as_u64().unwrap_or(0) as usize;
                            out.input =
                                u["input_tokens"].as_u64().unwrap_or(0) as usize + out.cached
                        }
                        "content_block_start" => {
                            let i = e["index"].as_u64().unwrap_or(0) as usize;
                            if i > 4096 {
                                bail!("Invalid block index")
                            }
                            while blocks.len() <= i {
                                blocks.push(None)
                            }
                            let b = &e["content_block"];
                            if b["type"] == "text" || b["type"] == "thinking" {
                                let s = b["text"].as_str().or(b["thinking"].as_str()).unwrap_or("");
                                blocks[i] = Some(Block::Text { text: s.into() });
                                if !s.is_empty() {
                                    write(s)
                                }
                            } else if b["type"] == "tool_use" {
                                let name = b["name"].as_str().unwrap_or("").to_owned();
                                blocks[i] = Some(Block::ToolUse {
                                    id: b["id"].as_str().unwrap_or("").into(),
                                    name: name.clone(),
                                    input: b.get("input").cloned().unwrap_or_else(|| json!({})),
                                });
                                tool(&name, "");
                            }
                        }
                        "content_block_delta" => {
                            let i = e["index"].as_u64().unwrap_or(0) as usize;
                            let d = &e["delta"];
                            let s = d["text"]
                                .as_str()
                                .or(d["thinking"].as_str())
                                .or(d["partial_json"].as_str())
                                .unwrap_or("");
                            if !s.is_empty() && first.is_none() {
                                first = Some(Instant::now())
                            }
                            if let Some(t) = d["text"].as_str().or(d["thinking"].as_str())
                                && let Some(Some(Block::Text { text })) = blocks.get_mut(i)
                            {
                                text.push_str(t);
                                write(t)
                            }
                            if let Some(p) = d["partial_json"].as_str() {
                                let x = partial.entry(i).or_default();
                                x.push_str(p);
                                if let Some(Some(Block::ToolUse { name, .. })) = blocks.get(i) {
                                    tool(name, x)
                                }
                            }
                        }
                        "message_delta" => {
                            out.output = e["usage"]["output_tokens"]
                                .as_u64()
                                .unwrap_or(out.output as u64)
                                as usize;
                            out.reason = e["delta"]["stop_reason"]
                                .as_str()
                                .unwrap_or(&out.reason)
                                .into()
                        }
                        "message_stop" => {
                            done = true;
                            break 'stream;
                        }
                        _ => {}
                    }
                }
                pending.drain(..consumed);
                if pending.len() > 4 * 1024 * 1024 {
                    bail!("Oversized model event")
                }
            }
            if !done {
                bail!("Stream interrupted. No partial tool call was applied.")
            }
            for (i, s) in partial {
                if let Some(Some(Block::ToolUse { input, .. })) = blocks.get_mut(i) {
                    *input = serde_json::from_str(&s)?
                }
            }
            let end = Instant::now();
            out.ms = end.duration_since(start).as_secs_f64() * 1000.;
            out.first_ms = first
                .map(|x| x.duration_since(start).as_secs_f64() * 1000.)
                .unwrap_or(out.ms);
            out.decode_ms = first
                .map(|x| end.duration_since(x).as_secs_f64() * 1000.)
                .unwrap_or(0.);
            out.blocks = blocks.into_iter().flatten().collect();
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::Ordering;

    /// Serve `responses` (one JSON body per request) on a loopback port and
    /// return the bound address.
    fn serve(responses: Vec<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for body in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let len = body.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {len}\r\nconnection: close\r\n\r\n{body}"
                );
                let _ = stream.flush();
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn wait_ready_returns_immediately_when_loaded() {
        let addr = serve(vec![
            r#"{"loaded":true,"model":"m","max_context":4096}"#.to_string(),
        ]);
        let mut api = Basalt::at(&addr).unwrap();
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        api.wait_ready(&cancel).unwrap();
        assert_eq!(api.model, "m");
        assert_eq!(api.capacity, 4096);
        // One successful poll must not sleep through any backoff delay.
        assert!(start.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn wait_ready_backs_off_then_succeeds() {
        let addr = serve(vec![
            r#"{"loaded":false,"model":"","max_context":0}"#.to_string(),
            r#"{"loaded":true,"model":"m","max_context":2048}"#.to_string(),
        ]);
        let mut api = Basalt::at(&addr).unwrap();
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        api.wait_ready(&cancel).unwrap();
        assert_eq!(api.model, "m");
        // The first attempt fails, so the 200ms backoff must be observed.
        assert!(start.elapsed() >= Duration::from_millis(200));
    }

    #[test]
    fn wait_ready_bails_after_five_attempts() {
        let addr = serve(vec![
            r#"{"loaded":false,"model":"","max_context":0}"#
                .to_string();
            5
        ]);
        let mut api = Basalt::at(&addr).unwrap();
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        let err = api.wait_ready(&cancel).unwrap_err().to_string();
        assert!(err.contains("still loading"));
        // Backoff 200+400+800+1600ms between the five attempts.
        assert!(start.elapsed() >= Duration::from_millis(3000));
    }

    #[test]
    fn wait_ready_stops_when_cancelled() {
        let addr = serve(vec![
            r#"{"loaded":false,"model":"","max_context":0}"#.to_string(),
        ]);
        let mut api = Basalt::at(&addr).unwrap();
        let cancel = AtomicBool::new(false);
        cancel.store(true, Ordering::Release);
        let err = api.wait_ready(&cancel).unwrap_err().to_string();
        assert!(err.contains("Cancelled"));
    }
}
