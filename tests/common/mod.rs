//! Scripted fake Herdr server: one response queue per method, one request per
//! connection, mirroring the real server's one-request-per-connection model.

use herdr_even_layout::client::Client;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tempfile::TempDir;

#[derive(Clone)]
pub enum Reply {
    Result(Value),
    Error(String),
}

pub struct FakeHerdr {
    /// Kept alive until drop so the temporary socket directory outlives the server.
    #[expect(dead_code)]
    dir: TempDir,
    path: PathBuf,
    script: Arc<Mutex<HashMap<String, VecDeque<Reply>>>>,
    requests: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl FakeHerdr {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("api.sock");
        let listener = UnixListener::bind(&path).expect("bind fake socket");
        let script = Arc::new(Mutex::new(HashMap::new()));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handle = {
            let script = Arc::clone(&script);
            let requests = Arc::clone(&requests);
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || serve(listener, script, requests, stop))
        };
        Self {
            dir,
            path,
            script,
            requests,
            stop,
            handle: Some(handle),
        }
    }

    pub fn given(&self, method: &str, results: Vec<Value>) {
        let replies: Vec<Reply> = results.into_iter().map(Reply::Result).collect();
        self.script
            .lock()
            .unwrap()
            .entry(method.to_owned())
            .or_default()
            .extend(replies);
    }

    pub fn given_errors(&self, method: &str, messages: Vec<String>) {
        let replies: Vec<Reply> = messages.into_iter().map(Reply::Error).collect();
        self.script
            .lock()
            .unwrap()
            .entry(method.to_owned())
            .or_default()
            .extend(replies);
    }

    pub fn client(&self) -> Client {
        Client::new(self.path.clone())
    }

    pub fn requests(&self) -> Vec<Value> {
        self.requests.lock().unwrap().clone()
    }

    pub fn moves(&self) -> Vec<(String, Value)> {
        self.requests()
            .into_iter()
            .filter(|request| request["method"] == "pane.move")
            .map(|request| {
                (
                    request["params"]["pane_id"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    request["params"]["destination"].clone(),
                )
            })
            .collect()
    }

    pub fn set_ratios(&self) -> Vec<(Vec<bool>, f64)> {
        self.requests()
            .into_iter()
            .filter(|request| request["method"] == "layout.set_split_ratio")
            .map(|request| {
                (
                    request["params"]["path"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|value| value.as_bool().unwrap())
                        .collect(),
                    request["params"]["ratio"].as_f64().unwrap(),
                )
            })
            .collect()
    }
}

impl Drop for FakeHerdr {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so the thread can observe the stop flag.
        let _ = UnixStream::connect(&self.path);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(
    listener: UnixListener,
    script: Arc<Mutex<HashMap<String, VecDeque<Reply>>>>,
    requests: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => handle_connection(stream, &script, &requests),
            Err(_) => return,
        }
    }
}

fn handle_connection(
    stream: UnixStream,
    script: &Mutex<HashMap<String, VecDeque<Reply>>>,
    requests: &Mutex<Vec<Value>>,
) {
    let reader = BufReader::new(match stream.try_clone() {
        Ok(clone) => clone,
        Err(_) => return,
    });
    let Some(Ok(line)) = reader.lines().next() else {
        return;
    };
    let Ok(request) = serde_json::from_str::<Value>(&line) else {
        return;
    };
    requests.lock().unwrap().push(request.clone());
    let id = request["id"].clone();
    let method = request["method"].as_str().unwrap_or_default().to_owned();
    let reply = script
        .lock()
        .unwrap()
        .get_mut(&method)
        .and_then(VecDeque::pop_front);
    let response = match reply {
        Some(Reply::Result(result)) => json!({"id": id, "result": result}),
        Some(Reply::Error(message)) => {
            json!({"id": id, "error": {"code": "api_error", "message": message}})
        }
        None => json!({"id": id, "error": {"code": "unscripted", "message": method}}),
    };
    let Ok(mut stream) = stream.try_clone() else {
        return;
    };
    let payload = format!("{}\n", serde_json::to_string(&response).unwrap());
    let _ = stream.write_all(payload.as_bytes());
}
