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
    Ok((tmp, paths, root))
}
