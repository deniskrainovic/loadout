//! An opt-in, throwaway workspace. It exercises the real scanner and journal.
use agent_workspace::Locations;
use anyhow::Result;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

pub(crate) fn create() -> Result<(TempDir, Locations, PathBuf)> {
    let tmp = tempfile::Builder::new().prefix("loadout-demo-").tempdir()?;
    let paths = Locations::for_home(tmp.path());
    let root = paths.home.join("Projects/orbit");
    fs::create_dir_all(root.join(".git"))?;
    let write = |path: &str, text: &str| -> Result<()> {
        let p = paths.home.join(path);
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, text)?;
        Ok(())
    };
    let skill = |dir: &str, name: &str, description: &str, meta: &str, body: &str| {
        write(
            &format!("{dir}/{name}/SKILL.md"),
            &format!("---\nname: {name}\ndescription: {description}\n{meta}---\n\n# {name}\n\n{body}\n"),
        )
    };
    for (name, description, meta, body) in [
        (
            "accessibility-audit",
            "Review interface changes for keyboard navigation, focus order, and screen reader support.",
            "allowed-tools: Read, Grep, Glob\n",
            "Inspect the changed components and their tests.\n\n1. Trace the keyboard path through each control.\n2. Check labels and focus after dismissing dialogs.\n3. Report issues with file and line numbers.",
        ),
        (
            "deploy-preview",
            "Build and publish a private preview of the current branch.",
            "disable-model-invocation: true\nargument-hint: '[branch]'\n",
            "Ask before publishing. Report the resulting preview URL.",
        ),
        (
            "project-context",
            "Keep project conventions in mind while writing new components.",
            "user-invocable: false\n",
            "Read the conventions for this repository before proposing a component.",
        ),
        (
            "release-notes",
            "Draft release notes from the changes since the last tag.",
            "",
            "Group changes by the part of the product that changed.",
        ),
        (
            "visual-review",
            "Compare the current interface with the design reference.",
            "context: fork\nagent: Explore\n",
            "Check layout, typography, and interaction states.",
        ),
    ] {
        skill("Projects/orbit/.claude/skills", name, description, meta, body)?;
    }
    for (name, description) in [
        ("api-contracts", "Check API responses against the shared schema."),
        ("changelog", "Summarize merged pull requests for this milestone."),
        ("database-migrate", "Apply a reviewed migration to the staging database."),
        ("test-suite", "Run the relevant checks for a package or integration."),
        ("triage", "Turn a failing test into a minimal reproduction."),
    ] {
        skill(
            "Projects/orbit/.agents/skills",
            name,
            description,
            "",
            "Document the result and list any remaining issues.",
        )?;
    }
    write(
        "Projects/orbit/.agents/skills/database-migrate/agents/openai.yaml",
        "policy:\n  allow_implicit_invocation: false\n",
    )?;
    for (name, description) in [
        ("brainstorm", "Explore ideas and outline their tradeoffs before writing code."),
        ("code-review", "Review changes for correctness and maintainability."),
        ("docs", "Update documentation to match the current implementation."),
        ("explain", "Explain how a part of the codebase works."),
        ("refactor", "Simplify a module without changing its external behavior."),
        ("summarize", "Summarize a long document into a brief outline."),
    ] {
        skill(".agents/skills", name, description, "", "Start by reading the relevant files.")?;
    }
    #[cfg(unix)]
    {
        fs::create_dir_all(paths.claude.join("skills"))?;
        std::os::unix::fs::symlink(
            "../../.agents/skills/code-review",
            paths.claude.join("skills/code-review"),
        )?;
    }
    skill(
        ".claude/skills",
        "debug",
        "Investigate a reproducible issue and isolate the cause.",
        "",
        "Reduce the failure to the smallest case.",
    )?;
    skill(
        ".claude/skills",
        "retired-check",
        "Legacy release checklist.",
        "",
        "This workflow has been retired.",
    )?;
    skill(
        "Projects/orbit/web/.claude/skills",
        "browser-tests",
        "Check interactions inside the web package.",
        "",
        "Run the package test suite.",
    )?;
    write(
        "Projects/orbit/CLAUDE.md",
        "# Orbit\n\nUse the shared components in ui/ and run the test suite after changing an interface.",
    )?;
    write("Projects/orbit/AGENTS.md", "# Development\n\nKeep changes focused and explain any API changes.")?;
    write(
        "Projects/orbit/.claude/rules/components.md",
        "---\npaths: [\"ui/**/*.tsx\"]\n---\nCheck all interactive states and keyboard navigation.",
    )?;
    write(
        "Projects/orbit/.claude/commands/ship.md",
        "---\ndisable-model-invocation: true\n---\nPrepare the release checklist.",
    )?;
    write(
        "Projects/orbit/.claude/agents/reviewer.md",
        "---\nname: reviewer\ndescription: Review a change for regressions and missing tests.\ntools: Read, Grep\n---\nExplain each issue and its impact.",
    )?;
    write(
        "Projects/orbit/.claude/output-styles/concise.md",
        "---\nname: Concise\ndescription: Short, direct progress reports.\n---\nLead with the result.",
    )?;
    write(
        ".claude/settings.json",
        r#"{
  "model": "sonnet",
  "permissions": { "deny": ["Read(./.env)"] },
  "skillOverrides": { "retired-check": "off" }
}"#,
    )?;
    write(
        "Projects/orbit/.claude/settings.json",
        r#"{
  "model": "opus",
  "permissions": { "allow": ["Bash(cargo test *)", "Read"] },
  "hooks": {
    "PostToolUse": [{ "matcher": "Edit|Write", "hooks": [{ "type": "command", "command": "cargo fmt" }] }]
  }
}"#,
    )?;
    write("Projects/orbit/.claude/settings.local.json", "{ \"effortLevel\": \"high\" }")?;
    write(
        "Projects/orbit/.mcp.json",
        r#"{"mcpServers":{"design":{"type":"http","url":"https://design.example.test/mcp"}}}"#,
    )?;
    write(
        ".codex/config.toml",
        &format!(
            "model = 'gpt-5.4'\nmodel_reasoning_effort = 'high'\n\n[projects.'{}']\ntrust_level = 'trusted'\n\n[plugins.'toolkit@local']\nenabled = true\n",
            root.display()
        ),
    )?;
    write(
        "Projects/orbit/.codex/config.toml",
        "approval_policy = 'on-request'\nsandbox_mode = 'workspace-write'\n\n[mcp_servers.docs]\nurl = 'https://docs.example.test/mcp'\n",
    )?;
    write(
        "Projects/orbit/.codex/rules/default.rules",
        "prefix_rule(pattern=[\"git\", \"status\"], decision=\"allow\")",
    )?;
    write(
        "Projects/orbit/.codex/agents/qa.toml",
        "name = 'qa'\ndescription = 'Test the patch and report failures.'\ndeveloper_instructions = 'Use the existing test runner.'\n",
    )?;
    skill(
        ".codex/plugins/cache/local/toolkit/1.0/skills",
        "capture",
        "Capture an image of the current window.",
        "",
        "Ask which window to capture.",
    )?;
    sessions(&paths)?;
    Ok((tmp, paths, root))
}

// The demo goes through the real session parsers, including a shared skill,
// a read without an invocation, and skills with no local history.
fn sessions(paths: &Locations) -> Result<()> {
    use chrono::{Days, Local};
    use serde_json::json;
    use std::io::Write;
    let now = Local::now();
    for dir in [paths.claude.join("projects/orbit"), paths.codex.join("sessions")] {
        fs::create_dir_all(dir)?;
    }
    let mut claude = fs::File::create(paths.claude.join("projects/orbit/example.jsonl"))?;
    let mut codex = fs::File::create(paths.codex.join("sessions/example.jsonl"))?;
    // Each digit gives the number of uses on one calendar day, oldest first.
    for (name, source, other, counts) in [
        ("accessibility-audit", "claude", false, "0012003 0020100 0101012 3010321"),
        ("api-contracts", "agents", false, "0301020 0021032 1100211 2101401"),
        ("changelog", "agents", false, "0000001 0000002 0000001 0000001"),
        ("deploy-preview", "claude", false, "0000010 0000000 0000100 0000000"),
        ("project-context", "claude", false, "1302304 2101302 0322001 3012142"),
        ("release-notes", "claude", false, "0000001 0000000 0000000 0000010"),
        ("test-suite", "agents", false, "0000000 0010400 1400320 1042343"),
        ("triage", "read", false, "0000000 0010000 0100000 0001000"),
        ("visual-review", "claude", false, "2001100 0031000 0010300 0202012"),
        ("debug", "claude", true, "0012000 0003001 0000100 0002100"),
        ("debug", "claude", false, "0010002 0002001 0101032 3120110"),
        ("docs", "agents", true, "1200000 0000010 3000000 0000011"),
        ("explain", "agents", false, "0000300 0200101 0000000 0030001"),
        ("explain", "agents", true, "0010041 0001000 0010000 1000322"),
        ("summarize", "read", true, "0001000 0000000 0002000 0000000"),
        ("refactor", "agents", true, "0000000 2000000 0000101 0004003"),
        ("refactor", "agents", false, "0000010 0000010 0000101 0004001"),
        ("code-review", "shared", false, "0102000 1100000 0130100 2010212"),
        ("code-review", "shared", true, "1021020 2013100 1120100 1023012"),
    ] {
        let cwd = paths.home.join(if other { "Projects/comet" } else { "Projects/orbit" });
        let personal =
            matches!(name, "code-review" | "debug" | "docs" | "explain" | "refactor" | "summarize");
        let root = if personal { &paths.home } else { &cwd };
        let history = demo_history(name, other, counts);
        for (day, count) in history.iter().enumerate() {
            for n in 0..*count {
                let key = format!("{name}-{other}-{day}-{n}");
                let session = format!("demo-{other}-{day}");
                let date = now.date_naive() - Days::new((history.len() - 1 - day) as u64);
                let at = date
                    .and_hms_opt(
                        (9 + n * 2 + usize::from(other)) as u32,
                        ((17 * day + n * 11) % 60) as u32,
                        0,
                    )
                    .unwrap()
                    .and_local_timezone(Local)
                    .earliest()
                    .unwrap_or(now)
                    .min(now)
                    .to_rfc3339();
                let shared = source == "shared" && cfg!(unix) && (day + n + usize::from(other)) % 2 == 0;
                if source == "claude" || shared {
                    let dir = root.join(".claude/skills").join(name);
                    let auto = name == "project-context" || (name != "deploy-preview" && (day + n) % 3 != 0);
                    if auto {
                        writeln!(
                            claude,
                            "{}",
                            json!({"timestamp":at,"sessionId":session,"cwd":cwd,"type":"assistant",
                            "message":{"content":[{"type":"tool_use","id":key,"name":"Skill","input":{"skill":name}}]}})
                        )?;
                    } else {
                        writeln!(
                            claude,
                            "{}",
                            json!({"timestamp":at,"sessionId":session,"cwd":cwd,"type":"user",
                            "uuid":key,"message":{"content":format!("<command-name>/{name}</command-name>")}})
                        )?;
                    }
                    writeln!(
                        claude,
                        "{}",
                        json!({"timestamp":at,"sessionId":session,"cwd":cwd,"type":"user",
                        "isMeta":true,"uuid":format!("body-{key}"),"sourceToolUseID":auto.then_some(&key),"parentUuid":key,
                        "message":{"content":format!("Base directory for this skill: {}\nDemo",dir.display())}})
                    )?;
                } else {
                    let path = root.join(".agents/skills").join(name).join("SKILL.md");
                    writeln!(codex, "{}", json!({"type":"session_meta","payload":{"id":session,"cwd":cwd}}))?;
                    writeln!(
                        codex,
                        "{}",
                        json!({"type":"turn_context","payload":{"turn_id":key,"cwd":cwd}})
                    )?;
                    if source == "read" {
                        writeln!(
                            codex,
                            "{}",
                            json!({"type":"response_item","timestamp":at,"payload":{
                            "type":"function_call","call_id":key,"name":"exec_command","arguments":{"cmd":format!("cat '{}'", path.display())}}})
                        )?;
                        writeln!(
                            codex,
                            "{}",
                            json!({"type":"response_item","timestamp":at,"payload":{
                            "type":"function_call_output","call_id":key,"output":"Process exited with code 0\nDemo"}})
                        )?;
                    } else {
                        let body = format!(
                            "<skill>\n<name>{name}</name>\n<path>{}</path>\nDemo\n</skill>",
                            path.display()
                        );
                        writeln!(
                            codex,
                            "{}",
                            json!({"type":"response_item","timestamp":at,"payload":{
                            "type":"message","role":"user","content":[{"type":"input_text","text":body}]}})
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

// Keep the most recent 28 days explicit. Each earlier digit describes one
// week's activity, oldest first, spread over different days of the week.
fn demo_history(name: &str, other: bool, recent: &str) -> Vec<usize> {
    let weeks = match (name, other) {
        ("accessibility-audit", _) => "001023 107250 2041 308305",
        ("api-contracts", _) => "000000 000000 0234 120358",
        ("changelog", _) => "110111 111011 2111 112111",
        ("deploy-preview", _) => "000001 000010 0000 010000",
        ("project-context", _) => "309582 670748 5760 976518",
        ("test-suite", _) => "000212 409185 0925 795507",
        ("triage", _) => "000000 010000 0000 010002",
        ("visual-review", _) => "100203 001234 0530 033701",
        ("debug", false) => "100002 304100 2030 502902",
        ("debug", true) => "030050 005040 0300 610000",
        ("docs", _) => "002032 000001 0010 201202",
        ("code-review", false) => "005100 023340 0412 005504",
        ("code-review", true) => "317039 024781 3408 103628",
        _ => "",
    };
    let mut history = Vec::new();
    for (week, count) in weeks.bytes().filter(u8::is_ascii_digit).enumerate() {
        let mut daily = [0; 7];
        for n in 0..(count - b'0') as usize {
            daily[(week * 3 + n * 2 + usize::from(other)) % 7] += 1;
        }
        history.extend(daily);
    }
    history.extend(recent.bytes().filter(u8::is_ascii_digit).map(|d| (d - b'0') as usize));
    history
}
