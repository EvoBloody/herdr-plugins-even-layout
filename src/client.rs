//! One-shot JSON client for the Herdr control socket.
//!
//! The server answers one request per connection and then closes it, so every
//! call opens a fresh connection and reads exactly one matching response.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Client {
    path: PathBuf,
    counter: u64,
}

impl Client {
    pub fn new(path: PathBuf) -> Self {
        Self { path, counter: 0 }
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.counter += 1;
        let id = format!("even-layout-{}", self.counter);
        let request = json!({"id": id, "method": method, "params": params});
        let mut stream = UnixStream::connect(&self.path)
            .with_context(|| format!("cannot connect to {}", self.path.display()))?;
        stream
            .write_all(format!("{request}\n").as_bytes())
            .with_context(|| format!("{method}: cannot send request"))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .with_context(|| format!("{method}: cannot set socket timeout"))?;
        let reader = BufReader::new(stream);
        for line in reader.lines() {
            let line = line.with_context(|| {
                format!("{method}: no response within the timeout, or socket closed")
            })?;
            let response: Value = serde_json::from_str(&line)
                .with_context(|| format!("{method}: malformed response"))?;
            if response.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                continue; // A response or event for another request; keep reading.
            }
            if let Some(error) = response.get("error") {
                let code = error["code"].as_str().unwrap_or("unknown");
                let message = error["message"].as_str().unwrap_or("");
                bail!("{method} failed: {code}: {message}");
            }
            return Ok(response.get("result").cloned().unwrap_or(Value::Null));
        }
        bail!("{method} failed: socket closed without response")
    }
}

/// Default socket path when the plugin runs outside a Herdr-injected context.
pub fn default_socket_path() -> Result<PathBuf> {
    let home = std::env::var("HOME").context("HOME is not set and no socket path given")?;
    Ok(Path::new(&home).join(".config/herdr/herdr.sock"))
}
