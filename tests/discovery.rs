mod common;
use agent_workspace::{Harness::*, Kind::*, Status::*, *};
use common::*;

#[test]
fn claude_invocation_frontmatter_paths_permissions_and_commands() {
    let lab = Lab::new();
    for (name, fields) in [
        ("alpha", ""),
        ("run", "disable-model-invocation: true"),
        ("auto", "user-invocable: false"),
        ("neither", "disable-model-invocation: true\nuser-invocable: false"),
        ("conditional", "paths: [\"src/**\"]"),
        ("blocked", ""),
        ("off", ""),
        ("manual", ""),
    ] {
        lab.skill(&format!(".claude/skills/{name}"), name, fields);
    }
    lab.put(".claude/commands/ci/build.md", "---\nname: ignored\nuser-invocable: false\n---\nBuild things");
    lab.put(
        ".claude/settings.json",
        r#"{"permissions":{"deny":["Skill(blocked *)"]},"skillOverrides":{"manual":"user-invocable-only","off":"off"}}"#,
    );
    let inv = lab.global();
    for (name, access) in [
        ("alpha", Invocation::Both),
        ("run", Invocation::User),
        ("auto", Invocation::Agent),
        ("neither", Invocation::Neither),
        ("blocked", Invocation::User),
        ("off", Invocation::Neither),
        ("manual", Invocation::User),
    ] {
        assert_eq!(item(&inv, Claude, Skill, name).invocation, Some(access));
    }
    assert_eq!(item(&inv, Claude, Skill, "conditional").status, Conditional);
    assert_eq!(item(&inv, Claude, Skill, "off").status, Disabled);
    assert_eq!(item(&inv, Claude, Command, "ci:build").invocation, Some(Invocation::Agent));
}

#[test]
fn claude_settings_and_skill_precedence_run_in_different_directions() {
    let lab = Lab::new();
    let user = lab.skill(".claude/skills/clean", "clean", "");
    let project = lab.skill("repository/.claude/skills/clean", "clean", "");
    let command = lab.put(".claude/commands/clean.md", "Run a clean build");
    lab.put(".claude/settings.json", r#"{"model":"personal","permissions":{"deny":["Skill(clean)"]}}"#);
    lab.put("repository/.claude/settings.json", r#"{"model":"repo"}"#);
    lab.put(
        "repository/app/.claude/settings.json",
        r#"{"model":"shared","permissions":{"deny":["Skill(example)"]}}"#,
    );
    lab.put("repository/app/.claude/settings.local.json", r#"{"model":"startup"}"#);
    let root = lab.put("repository/.claude/settings.local.json", r#"{"model":"local"}"#);
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &user).status, Active);
    assert_eq!(source(&inv, Claude, &user).invocation, Some(Invocation::User));
    assert_eq!(source(&inv, Claude, &project).status, Shadowed);
    assert_eq!(source(&inv, Claude, &command).status, Shadowed);
    let models = inv.items.iter().filter(|i| i.name == "model" && i.status == Active).collect::<Vec<_>>();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].source, root);
    assert_eq!(
        inv.items.iter().filter(|i| i.name.starts_with("permissions.deny") && i.status == Active).count(),
        2
    );
    assert!(!lab.global().items.iter().any(|i| i.scope.project()));
}

#[test]
fn managed_drop_ins_enforce_policy_and_protect_content() {
    let lab = Lab::new();
    lab.put("system/claude-code/managed-settings.json", r#"{"model":"base"}"#);
    lab.put(
        "system/claude-code/managed-settings.d/10-tools.json",
        r#"{"model":"override","strictPluginOnlyCustomization":["skills"]}"#,
    );
    lab.put("system/claude-code/managed-settings.d/.hidden.json", r#"{"model":"hidden"}"#);
    lab.skill("system/claude-code/.claude/skills/online", "online", "");
    lab.skill(".claude/skills/local", "local", "");
    let inv = lab.global();
    assert_eq!(item(&inv, Claude, Skill, "local").status, Disabled);
    assert!(!item(&inv, Claude, Skill, "online").can_delete());
    let top = inv.items.iter().find(|i| i.name == "model" && i.status == Active).unwrap();
    assert_eq!(top.summary, "override");
    assert!(!top.can_delete());
}

#[test]
fn nested_discovery_is_distinct_from_startup_and_qualified_names_survive() {
    let lab = Lab::new();
    lab.skill("repository/.claude/skills/deploy", "deploy", "");
    let nested = lab.skill("repository/app/.claude/skills/deploy", "deploy", "");
    let nested_code = lab.skill("repository/app/.agents/skills/deploy", "deploy", "");
    lab.skill("repository/node_modules/bad/.agents/skills/skip", "skip", "");
    let inv = lab.folder(&lab.root);
    let found = source(&inv, Claude, &nested);
    assert_eq!(found.status, OnDemand);
    assert_eq!(found.name, "app:deploy");
    assert_eq!(source(&inv, Codex, &nested_code).status, Inactive);
    assert!(!inv.items.iter().any(|i| i.name == "skip"));
    assert_eq!(source(&lab.project(), Claude, &nested).status, Active);
}

#[test]
fn codex_skill_locations_duplicates_yaml_name_and_path_selection() {
    let lab = Lab::new();
    let a = lab.skill(".agents/skills/catalog/one", "same", "disable-model-invocation: true");
    let b = lab.skill("repository/.agents/skills/two", "same", "");
    let c = lab.skill("repository/app/.codex/skills/three", "preview", "");
    lab.put(
        "repository/app/.codex/skills/three/agents/openai.yaml",
        "policy:\n  allow_implicit_invocation: false\n",
    );
    lab.skill(".codex/skills/legacy", "legacy", "");
    lab.skill(".codex/skills/.system/builtin", "builtin", "");
    lab.skill(".agents/skills/.hidden/no", "no", "");
    lab.put(
        ".codex/config.toml",
        &format!(
            "[[skills.config]]\nname='same'\nenabled=false\n[[skills.config]]\npath='{}'\nenabled=true\n",
            a.display()
        ),
    );
    let inv = lab.project();
    assert_eq!(source(&inv, Codex, &a).invocation, Some(Invocation::Both));
    assert_eq!(source(&inv, Codex, &a).status, Active);
    assert_eq!(source(&inv, Codex, &b).status, Disabled);
    assert_eq!(source(&inv, Codex, &c).invocation, Some(Invocation::User));
    assert!(!item(&inv, Codex, Skill, "builtin").can_delete());
    assert!(item(&inv, Codex, Skill, "legacy").can_delete());
    assert!(!inv.items.iter().any(|i| i.name == "no"));
}

#[test]
fn codex_project_trust_config_and_instruction_budget() {
    let lab = Lab::new();
    let cfg = lab.put("repository/.codex/config.toml", "model='middle'\n");
    lab.put("repository/app/.codex/config.toml", "model='nearest'\n");
    let doc1 = lab.put("repository/AGENTS.override.md", "123456");
    let doc2 = lab.put("repository/AGENTS.md", "ignore me");
    let doc3 = lab.put("repository/app/custom.md", "1234567");
    assert_eq!(source(&lab.project(), Codex, &cfg).status, Inactive);
    lab.put(
        ".codex/config.toml",
        &format!(
            "model='global'\n\
             project_doc_max_bytes=10\n\
             project_doc_fallback_filenames=['custom.md']\n\
             [projects.'{}']\n\
             trust_level='trusted'\n",
            lab.root.display()
        ),
    );
    let inv = lab.project();
    assert_eq!(source(&inv, Codex, &doc1).status, Active);
    assert_eq!(source(&inv, Codex, &doc2).status, Shadowed);
    assert_eq!(source(&inv, Codex, &doc3).status, Conditional);
    assert_eq!(
        inv.items.iter().find(|i| i.name == "model" && i.status == Active).unwrap().summary,
        "nearest"
    );
    lab.put(".codex/config.toml", &format!("[projects.'{}']\ntrust_level='untrusted'\n", lab.root.display()));
    assert_eq!(source(&lab.project(), Codex, &doc1).status, Inactive);
}

#[cfg(unix)]
#[test]
fn codex_resolves_linked_skill_namespace_metadata_and_duplicate_order() {
    let lab = Lab::new();
    let target = lab.skill("plugins/catalog/nested/skills/run", "audit", "");
    lab.put("plugins/catalog/.codex-plugin/plugin.json", r#"{"name":"old"}"#);
    lab.put("plugins/catalog/nested/.claude-plugin/plugin.json", r#"{"name":"other"}"#);
    lab.put("plugins/catalog/nested/.codex-plugin/plugin.json", r#"{"name":"checks"}"#);
    let policy = lab.put(
        "plugins/catalog/nested/skills/run/agents/openai.yaml",
        "policy:\n  allow_implicit_invocation: false\n",
    );
    let links = [
        ".codex/skills/first/SKILL.md",
        ".agents/skills/second/SKILL.md",
        "repository/.agents/skills/third/SKILL.md",
    ]
    .map(|s| lab.paths.home.join(s));
    for path in &links {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, path).unwrap();
    }
    let inv = lab.project();
    let primary = source(&inv, Codex, &links[0]);
    assert_eq!(primary.status, Active);
    assert_eq!(primary.name, "checks:audit");
    assert_eq!(primary.display_command().as_deref(), Some("$checks:audit"));
    assert_eq!(primary.invocation, Some(Invocation::User));
    assert!(primary.deletes_link());
    let metadata = primary.metadata.as_ref().unwrap();
    assert_eq!(metadata.source, policy);
    assert!(!metadata.can_delete());
    assert_eq!(source(&inv, Codex, &links[1]).status, Duplicate);
    assert_eq!(source(&inv, Codex, &links[2]).status, Duplicate);

    lab.put(".codex/config.toml", "[[skills.config]]\nname='checks:audit'\nenabled=false\n");
    assert_eq!(source(&lab.project(), Codex, &links[0]).status, Disabled);
}

#[test]
fn instructions_imports_claude_fallback_and_rules() {
    let lab = Lab::new();
    let both = lab.put("repository/AGENTS.md", "Shared");
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &both).status, Active);
    assert_eq!(source(&inv, Codex, &both).status, Active);
    lab.put("repository/CLAUDE.md", "Instructions");
    let rule = lab.put("repository/.claude/rules/ui.md", "---\npaths: [\"app/**\"]\n---\nRun the UI tests");
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &both).status, Inactive);
    assert_eq!(source(&inv, Claude, &rule).status, Conditional);
    lab.put(
        ".claude/settings.json",
        r#"{"pluginConfigs":{"cc-plugin-agents-md@builtin":{"options":{"instructionFiles":"claude-md-and-agents-md"}}}}"#,
    );
    lab.put("repository/app/CLAUDE.md", "@notes.md\n");
    let notes = lab.put("repository/app/notes.md", "More guidance\n@CLAUDE.md");
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &both).status, Active);
    assert_eq!(source(&inv, Claude, &notes).status, Active);
    assert!(!source(&inv, Claude, &notes).can_delete());
}

#[test]
fn settings_mask_secrets_and_avoid_account_and_other_project_data() {
    let lab = Lab::new();
    lab.put(
        ".claude/settings.json",
        r#"{"env":{"CUSTOM":"sensitive-value"},"apiKey":"sensitive-value","model":"small"}"#,
    );
    lab.put(
        ".claude.json",
        r#"{"account":{"id":"sensitive-value"},"mcpServers":{"diagram":{"env":{"PASS":"sensitive-value"},"command":"node","args":["sensitive-value"]}},"projects":{"other":{"mcpServers":{"sensitive-value":{}}}}}"#,
    );
    lab.put(
        ".codex/config.toml",
        "[mcp_servers.maps]\nurl='https://example.test?auth=sensitive-value'\nhttp_headers={X='sensitive-value'}\n",
    );
    let inv = lab.global();
    for row in &inv.items {
        assert!(!row.name.contains("sensitive-value"));
        assert!(!row.preview.contains("sensitive-value"));
        assert!(!row.summary.contains("sensitive-value"));
    }
    assert_eq!(inv.items.iter().filter(|i| i.kind == Server).count(), 2);
    assert_eq!(item(&inv, Claude, Setting, "model").summary, "small");
}

#[test]
fn malformed_files_are_diagnosed_without_hiding_other_items() {
    let lab = Lab::new();
    lab.put(".claude/settings.json", r#"{"bad": ,}"#);
    lab.put(".codex/config.toml", "[bad='oops'");
    lab.put(".agents/skills/invalid/SKILL.md", "Missing frontmatter");
    lab.skill(".agents/skills/good", "good", "");
    let inv = lab.global();
    assert_eq!(inv.warnings.len(), 2);
    assert_eq!(item(&inv, Codex, Skill, "good").status, Active);
    assert_eq!(item(&inv, Codex, Skill, "invalid").status, Invalid);
}

#[test]
fn plugin_caches_do_not_imply_activation() {
    let lab = Lab::new();
    lab.skill(".codex/plugins/cache/team/quality/1.0/skills/check", "check", "");
    lab.skill(".codex/plugins/cache/team/old/1.0/skills/unused", "unused", "");
    lab.put(".codex/config.toml", "[plugins.'quality@team']\nenabled=true\n");
    let inv = lab.global();
    assert_eq!(item(&inv, Codex, Skill, "quality:check").status, Active);
    assert_eq!(item(&inv, Codex, Skill, "old:unused").status, Unknown);
    assert!(!item(&inv, Codex, Skill, "quality:check").can_delete());
}

#[test]
fn claude_skills_directory_plugins_keep_root_name_and_merge_paths() {
    let lab = Lab::new();
    lab.put(
        ".claude/skills/toolkit/.claude-plugin/plugin.json",
        r#"{"name":"toolkit","skills":["./extras"],"hooks":{"PostToolUse":[{"hooks":[{"type":"command","command":"example"}]}]}}"#,
    );
    lab.skill(".claude/skills/toolkit", "toolkit", "");
    lab.skill(".claude/skills/toolkit/skills/send", "send", "");
    lab.skill(".claude/skills/toolkit/extras/check", "check", "");
    lab.put(
        ".claude/skills/toolkit/hooks/hooks.json",
        r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"example"}]}]}}"#,
    );
    lab.put("repository/app/.claude/skills/another/.claude-plugin/plugin.json", r#"{"name":"another"}"#);
    lab.skill("repository/app/.claude/skills/another/skills/edit", "edit", "");
    let inv = lab.project();
    assert_eq!(item(&inv, Claude, Plugin, "toolkit@skills-dir").status, Active);
    assert_eq!(item(&inv, Claude, Skill, "toolkit").status, Active);
    assert!(!inv.items.iter().any(|i| i.name == "toolkit:toolkit"));
    assert_eq!(item(&inv, Claude, Skill, "toolkit:check").status, Active);
    assert_eq!(item(&inv, Claude, Skill, "toolkit:send").plugin_id.as_deref(), Some("toolkit@skills-dir"));
    assert_eq!(item(&inv, Claude, Skill, "another:edit").status, Conditional);
    assert_eq!(inv.items.iter().filter(|i| i.kind == Hook).count(), 2);
    lab.put("system/claude-code/managed-settings.json", r#"{"strictPluginOnlyCustomization":["agents"]}"#);
    assert_eq!(item(&lab.project(), Claude, Skill, "toolkit:send").status, Disabled);
}

#[test]
fn claude_managed_mcp_excludes_personal_and_project_but_keeps_managed() {
    let lab = Lab::new();
    lab.put("system/claude-code/managed-mcp.json", r#"{"mcpServers":{"enterprise":{"command":"local"}}}"#);
    lab.put(
        "system/claude-code/managed-settings.json",
        r#"{"managedMcpServers":{"team":{"command":"local"}}}"#,
    );
    lab.put(".claude.json", r#"{"mcpServers":{"personal":{"command":"local"}}}"#);
    lab.put("repository/app/.mcp.json", r#"{"mcpServers":{"project":{"command":"local"}}}"#);
    let inv = lab.project();
    for name in ["enterprise", "team"] {
        assert_eq!(item(&inv, Claude, Server, name).status, Active);
        assert!(!item(&inv, Claude, Server, name).can_delete());
    }
    for name in ["personal", "project"] {
        assert_eq!(item(&inv, Claude, Server, name).status, Disabled);
    }
}

#[test]
fn malformed_permissions_do_not_hide_other_sources_or_override_managed_rules() {
    let lab = Lab::new();
    lab.put("system/claude-code/managed-settings.json", r#"{"allowManagedPermissionRulesOnly":true}"#);
    lab.put(".claude/settings.json", r#"{"permissions":false,"model":"test"}"#);
    lab.skill(".claude/skills/review", "review", "");
    assert_eq!(item(&lab.global(), Claude, Setting, "model").summary, "test");
    lab.put(".claude/settings.json", r#"{"permissions":{"deny":["Skill(review)"]}}"#);
    assert_eq!(item(&lab.global(), Claude, Skill, "review").invocation, Some(Invocation::Both));
    assert_eq!(item(&lab.global(), Claude, Setting, "permissions.deny[0]").status, Disabled);
    lab.put(
        "system/claude-code/managed-settings.json",
        r#"{"allowManagedPermissionRulesOnly":true,"permissions":{"deny":["Skill(skill:review)"]}}"#,
    );
    assert_eq!(item(&lab.global(), Claude, Skill, "review").invocation, Some(Invocation::User));
}

#[test]
fn availability_links_point_back_to_the_controlling_setting() {
    let lab = Lab::new();
    lab.skill(".agents/skills/preview", "preview", "");
    lab.skill(".claude/skills/review", "review", "");
    lab.put(".codex/config.toml", "[[skills.config]]\nname='preview'\nenabled=false\n");
    lab.put(".claude/settings.json", r#"{"skillOverrides":{"review":"off"}}"#);
    let inv = lab.global();
    for (name, key) in [("preview", "skills.config[0]"), ("review", "skillOverrides.review")] {
        let i = inv.items.iter().position(|it| it.kind == Skill && it.name == name).unwrap();
        assert_eq!(inv.items[i].status, Disabled);
        assert!(inv.related(i).any(|(_, other)| other.kind == Setting && other.name == key));
    }
}

#[cfg(unix)]
#[test]
fn claude_never_follows_arbitrary_links_inside_a_skills_assets() {
    let lab = Lab::new();
    let skill = lab.skill(".claude/skills/inspect", "inspect", "");
    std::os::unix::fs::symlink("gone", skill.parent().unwrap().join("unrelated")).unwrap();
    let inv = lab.global();
    assert_eq!(item(&inv, Claude, Skill, "inspect").status, Active);
    assert!(inv.warnings.is_empty());
}

#[test]
fn claude_embedded_hooks_are_scoped_to_their_parent() {
    let lab = Lab::new();
    let skill = lab.skill(
        ".claude/skills/check",
        "check",
        "hooks:
  PostToolUse:
    - matcher: Write
      hooks:
        - type: command
          command: echo",
    );
    let inv = lab.global();
    let hook = item(&inv, Claude, Hook, "PostToolUse");
    assert_eq!(hook.status, Conditional);
    assert_eq!(hook.source, skill);
    assert!(!hook.can_delete());
    let idx = inv.items.iter().position(|i| i.kind == Hook).unwrap();
    assert!(inv.related(idx).any(|(_, i)| i.kind == Skill && i.name == "check"));
    lab.put(".claude/settings.json", r#"{"skillOverrides":{"check":"off"}}"#);
    assert_eq!(item(&lab.global(), Claude, Hook, "PostToolUse").status, Disabled);
}
