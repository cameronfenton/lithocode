use crate::api::Basalt;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub const PRESETS: [usize; 5] = [16, 32, 64, 128, 256];
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Point {
    pub input: usize,
    pub output: usize,
    pub seconds: f64,
    pub first: f64,
    pub tps: usize,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    pub budget: Option<usize>,
    pub model: Option<String>,
    pub capacity: Option<usize>,
    pub url: Option<String>,
    pub points: Option<Vec<Point>>,
    pub date: Option<String>,
    pub asked: Option<bool>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProjectDefaults {
    pub budget: Option<usize>,
    pub mode: Option<String>,
    pub tools: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    pub defaults: Option<ProjectDefaults>,
    pub projects: Option<std::collections::HashMap<String, ProjectDefaults>>,
    /// Optional local directory for session history caches. Defaults to
    /// `<LITHO_HOME>/sessions` when unset.
    pub session_cache: Option<String>,
    /// Optional directory for default image generation output.
    pub image_output_dir: Option<String>,
    /// Optional directory for default video generation output.
    pub video_output_dir: Option<String>,
}
pub fn home() -> PathBuf {
    std::env::var_os("LITHO_HOME")
        .or_else(|| std::env::var_os("BDEV_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let h = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
            let legacy = h.join(".basalt-agent");
            if legacy.exists() {
                legacy
            } else {
                h.join(".lithocode")
            }
        })
}

/// Resolve the directory used for session history caches. When the user has
/// configured `session_cache` in `config.json`, that path is returned (joined
/// with `LITHO_HOME` if relative). Otherwise the default `<LITHO_HOME>/sessions`
/// is used.
pub fn session_cache_dir() -> PathBuf {
    let configured = load_config()
        .ok()
        .and_then(|c| c.session_cache)
        .filter(|s| !s.trim().is_empty());
    match configured {
        Some(path) => {
            let p = std::path::PathBuf::from(path);
            if p.is_absolute() { p } else { home().join(p) }
        }
        None => home().join("sessions"),
    }
}
pub fn load() -> Result<Settings> {
    let p = home().join("settings.json");
    if !p.exists() {
        return Ok(Settings::default());
    }
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}
pub fn save(s: &Settings) -> Result<()> {
    let h = home();
    fs::create_dir_all(&h)?;
    let path = h.join("settings.json");
    let tmp = h.join(format!("settings.json.{}", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(s)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}
pub fn load_config() -> Result<Config> {
    let p = home().join("config.json");
    if !p.exists() {
        return Ok(Config::default());
    }
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}
pub fn project_defaults(cwd: &Path) -> Result<ProjectDefaults> {
    let cfg = load_config()?;
    let norm = |s: &str| {
        s.trim_start_matches(r"\\?\")
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let key = norm(
        &fs::canonicalize(cwd)
            .unwrap_or_else(|_| cwd.to_path_buf())
            .to_string_lossy(),
    );
    let mut out = cfg.defaults.unwrap_or_default();
    if let Some(projects) = cfg.projects {
        for (p, d) in projects {
            if norm(&p) == key {
                if d.budget.is_some() {
                    out.budget = d.budget
                }
                if d.mode.is_some() {
                    out.mode = d.mode
                }
                if d.tools.is_some() {
                    out.tools = d.tools
                }
            }
        }
    }
    Ok(out)
}
pub fn estimate(points: &[Point], tokens: usize) -> Option<usize> {
    if points.is_empty() {
        return None;
    }
    let mut v = points.to_vec();
    v.sort_by_key(|p| p.input);
    let i = v.iter().position(|p| p.input >= tokens);
    if i == Some(0) || i.is_none() {
        return Some(v[i.unwrap_or(v.len() - 1)].tps);
    }
    let i = i.unwrap();
    let a = &v[i - 1];
    let b = &v[i];
    if b.input == a.input {
        return Some(a.tps);
    }
    Some(
        (a.tps as f64
            + (b.tps as f64 - a.tps as f64) * (tokens - a.input) as f64
                / (b.input - a.input) as f64)
            .round() as usize,
    )
}
pub fn measured(api: &Basalt, s: &Settings) -> Vec<Point> {
    if s.url.as_deref() == Some(&api.url)
        && s.model.as_deref() == Some(&api.model)
        && s.capacity == Some(api.capacity)
    {
        s.points.clone().unwrap_or_default()
    } else {
        vec![]
    }
}
fn prompt(rows: usize, tag: usize) -> Value {
    let mut text = format!("Trial {tag}\n");
    for i in 0..rows {
        text.push_str(&format!(
            "register('route_{i}', '{}', {})\n",
            (i * 953) % 65521,
            i % 71
        ));
    }
    text.push_str("Review this event registry and implement a production TypeScript scheduler with expiration, cancellation, concurrency limits and unit tests. Explain tradeoffs. Write at least 800 words.");
    json!({"messages":[{"role":"user","content":text}]})
}
pub fn calibrate(
    api: &Basalt,
    cancel: &AtomicBool,
    mut log: impl FnMut(&str),
) -> Result<Vec<Point>> {
    let mut points = vec![];
    log(&format!("Warming up {} …", api.model));
    let mut warm = prompt(0, 0);
    warm["max_tokens"] = json!(64);
    warm["temperature"] = json!(0);
    api.stream(&warm, cancel, |_| {}, |_, _| {})?;
    for k in std::iter::once(0).chain(PRESETS.into_iter().filter(|k| k * 1024 <= api.capacity)) {
        let target = k.saturating_mul(1024).saturating_sub(4096);
        let mut n = target / 20;
        if n > 0 {
            for _ in 0..3 {
                let count = api.count_with_cancel(&prompt(n, k), cancel)?;
                if count.abs_diff(target) < 256 {
                    break;
                }
                n = n
                    .saturating_mul(target)
                    .checked_div(count)
                    .unwrap_or(n)
                    .min(32768);
            }
        }
        let mut q = prompt(n, k + 1);
        q["max_tokens"] = json!(512);
        q["temperature"] = json!(0);
        let t = api.stream(&q, cancel, |_| {}, |_, _| {})?;
        if t.output < 80 || t.decode_ms == 0.0 {
            anyhow::bail!("Calibration response too short. Prior measurements preserved.")
        }
        let p = Point {
            input: t.input,
            output: t.output,
            seconds: t.ms / 1000.,
            first: t.first_ms / 1000.,
            tps: (((t.output - 1) as f64 * 1000.) / t.decode_ms).round() as usize,
        };
        log(&format!(
            "{} input · {} output · {:.2}s first · ~{} tok/s",
            p.input, p.output, p.first, p.tps
        ));
        points.push(p)
    }
    let mut s = load().context("loading settings")?;
    s.url = Some(api.url.clone());
    s.model = Some(api.model.clone());
    s.capacity = Some(api.capacity);
    s.asked = Some(true);
    s.points = Some(points.clone());
    s.date = Some(chrono::Utc::now().to_rfc3339());
    save(&s)?;
    Ok(points)
}
