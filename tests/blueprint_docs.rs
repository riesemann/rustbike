//! The Home Assistant blueprint exists twice on purpose: as a **file**, which is what an import reads, and
//! inside `docs/home-assistant.md`, which is where a rider looking for an example actually looks. Two copies of
//! anything drift — so this is the thing that keeps them the same text.
//!
//! It also checks the one mistake a blueprint can make that Home Assistant reports badly: an `!input` that the
//! blueprint never declares (a dropdown that is not there), or an input nothing uses (a field the rider fills in
//! for nothing).

use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn blueprint() -> String {
    std::fs::read_to_string(repo().join("blueprints/automation/rustbike/dynamo.yaml"))
        .expect("the diligence blueprint is part of the repository")
}

/// The blueprint as the documentation shows it: the first fenced `yaml` block that starts with `blueprint:`.
fn documented(path: &str) -> String {
    let text =
        std::fs::read_to_string(repo().join(path)).expect("the page is part of the repository");
    let start = text
        .find("```yaml\nblueprint:")
        .unwrap_or_else(|| panic!("{path} shows no blueprint: is the example gone?"));
    let after = &text[start + "```yaml\n".len()..];
    let end = after.find("\n```").expect("the fence is closed");
    after[..end].to_string()
}

/// The same document, word for word: an example that disagrees with the file is worse than no example.
#[test]
fn the_documented_blueprint_is_the_file() {
    let file = blueprint();
    let shown = documented("docs/home-assistant.md");
    assert_eq!(
        shown.trim_end(),
        file.trim_end(),
        "the blueprint in docs/home-assistant.md is not the file in blueprints/: copy the file's text over"
    );
}

/// Every `!input` is declared, and every declaration is used. Home Assistant fails on the first with a message
/// about a missing input, and silently shows the second as a field that does nothing.
#[test]
fn the_blueprint_declares_exactly_the_inputs_it_uses() {
    let file = blueprint();
    let declared: Vec<&str> = file
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("input:"))
        .skip(1)
        .take_while(|line| line.starts_with("    "))
        .filter_map(|line| {
            let trimmed = line.trim();
            let name = trimmed.strip_suffix(':')?;
            // The input's own keys (`name:`, `description:`, `selector:`) are indented deeper than the name.
            (line.starts_with("    ") && !line.starts_with("      ") && !trimmed.contains(' '))
                .then_some(name)
        })
        .collect();
    assert!(
        !declared.is_empty(),
        "the blueprint declares no inputs at all"
    );

    let used: Vec<&str> = file
        .match_indices("!input ")
        .map(|(at, needle)| {
            let rest = &file[at + needle.len()..];
            rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("")
        })
        .collect();

    for name in &used {
        assert!(
            declared.contains(name),
            "`!input {name}` is used but never declared; declared: {declared:?}"
        );
    }
    for name in &declared {
        assert!(
            used.contains(name),
            "the input `{name}` is declared but nothing reads it"
        );
    }
}
