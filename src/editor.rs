use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{atomic::AtomicBool, atomic::Ordering},
};

/// Run the JSON-RPC 2.0 editor bridge over stdin/stdout.
pub fn serve() -> Result<()> {
    let mut cwd = env::current_dir()?;
    let mut budget = 64 * 1024usize;
    let mut mode = "low".to_owned();
    let mut access = "read".to_owned();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--cwd" => {
                cwd = PathBuf::from(args.next().ok_or_else(|| anyhow!("--cwd needs a path"))?)
            }
            "--context" => {
                budget = args
                    .next()
                    .ok_or_else(|| anyhow!("--context needs a value"))?
                    .parse::<usize>()?
                    * 1024
            }
            "--mode" => mode = args.next().ok_or_else(|| anyhow!("--mode needs a value"))?,
            "--tools" => {
                access = args
                    .next()
                    .ok_or_else(|| anyhow!("--tools needs a value"))?
            }
            "--help" | "-h" => {
                println!(
                    "lithocode editor bridge · JSON-RPC 2.0 over stdio\n--cwd <project> --context 16|32|64|128 --mode fast|low|high --tools none|read\nMethods: initialize, prompt, cancel, status, setAccess, undo, clear, shutdown"
                );
                return Ok(());
            }
            x => return Err(anyhow!("Unexpected argument {x}")),
        }
    }
    if ![16, 32, 64, 128].contains(&(budget / 1024)) {
        return Err(anyhow!("Choose a supported context in K: 16, 32, 64, 128"));
    }
    if !["fast", "low", "high"].contains(&mode.as_str()) {
        return Err(anyhow!("Invalid mode"));
    }
    if !["none", "read"].contains(&access.as_str()) {
        return Err(anyhow!("Editor tools must be none or read"));
    }
    let cfg = crate::calibrate::project_defaults(&cwd)?;
    if !env::args().any(|x| x == "--mode") {
        mode = cfg.mode.unwrap_or(mode)
    }
    if !env::args().any(|x| x == "--tools") {
        access = cfg.tools.unwrap_or(access)
    }
    anyhow::ensure!(
        matches!(access.as_str(), "read" | "none")
            && matches!(mode.as_str(), "low" | "fast" | "high"),
        "Unsupported editor configuration"
    );
    let mut api = crate::api::Basalt::new()?;
    api.connect()?;
    if !env::args().any(|x| x == "--context") {
        budget = cfg
            .budget
            .unwrap_or(64)
            .saturating_mul(1024)
            .min(api.capacity)
    }
    anyhow::ensure!(
        budget <= api.capacity && [16, 32, 64, 128].contains(&(budget / 1024)),
        "Unsupported context"
    );
    let root = cwd.display().to_string();
    let workspace = crate::tools::Workspace::new(cwd, access)?;

    use std::sync::{Arc, Mutex};
    let agent = Arc::new(Mutex::new(crate::agent::Agent::new(
        api, workspace, budget, mode,
    )));
    let busy = Arc::new(AtomicBool::new(false));
    let cancel = Arc::new(AtomicBool::new(false));
    let mut worker: Option<std::thread::JoinHandle<()>> = None;
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            error(Value::Null, -32700, "Invalid JSON");
            continue;
        };
        let id = msg["id"].clone();
        let Some(method) = msg["method"].as_str().filter(|_| msg["jsonrpc"] == "2.0") else {
            error(id, -32600, "Invalid request");
            continue;
        };
        let params = &msg["params"];
        let running = busy.load(Ordering::SeqCst);
        if method == "cancel" {
            if running {
                cancel.store(true, Ordering::SeqCst)
            }
            reply(id, json!({"cancelled":running}));
            continue;
        }
        if method == "shutdown" {
            cancel.store(true, Ordering::SeqCst);
            reply(id, json!({"ok":true}));
            return Ok(());
        }
        if running {
            if method == "status" {
                reply(id, json!({"busy":true}))
            } else {
                error(id, -32001, "A turn is already running")
            }
            continue;
        }
        if let Some(t) = worker.take() {
            t.join().map_err(|_| anyhow!("Turn worker failed"))?;
        }
        if method == "prompt" {
            let Some(prompt) = params["prompt"]
                .as_str()
                .filter(|v| !v.trim().is_empty())
                .map(str::to_owned)
            else {
                error(id, -32602, "Expected a prompt");
                continue;
            };
            let max = params["maxTokens"].as_u64().unwrap_or(4096) as usize;
            let (agent, busy, cancel) = (agent.clone(), busy.clone(), cancel.clone());
            cancel.store(false, Ordering::SeqCst);
            busy.store(true, Ordering::SeqCst);
            worker = Some(std::thread::spawn(move || {
                let result = agent.lock().unwrap().turn(
                    &prompt,
                    max,
                    &cancel,
                    &mut |name, payload| {
                        send(json!({"jsonrpc":"2.0","method":name,"params":payload}))
                    },
                    &mut |_| false,
                );
                busy.store(false, Ordering::SeqCst);
                match result {
                    Ok(v) => reply(id, v),
                    Err(e) => error(id, -32603, &e.to_string()),
                }
            }));
            continue;
        }
        let mut a = agent.lock().map_err(|_| anyhow!("Turn worker failed"))?;
        match method {
            "initialize" => reply(
                id,
                json!({"model":a.api.model,"capacity":a.api.capacity,"budget":a.budget,"mode":a.mode,"access":a.workspace.access,"root":root,"tools":crate::calibrate::PRESETS.into_iter().filter(|n|n*1024<=a.api.capacity).collect::<Vec<_>>()}),
            ),
            "status" => reply(
                id,
                json!({"busy":false,"used":a.used,"budget":a.budget,"mode":a.mode,"access":a.workspace.access,"model":a.api.model,"turns":a.history.len(),"changes":[]}),
            ),
            "setAccess" => match params["access"].as_str() {
                Some(next @ ("read" | "none")) => {
                    a.workspace.access = next.to_owned();
                    reply(id, json!({"access":next}))
                }
                _ => error(id, -32602, "Editor tools must be none or read"),
            },
            "undo" => reply(id, json!({"message":a.workspace.undo(&mut |_|false)?})),
            "clear" => {
                a.clear();
                reply(id, json!({"cleared":true}))
            }
            _ => error(id, -32601, "Unknown method"),
        }
    }
    if let Some(t) = worker {
        t.join().map_err(|_| anyhow!("Turn worker failed"))?;
    }
    Ok(())
}
fn send(packet: Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{packet}");
    let _ = out.flush();
}
fn reply(id: Value, result: Value) {
    if !id.is_null() {
        send(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}
fn error(id: Value, code: i32, message: &str) {
    send(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}))
}
