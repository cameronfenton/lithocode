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
    let mut agent = crate::agent::Agent::new(api, workspace, budget, mode);
    let cancel = AtomicBool::new(false);
    let stdin = io::stdin();
    let mut stdout = io::BufWriter::new(io::stdout());
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                writeln!(
                    stdout,
                    "{}",
                    json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Invalid JSON"}})
                )?;
                stdout.flush()?;
                continue;
            }
        };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        let response: Result<Value> = match method {
            "initialize" => {
                let h = agent.api.connect()?;
                let presets: Vec<_> = [16, 32, 64, 128]
                    .into_iter()
                    .filter(|n| n * 1024 <= h.max_context)
                    .collect();
                Ok(
                    json!({"model":agent.api.model,"capacity":agent.api.capacity,"budget":agent.budget,"mode":agent.mode,"access":agent.workspace.access,"root":root,"tools":presets }),
                )
            }
            "prompt" => {
                if let Some(p) = params
                    .get("prompt")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                {
                    cancel.store(false, Ordering::SeqCst);
                    let mut emit = |name: &str, payload: Value| {
                        let _ = writeln!(
                            stdout,
                            "{}",
                            json!({"jsonrpc":"2.0","method":name,"params":payload})
                        );
                        let _ = stdout.flush();
                    };
                    let mut approve = |_: &str| false;
                    agent.turn(
                        p,
                        params
                            .get("maxTokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(4096) as usize,
                        &cancel,
                        &mut emit,
                        &mut approve,
                    )
                } else {
                    Err(anyhow!("prompt must be a non-empty string"))
                }
            }
            "cancel" => {
                let was = cancel.swap(true, Ordering::SeqCst);
                Ok(json!({"cancelled":!was}))
            }
            "status" => Ok(
                json!({"busy":false,"used":agent.used,"budget":agent.budget,"mode":agent.mode,"access":agent.workspace.access,"model":agent.api.model,"turns":agent.history.len(),"changes":[]}),
            ),
            "setAccess" => {
                let a = params.get("access").and_then(Value::as_str).unwrap_or("");
                if !["none", "read"].contains(&a) {
                    Err(anyhow!("Unknown or unsupported access level"))
                } else {
                    agent.workspace.access = a.to_owned();
                    Ok(json!({"access":a}))
                }
            }
            "undo" => {
                let mut approve = |_: &str| false;
                Ok(json!({"message":agent.workspace.undo(&mut approve)?}))
            }
            "clear" => {
                agent.clear();
                Ok(json!({"cleared":true}))
            }
            "shutdown" => {
                writeln!(
                    stdout,
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"result":{"ok":true}})
                )?;
                stdout.flush()?;
                return Ok(());
            }
            "" => Err(anyhow!("Not a JSON-RPC 2.0 request")),
            _ => {
                let _ = writeln!(
                    stdout,
                    "{}",
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":format!("Unknown method {method}")}})
                );
                stdout.flush()?;
                continue;
            }
        };
        let packet = match response {
            Ok(value) => json!({"jsonrpc":"2.0","id":id,"result":value}),
            Err(e) => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":e.to_string()}})
            }
        };
        writeln!(stdout, "{packet}")?;
        stdout.flush()?;
    }
    Ok(())
}
