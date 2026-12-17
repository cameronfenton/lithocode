//! Prompt files are opt-in. Nothing in a newly opened checkout runs automatically.
use anyhow::{Context, Result, ensure};
use std::{fs, io::Read, path::Path};

pub fn instructions(path: &Path) -> Result<String> {
    let file = fs::File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    ensure!(
        file.metadata()?.is_file(),
        "Expected a regular Markdown file"
    );
    let mut text = String::new();
    file.take(65537).read_to_string(&mut text)?;
    ensure!(
        text.len() <= 65536 && !text.trim().is_empty() && !text.contains('\0'),
        "Expected 1 to 65536 bytes of UTF-8 text"
    );
    Ok(text)
}

fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn load(root: &Path, name: &str) -> Result<String> {
    ensure!(
        valid(name),
        "Use a skill name containing letters, numbers, hyphens or underscores"
    );
    let file = root
        .join(name)
        .join("SKILL.md")
        .canonicalize()
        .with_context(|| format!("Missing skill {name}"))?;
    ensure!(
        file.starts_with(root.canonicalize()?),
        "Skill escapes the skills directory"
    );
    instructions(&file)
}
pub fn apply(name: &str, task: &str) -> Result<String> {
    let template = load(&crate::calibrate::home().join("skills"), name)?;
    Ok(format!(
        "Use the following user-selected skill for this turn.\n\n{template}\n\nTask:\n{task}"
    ))
}
pub fn list() -> Result<String> {
    let root = crate::calibrate::home().join("skills");
    let mut names = vec![];
    if root.is_dir() {
        for entry in fs::read_dir(&root)?.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if valid(&name) && entry.path().join("SKILL.md").is_file() {
                names.push(name)
            }
        }
    }
    names.sort();
    Ok(if names.is_empty() {
        format!("Add <name>/SKILL.md under {}", root.display())
    } else {
        names.join("\n")
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limit_skill_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("audit")).unwrap();
        fs::write(root.join("audit/SKILL.md"), "Inspect tests").unwrap();
        assert_eq!(load(root, "audit").unwrap(), "Inspect tests");
        for bad in ["", "../audit", "C:/temp", "a.b"] {
            assert!(load(root, bad).is_err());
        }
    }
    #[test]
    fn reject_oversized_and_binary_instructions() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("guide");
        for s in ["x".repeat(65537), "x\0y".into(), String::new()] {
            fs::write(&p, s).unwrap();
            assert!(instructions(&p).is_err());
        }
    }
}
