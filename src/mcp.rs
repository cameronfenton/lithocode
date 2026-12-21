//! Explicit local MCP handoff. No server is discovered from a checkout or started at launch.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const VERSION: &str = "2025-11-25";
const LIMIT: u64 = 1_048_576;
const USAGE: &str = "litho mcp [SERVER [tools|resources|prompts|call TOOL JSON]]";
#[derive(Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Server {
    command: PathBuf,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    read_tools: Vec<String>,
    /// Tools granted for image generation via the `image_gen` workspace tool.
    #[serde(default)]
    pub(crate) image_tools: Vec<String>,
    /// Tools granted for video generation via the `video_gen` workspace tool.
    #[serde(default)]
    pub(crate) video_tools: Vec<String>,
    /// Extra environment variables forwarded to the MCP subprocess.
    #[serde(default)]
    pub(crate) env: BTreeMap<String, String>,
}
pub(crate) fn config() -> Result<BTreeMap<String, Server>> {
    let file = crate::calibrate::home().join("mcp.json");
    ensure!(
        file.is_absolute()
            && !file
                .canonicalize()?
                .starts_with(std::env::current_dir()?.canonicalize()?),
        "Use a trusted settings directory outside the workspace"
    );
    ensure!(
        fs::metadata(&file)?.len() <= 65536,
        "MCP configuration too large"
    );
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}
pub(crate) fn call(
    name: &str,
    server: &Server,
    method: &str,
    params: Value,
    cancel: &AtomicBool,
) -> Result<Value> {
    let exe = server.command.canonicalize()?;
    ensure!(
        server.command.is_absolute()
            && exe.is_file()
            && !exe.starts_with(std::env::current_dir()?.canonicalize()?),
        "Use an absolute server executable outside the workspace"
    );
    let mut cmd = Command::new(exe);
    cmd.args(&server.args)
        .current_dir(crate::calibrate::home())
        .env_clear();
    // Put the server's own directory on PATH so sibling binaries (for example
    // comfy-cli next to comfy-mcp) can be found by the MCP server.
    let mut path_entries: Vec<PathBuf> = Vec::new();
    if let Some(dir) = server.command.parent() {
        path_entries.push(dir.to_path_buf());
    }
    if let Some(value) = std::env::var_os("PATH") {
        path_entries.extend(std::env::split_paths(&value));
    }
    if let Ok(joined) = std::env::join_paths(path_entries) {
        cmd.env("PATH", joined);
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
        "LANG",
        "COMFY_BIN",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    for (key, value) in &server.env {
        cmd.env(key, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (send, recv) = mpsc::sync_channel(1);
    let name = name.to_owned();
    let server = server.clone();
    let method = method.to_owned();
    std::thread::spawn(move || {
        let _ = send.send(session(input, output, &name, &server, &method, params));
    });
    let start = Instant::now();
    let result = loop {
        if cancel.load(Ordering::Relaxed) || start.elapsed() >= Duration::from_secs(120) {
            break Err(anyhow::anyhow!("MCP cancelled or timed out"));
        }
        match recv.recv_timeout(Duration::from_millis(40)) {
            Ok(v) => break v,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break Err(anyhow::anyhow!("MCP worker stopped")),
        }
    };
    #[cfg(unix)]
    unsafe {
        libc::killpg(child.id() as libc::pid_t, libc::SIGKILL);
    }
    #[cfg(windows)]
    if child.try_wait().ok().flatten().is_none() {
        let _ = Command::new("taskkill.exe")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .output();
    }
    let _ = child.kill();
    let _ = child.wait();
    result
}
fn exchange(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    id: u32,
    method: &str,
    params: Value,
) -> Result<Value> {
    writeln!(
        writer,
        "{}",
        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
    )?;
    writer.flush()?;
    for _ in 0..32 {
        let mut bytes = Vec::new();
        reader.take(LIMIT + 1).read_until(b'\n', &mut bytes)?;
        ensure!(
            bytes.len() <= LIMIT as usize && bytes.last() == Some(&b'\n'),
            "MCP disconnected or exceeded the response limit"
        );
        let msg: Value = serde_json::from_slice(&bytes)?;
        ensure!(msg["jsonrpc"] == "2.0", "Invalid MCP response");
        if msg.get("id").is_none() && msg["method"].is_string() {
            continue;
        }
        ensure!(
            msg["id"] == id && msg.get("method").is_none(),
            "Unexpected MCP response"
        );
        ensure!(msg.get("error").is_none(), "MCP rejected {method}");
        return msg.get("result").cloned().context("Missing MCP result");
    }
    bail!("Too many MCP notifications")
}
fn session(
    mut input: impl Write,
    output: impl Read,
    name: &str,
    server: &Server,
    method: &str,
    params: Value,
) -> Result<Value> {
    let mut reader = BufReader::new(output);
    let init = exchange(
        &mut reader,
        &mut input,
        1,
        "initialize",
        json!({"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"lithocode","version":env!("CARGO_PKG_VERSION")}}),
    )?;
    ensure!(
        matches!(
            init["protocolVersion"].as_str(),
            Some(VERSION | "2025-06-18" | "2025-03-26" | "2024-11-05")
        ),
        "Unsupported MCP protocol"
    );
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )?;
    input.flush()?;
    let capability = method.split('/').next().unwrap();
    ensure!(
        init["capabilities"][capability].is_object(),
        "Server does not advertise {capability}"
    );
    let list = if method == "tools/call" {
        "tools/list"
    } else {
        method
    };
    let mut cursor = json!({});
    let mut items = Vec::new();
    let mut total = 0usize;
    for id in 2..=17 {
        ensure!(
            config()?.get(name) == Some(server),
            "MCP access changed during discovery"
        );
        let mut page = exchange(&mut reader, &mut input, id, list, cursor)?;
        total += serde_json::to_vec(&page)?.len();
        ensure!(total <= LIMIT as usize, "MCP catalogue exceeds 1 MiB");
        items.append(
            page[capability]
                .as_array_mut()
                .context("Missing MCP list")?,
        );
        let Some(next) = page.get("nextCursor") else {
            break;
        };
        ensure!(
            id < 17 && next.is_string(),
            "Invalid or excessive MCP pagination"
        );
        cursor = json!({"cursor":next});
    }
    ensure!(
        config()?.get(name) == Some(server),
        "MCP access changed during discovery"
    );
    if method != "tools/call" {
        return Ok(json!({(capability):items}));
    }
    let mut matches = items.iter().filter(|item| item["name"] == params["name"]);
    let entry = matches.next().context("Unknown MCP tool")?;
    let is_image_tool = server
        .image_tools
        .iter()
        .any(|tool| tool == params["name"].as_str().unwrap_or_default());
    ensure!(
        matches.next().is_none(),
        "Tool is ambiguous or lacks a read-only annotation"
    );
    if !is_image_tool {
        ensure!(
            entry["annotations"]["readOnlyHint"] == true
                && entry["annotations"]["destructiveHint"] != true,
            "Tool is ambiguous or lacks a read-only annotation"
        );
    }
    let response = exchange(&mut reader, &mut input, 18, method, params)?;
    ensure!(response["isError"] != true, "MCP tool reported a failure");
    Ok(response)
}
pub(crate) fn arguments(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut rest = line.trim();
    while !rest.is_empty() && fields.len() < 3 {
        let (item, tail) = rest.split_once(' ').unwrap_or((rest, ""));
        fields.push(item.to_owned());
        rest = tail.trim_start();
    }
    if !rest.is_empty() {
        fields.push(rest.to_owned());
    }
    fields
}
pub fn run(args: &[String], cancel: &AtomicBool) -> Result<String> {
    if matches!(args.first().map(String::as_str), Some("-h" | "--help")) {
        return Ok(USAGE.into());
    }
    let mut servers = config().context("Check your user-local mcp.json")?;
    if args.is_empty() {
        return Ok(serde_json::to_string(&servers.keys().collect::<Vec<_>>())?);
    }
    let name = args[0].clone();
    let server = servers.remove(&name).context("Unknown MCP server")?;
    let (method, params) = match &args[1..] {
        [] => ("tools/list", json!({})),
        [op] if op == "tools" => ("tools/list", json!({})),
        [op] if op == "prompts" => ("prompts/list", json!({})),
        [op] if op == "resources" => ("resources/list", json!({})),
        [op, tool, raw] if op == "call" => {
            ensure!(
                server.read_tools.contains(tool),
                "Tool is not granted in readTools"
            );
            ensure!(raw.len() <= 16384, "MCP arguments too large");
            let value: Value = serde_json::from_str(raw)?;
            ensure!(value.is_object(), "Expected a JSON object");
            ("tools/call", json!({"name":tool,"arguments":value}))
        }
        _ => bail!(USAGE),
    };
    let exe = server.command.canonicalize()?;
    ensure!(
        server.command.is_absolute()
            && exe.is_file()
            && !exe.starts_with(std::env::current_dir()?.canonicalize()?),
        "Use an absolute server executable outside the workspace"
    );
    let mut cmd = Command::new(exe);
    cmd.args(&server.args)
        .current_dir(crate::calibrate::home())
        .env_clear();
    // Put the server's own directory on PATH so sibling binaries (for example
    // comfy-cli next to comfy-mcp) can be found by the MCP server.
    let mut path_entries: Vec<PathBuf> = Vec::new();
    if let Some(dir) = server.command.parent() {
        path_entries.push(dir.to_path_buf());
    }
    if let Some(value) = std::env::var_os("PATH") {
        path_entries.extend(std::env::split_paths(&value));
    }
    if let Ok(joined) = std::env::join_paths(path_entries) {
        cmd.env("PATH", joined);
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "SYSTEMROOT",
        "TEMP",
        "TMP",
        "LANG",
        "COMFY_BIN",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    for (key, value) in &server.env {
        cmd.env(key, value);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (send, recv) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = send.send(session(input, output, &name, &server, method, params));
    });
    let start = Instant::now();
    let result = loop {
        if cancel.load(Ordering::Relaxed) || start.elapsed() >= Duration::from_secs(10) {
            break Err(anyhow::anyhow!("MCP cancelled or timed out"));
        }
        match recv.recv_timeout(Duration::from_millis(40)) {
            Ok(v) => break v,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break Err(anyhow::anyhow!("MCP worker stopped")),
        }
    };
    #[cfg(unix)]
    unsafe {
        libc::killpg(child.id() as libc::pid_t, libc::SIGKILL);
    }
    #[cfg(windows)]
    if child.try_wait().ok().flatten().is_none() {
        let _ = Command::new("taskkill.exe")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .output();
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(serde_json::to_string(&result?)?)
}
