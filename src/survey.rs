//! Local clarification never gives the question generator workspace tools.
use crate::api::{Basalt, Block};
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::sync::atomic::AtomicBool;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Question {
    pub question: String,
    pub choices: Vec<String>,
}

fn parse(raw: &str) -> Result<Vec<Question>> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("```json")
        .and_then(|r| r.strip_suffix("```"))
        .unwrap_or(raw);
    let questions: Vec<Question> = serde_json::from_str(raw)?;
    ensure!(
        (1..=4).contains(&questions.len()),
        "Expected one to four questions"
    );
    for q in &questions {
        ensure!(
            (2..=5).contains(&q.choices.len()),
            "Expected two to five choices"
        );
        for s in std::iter::once(&q.question).chain(&q.choices) {
            ensure!(
                !s.trim().is_empty()
                    && s.len() <= 240
                    && crate::tools::clean(s) == *s
                    && !s.chars().any(char::is_control),
                "Invalid question or choice"
            );
        }
    }
    Ok(questions)
}
pub(crate) fn generate(api: &Basalt, task: &str, cancel: &AtomicBool) -> Result<Vec<Question>> {
    ensure!(
        !task.trim().is_empty() && task.len() <= 4000,
        "Usage: /survey TASK (up to 4000 bytes)"
    );
    let req = json!({
        "system":"Clarify the user's task before planning. Ask one to four short questions about preferences or missing requirements. Offer two to five concise alternatives for each. Do not ask for secrets, suggest commands or take action. Return only a JSON array of objects with question (string) and choices (array of strings).",
        "messages":[{"role":"user","content":task}],
        "thinking":{"type":"disabled"},"max_tokens":1024
    });
    let result = api.stream(&req, cancel, |_| {}, |_, _| {})?;
    ensure!(
        result.reason == "end_turn",
        "Question generation did not finish"
    );
    let mut answer = String::new();
    for block in result.blocks {
        let Block::Text { text } = block else {
            anyhow::bail!("Unexpected action in survey")
        };
        answer.push_str(&text);
    }
    parse(&answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_local_questions_and_rejects_controls() {
        let raw = r#"[{"question":"Which UI?","choices":["CLI","VS Code"]}]"#;
        assert_eq!(parse(raw).unwrap()[0].choices.len(), 2);
        assert!(parse(&raw.replace("CLI", "\\u001b[2J")).is_err());
        assert!(parse("[]").is_err());
        assert!(parse(&raw.replace("CLI", "")).is_err());
        assert!(parse(&raw.replace("CLI", &"q".repeat(241))).is_err());
    }
}
