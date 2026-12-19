use anyhow::{Result, ensure};
use clap::Parser;
use lithocode::{
    agent::Agent,
    api::Basalt,
    calibrate::*,
    terminal,
    tools::{Workspace, clean},
};
use serde_json::json;
use std::{
    io::{self, IsTerminal, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Local coding agent. Start without arguments for chat. For official CLI handoff see litho cloud --help.
#[derive(Parser)]
#[command(name = "litho", version, disable_version_flag = true)]
struct Options {
    /// Report local diagnostics as JSON without contacting a provider
    #[arg(long, exclusive = true)]
    doctor: bool,
    #[arg(short='v',long,action=clap::ArgAction::Version)]
    version: Option<bool>,
    /// Run a single task, optionally appending piped input
    #[arg(short = 'p', long)]
    print: Option<String>,
    /// Working context in K (16, 32, 64 or 128)
    #[arg(long)]
    context: Option<usize>,
    #[arg(long,value_parser=["fast","low","high"])]
    mode: Option<String>,
    /// ask and auto require interactive chat. Shell commands are unsandboxed.
    #[arg(long,value_parser=["none","read","ask","auto"])]
    tools: Option<String>,
    /// Alias for --tools auto: approve edits and shell commands
    #[arg(long,conflicts_with_all=["tools","plan"])]
    yolo: bool,
    /// Alias for --tools read with planning mode
    #[arg(long, conflicts_with = "tools")]
    plan: bool,
    /// Load a trusted text instruction file for this run
    #[arg(long)]
    instructions: Option<std::path::PathBuf>,
    /// Skip automatic AGENTS.md or CLAUDE.md loading for this run
    #[arg(long, conflicts_with = "instructions")]
    no_instructions: bool,
    /// Apply a named user skill to one task
    #[arg(long)]
    skill: Option<String>,
    /// List installed user skills without connecting to a model
    #[arg(long)]
    list_skills: bool,
    /// Emit machine-readable results
    #[arg(long)]
    json: bool,
    /// Write only the final answer to this path
    #[arg(long)]
    output_last_message: Option<std::path::PathBuf>,
    /// Do not read or write the interactive session file
    #[arg(long)]
    ephemeral: bool,
    /// Measure local model speed across context sizes
    #[arg(long)]
    bench: bool,
    /// Display server and calibration information
    #[arg(long)]
    status: bool,
    /// Continue the most recent saved workspace session
    #[arg(short = 'c', long = "continue", conflicts_with = "resume")]
    continue_session: bool,
    /// Resume a saved workspace session, optionally by name
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    resume: Option<String>,
    #[arg(long)]
    save_default: bool,
    #[arg(long, default_value_t = 4096)]
    max_tokens: usize,
    /// Attach a local image to a one-shot request (repeat up to four times)
    #[arg(short = 'i', long = "image")]
    images: Vec<std::path::PathBuf>,
    /// Stream newline-delimited events followed by a result
    #[arg(long,conflicts_with_all=["json","bench","status","save_default"])]
    jsonl: bool,
    /// Bound model calls per turn
    #[arg(long, default_value_t = 64)]
    max_steps: usize,
    /// Stop after the first model response instead of looping on tool calls
    #[arg(long)]
    single_step: bool,
    /// Disable automatic memory reclamation
    #[arg(long)]
    no_auto_reclaim: bool,
    /// Run ready tasks from the project task list without the interactive TUI
    #[arg(long)]
    autopilot: bool,
    /// Read task lines from this file for autopilot runs
    #[arg(long)]
    task_file: Option<std::path::PathBuf>,
    /// Print the current project task list and exit
    #[arg(long)]
    tasks: bool,
    /// Verification command for autopilot task runs
    #[arg(long)]
    verify: Option<String>,
    /// Disable colored terminal output
    #[arg(long)]
    no_color: bool,
    prompt: Vec<String>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "mcp") {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let signal = cancel.clone();
        let _ =
            ctrlc::set_handler(move || signal.store(true, std::sync::atomic::Ordering::Relaxed));
        match lithocode::mcp::run(&args[2..], &cancel) {
            Ok(output) => println!("{}", clean(&output)),
            Err(error) => {
                eprintln!("{}", clean(&format!("{error:#}")));
                std::process::exit(1);
            }
        }
        return;
    }
    if args.get(1).is_some_and(|a| a == "cloud") {
        if matches!(args.get(2).map(String::as_str), Some("--help" | "-h")) {
            println!(
                "litho cloud <codex|claude> [--login|--status|--doctor|--ask] [--use-api-key]\nRuns the installed official CLI with its own account, provider settings and permissions. Use --doctor for a redacted JSON status check. Pipe your prompt to --ask. Omit actions to open its interactive terminal.\nClaude sign-in is the default. Only pass --use-api-key with claude to allow ANTHROPIC_API_KEY billing for this invocation."
            );
            return;
        }
        if let Err(e) = lithocode::cloud::run(args.into_iter().skip(2).collect()) {
            eprintln!("{}", clean(&format!("{e:#}")));
            std::process::exit(1);
        }
        return;
    }
    let machine_jsonl = args.iter().any(|a| a == "--jsonl");
    let machine_json = args.iter().any(|a| a == "--json");
    let parsed = Options::try_parse_from(args);
    let exit_code = if parsed.is_err() { 2 } else { 1 };
    let result = match parsed {
        Ok(opt) if opt.doctor => {
            println!("{}", lithocode::doctor::report());
            return;
        }
        Ok(opt) => run(opt),
        Err(e)
            if matches!(
                e.kind(),
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion
            ) =>
        {
            print!("{e}");
            return;
        }
        Err(e) => Err(anyhow::anyhow!(e.to_string())),
    };
    if let Err(e) = result {
        let message = clean(&format!("{e:#}"));
        if machine_jsonl {
            println!("{}", json!({"type":"error","error":message}));
        } else if machine_json {
            println!("{}", json!({"error":message}));
        } else {
            eprintln!("{message}");
        }
        std::process::exit(exit_code)
    }
}
fn run(opt: Options) -> Result<()> {
    if opt.list_skills {
        println!("{}", clean(&lithocode::prompts::list()?));
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    let cfg = project_defaults(&cwd)?;
    let mut settings = load()?;
    let mut api = Basalt::new()?;
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
    api.connect_with_cancel(&cancel)?;
    let cap: Vec<_> = PRESETS
        .into_iter()
        .filter(|n| n * 1024 <= api.capacity)
        .collect();
    ensure!(!cap.is_empty(), "At least 16K context required");
    let k = opt
        .context
        .or(cfg.budget.filter(|n| cap.contains(n)))
        .or(settings.budget.filter(|n| cap.contains(n)))
        .unwrap_or(64.min(*cap.last().unwrap()));
    ensure!(cap.contains(&k), "Choose a supported context in K {cap:?}");
    if opt.save_default {
        settings.budget = Some(k);
        save(&settings)?;
    }
    if opt.bench {
        let points = calibrate(&api, &cancel, |s| {
            if !opt.json {
                println!("{}", clean(s))
            }
        })?;
        if opt.json {
            println!("{}", json!(points))
        }
        return Ok(());
    }
    if opt.status || opt.save_default {
        let measured = measured(&api, &settings);
        let budgets: Vec<_> = cap
            .iter()
            .map(|n| json!({"k":n,"tps":estimate(&measured,n*1024-4096)}))
            .collect();
        if opt.json {
            println!(
                "{}",
                json!({"model":api.model,"capacity":api.capacity,"selected":k,"budgets":budgets,"calibrated":settings.date.filter(|_|!measured.is_empty())})
            );
        } else {
            println!(
                "{}  {}K server  {}",
                clean(&api.model),
                api.capacity / 1024,
                api.url
            );
            for n in cap {
                println!(
                    "{} {n}K  {}",
                    if n == k { ">" } else { " " },
                    estimate(&measured, n * 1024 - 4096).map_or_else(
                        || "unmeasured".into(),
                        |x| format!("~{x} tok/s near budget")
                    )
                );
            }
            println!(
                "{}",
                if measured.is_empty() {
                    "Run litho --bench for estimates.".into()
                } else {
                    format!("Measured {}", clean(&settings.date.unwrap_or_default()))
                }
            );
        }
        return Ok(());
    }
    let mut prompt = opt
        .print
        .into_iter()
        .chain(opt.prompt)
        .collect::<Vec<_>>()
        .join(" ");
    let interactive = io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && prompt.is_empty()
        && opt.skill.is_none()
        && opt.images.is_empty()
        && opt.output_last_message.is_none()
        && !opt.json
        && !opt.jsonl;
    let mode = opt.mode.or(cfg.mode).unwrap_or_else(|| "low".into());
    let access = if opt.yolo {
        Some("auto".into())
    } else if opt.plan {
        Some("read".into())
    } else {
        opt.tools.or(cfg.tools)
    }
    .unwrap_or_else(|| {
        if interactive {
            "ask".into()
        } else {
            "read".into()
        }
    });
    ensure!(
        matches!(mode.as_str(), "fast" | "low" | "high")
            && matches!(access.as_str(), "none" | "read" | "ask" | "auto"),
        "Invalid mode or access"
    );
    ensure!(
        opt.yolo || interactive || matches!(access.as_str(), "read" | "none"),
        "Approval mode requires an interactive terminal"
    );
    ensure!(
        interactive || (!opt.continue_session && opt.resume.is_none()),
        "--continue and --resume require interactive chat"
    );
    ensure!(
        (1..=65536).contains(&opt.max_tokens),
        "Invalid output limit"
    );
    let mut agent = Agent::new(api, Workspace::new(cwd, access)?, k * 1024, mode);
    ensure!((1..=512).contains(&opt.max_steps), "Choose 1 to 512 steps");
    agent.max_steps = opt.max_steps;
    if opt.single_step {
        agent.max_steps = 1;
    }
    agent.planning = opt.plan;
    agent.auto_reclaim = !opt.no_auto_reclaim;
    if opt.no_color {
        // SAFETY: called before spawning any threads or child processes.
        unsafe { std::env::set_var("NO_COLOR", "1") };
    }
    if opt.tasks {
        for (id, done, text) in lithocode::tasks::entries()? {
            println!("{} [{}] {}", id, if done { "done" } else { "open" }, text);
        }
        return Ok(());
    }
    agent.instructions = if opt.no_instructions {
        None
    } else {
        match opt.instructions.as_deref() {
            Some(path) => Some(lithocode::prompts::instructions(path)?),
            None => lithocode::prompts::default_instructions(agent.workspace.root())?,
        }
    };
    if opt.yolo {
        eprintln!("YOLO enabled. Edits and unsandboxed shell commands are automatically approved.");
        agent.workspace.audit_path = Some(terminal::audit_path(&agent)?);
    }
    if opt.continue_session || opt.resume.is_some() {
        let requested = opt.resume.as_deref().filter(|n| !n.trim().is_empty());
        let should_resume = !opt.continue_session || lithocode::sessions::latest_name()?.is_some();
        if should_resume {
            let (name, count) = lithocode::sessions::resume(&mut agent, requested)?;
            terminal::save_session(&agent)?;
            eprintln!("Resumed session '{name}' ({count} messages).");
        }
    }
    if opt.autopilot {
        let verify = opt.verify.clone().unwrap_or_else(detect_verify_command);
        if let Some(path) = &opt.task_file {
            return run_autopilot_file(&mut agent, opt.max_tokens, &verify, path, &cancel);
        }
        return run_autopilot(&mut agent, opt.max_tokens, &verify, &cancel);
    }
    if interactive {
        return terminal::chat_with_persistence(agent, opt.max_tokens, !opt.ephemeral);
    }
    if !io::stdin().is_terminal() {
        let mut s = String::new();
        io::stdin().read_to_string(&mut s)?;
        if !s.is_empty() {
            if !prompt.is_empty() {
                prompt.push('\n')
            }
            prompt.push_str(&s);
        }
    }
    if let Some(name) = opt.skill {
        prompt = lithocode::prompts::apply(&name, &prompt)?;
    }
    ensure!(opt.images.len() <= 4, "At most four images per prompt");
    let images = opt
        .images
        .iter()
        .map(|p| lithocode::attachments::from_path(p))
        .collect::<Result<Vec<_>>>()?;
    let mut result = agent.turn_with(
        (&prompt, &images.iter().collect::<Vec<_>>()),
        opt.max_tokens,
        &cancel,
        &mut |kind, v| {
            if opt.jsonl {
                println!("{}", json!({"type":kind,"data":v}));
                return;
            }
            if opt.json {
                return;
            }
            match kind {
                "text" => {
                    print!("{}", clean(v["text"].as_str().unwrap_or_default()));
                    let _ = io::stdout().flush();
                }
                "tool" => eprintln!("* {}", clean(v["name"].as_str().unwrap_or_default())),
                "toolResult" => {
                    let name = clean(v["name"].as_str().unwrap_or_default());
                    if v.get("error").is_some() {
                        eprintln!("✖ {name}");
                    } else {
                        eprintln!("✔ {name}");
                    }
                }
                _ => (),
            }
        },
        &mut |_| false,
    )?;
    if let Some(path) = &opt.output_last_message {
        atomic_write(
            path,
            result["answer"].as_str().unwrap_or_default().as_bytes(),
        )?;
    }
    if opt.json || opt.jsonl {
        result["model"] = json!(agent.api.model);
        result["budget"] = json!(agent.budget);
        if opt.jsonl {
            println!("{}", json!({"type":"result","data":result}))
        } else {
            println!("{result}");
        }
    } else {
        println!();
        if result["truncated"] == true {
            eprintln!("Output limit reached.")
        }
    }
    Ok(())
}

fn atomic_write(path: &std::path::Path, contents: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(contents)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

fn run_autopilot(
    agent: &mut lithocode::agent::Agent,
    max: usize,
    verify: &str,
    cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    use lithocode::tasks;
    let mut done_titles: Vec<String> = Vec::new();
    loop {
        let Some((id, text)) = tasks::next_ready()? else {
            println!("Autopilot: no ready tasks.");
            break;
        };
        println!("Autopilot: task {id}: {text}");
        let prompt = if done_titles.is_empty() {
            text.clone()
        } else {
            let handoff = done_titles
                .iter()
                .rev()
                .take(8)
                .map(|t| format!("- {t}"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("Completed tasks so far:\n{handoff}\n\nNow do this task: {text}")
        };
        let mut attempt = 0;
        let mut outcome: anyhow::Result<()> = Err(anyhow::anyhow!("not started"));
        let mut feedback = String::new();
        while attempt < 3 && !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            attempt += 1;
            agent.clear();
            let turn_prompt = if feedback.is_empty() {
                prompt.clone()
            } else {
                format!(
                    "{prompt}\n\nPrevious attempt failed verification:\n{feedback}\nFix the failure and retry."
                )
            };
            feedback.clear();
            if let Err(e) = agent.api.wait_ready(cancel) {
                println!("{}", lithocode::tools::clean(&e.to_string()));
                break;
            }
            outcome = agent
                .turn_with(
                    (&turn_prompt, &[]),
                    max,
                    cancel,
                    &mut |kind, v| {
                        if kind == "text" {
                            print!(
                                "{}",
                                lithocode::tools::clean(v["text"].as_str().unwrap_or_default())
                            );
                            let _ = std::io::stdout().flush();
                        }
                    },
                    &mut |_| false,
                )
                .map(|_| ());
            if outcome.is_ok()
                && !verify.is_empty()
                && let Err(e) = lithocode::terminal::run_verification(verify)
            {
                outcome = Err(e);
            }
            if outcome.is_ok() {
                break;
            }
            let message = outcome.as_ref().unwrap_err().to_string();
            println!(
                "Attempt {attempt} failed: {}",
                lithocode::tools::clean(&message)
            );
            feedback = message.chars().take(4000).collect();
        }
        match outcome {
            Ok(_) => {
                println!("✓ Task {id} done");
                let _ = tasks::command(&format!("/done {id}"));
                done_titles.push(text);
            }
            Err(e) => {
                println!(
                    "Task {id} failed: {}",
                    lithocode::tools::clean(&e.to_string())
                );
                return Err(e);
            }
        }
    }
    Ok(())
}

fn detect_verify_command() -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    if cwd.join("Cargo.toml").exists() {
        "cargo +stable test --lib".to_owned()
    } else if cwd.join("package.json").exists() {
        "npm test".to_owned()
    } else if cwd.join("pom.xml").exists() {
        "mvn test".to_owned()
    } else if cwd.join("build.gradle").exists() || cwd.join("build.gradle.kts").exists() {
        "gradle test".to_owned()
    } else {
        String::new()
    }
}

fn run_autopilot_file(
    agent: &mut lithocode::agent::Agent,
    max: usize,
    verify: &str,
    path: &std::path::Path,
    cancel: &std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> anyhow::Result<()> {
    use std::io::BufRead;
    let file = std::fs::File::open(path)?;
    let lines: Vec<String> = std::io::BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    let mut done_titles: Vec<String> = Vec::new();
    for text in lines {
        println!("Autopilot: task: {text}");
        let prompt = if done_titles.is_empty() {
            text.clone()
        } else {
            let handoff = done_titles
                .iter()
                .rev()
                .take(8)
                .map(|t| format!("- {t}"))
                .collect::<Vec<_>>()
                .join("\n");
            format!("Completed tasks so far:\n{handoff}\n\nNow do this task: {text}")
        };
        let mut attempt = 0;
        let mut outcome: anyhow::Result<()> = Err(anyhow::anyhow!("not started"));
        let mut feedback = String::new();
        while attempt < 3 && !cancel.load(std::sync::atomic::Ordering::Relaxed) {
            attempt += 1;
            agent.clear();
            let turn_prompt = if feedback.is_empty() {
                prompt.clone()
            } else {
                format!(
                    "{prompt}\n\nPrevious attempt failed verification:\n{feedback}\nFix the failure and retry."
                )
            };
            feedback.clear();
            if let Err(e) = agent.api.wait_ready(cancel) {
                println!("{}", lithocode::tools::clean(&e.to_string()));
                break;
            }
            outcome = agent
                .turn_with(
                    (&turn_prompt, &[]),
                    max,
                    cancel,
                    &mut |kind, v| {
                        if kind == "text" {
                            print!(
                                "{}",
                                lithocode::tools::clean(v["text"].as_str().unwrap_or_default())
                            );
                            let _ = std::io::stdout().flush();
                        }
                    },
                    &mut |_| false,
                )
                .map(|_| ());
            if outcome.is_ok()
                && !verify.is_empty()
                && let Err(e) = lithocode::terminal::run_verification(verify)
            {
                outcome = Err(e);
            }
            if outcome.is_ok() {
                break;
            }
            let message = outcome.as_ref().unwrap_err().to_string();
            println!(
                "Attempt {attempt} failed: {}",
                lithocode::tools::clean(&message)
            );
            feedback = message.chars().take(4000).collect();
        }
        match outcome {
            Ok(_) => {
                println!("✓ Task done");
                done_titles.push(text);
            }
            Err(e) => {
                println!("Task failed: {}", lithocode::tools::clean(&e.to_string()));
                return Err(e);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::*;

    #[test]
    fn parses_consolidated_flags() {
        let opt = Options::try_parse_from([
            "litho",
            "--no-color",
            "--tasks",
            "--task-file",
            "tasks.txt",
            "--no-auto-reclaim",
        ])
        .unwrap();
        assert!(opt.no_color);
        assert!(opt.tasks);
        assert_eq!(opt.task_file.unwrap().to_str().unwrap(), "tasks.txt");
        assert!(opt.no_auto_reclaim);
    }

    #[test]
    fn yolo_and_plan_remain_available() {
        let yolo = Options::try_parse_from(["litho", "--yolo"]).unwrap();
        assert!(yolo.yolo);
        let plan = Options::try_parse_from(["litho", "--plan"]).unwrap();
        assert!(plan.plan);
    }
}
