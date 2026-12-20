use super::config::overlay;
use super::skills::first_line;
use super::*;
use Harness::Claude;

fn layer(scope: Scope, note: &'static str) -> Layer {
    Layer::new(Claude, scope, note)
}

// Claude only shares personal overrides across an owned checkout. Check
// the entries themselves so that a link cannot substitute its target's owner.
#[cfg(unix)]
fn can_share_local_settings(root: &Path, home: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let uid = rustix::process::getuid().as_raw();
    root != home
        && [root.to_owned(), root.join(".git"), root.join(".claude")].iter().all(|path| {
            match fs::symlink_metadata(path) {
                Ok(meta) => meta.uid() == uid,
                Err(e) => e.kind() == io::ErrorKind::NotFound && path == &root.join(".claude"),
            }
        })
}

#[cfg(not(unix))]
fn can_share_local_settings(_root: &Path, _home: &Path) -> bool {
    false
}

/// Only accept a linked checkout with a matching gitdir back-reference.
pub(super) fn main_checkout(root: &Path) -> Option<PathBuf> {
    let git = root.join(".git");
    if !git.is_file() {
        return None;
    }
    let pointer = read(&git).ok()?;
    let admin = root.join(pointer.trim().strip_prefix("gitdir: ")?).canonicalize().ok()?;
    let back = read(&admin.join("gitdir")).ok()?;
    if admin.join(back.trim()).canonicalize().ok()? != git {
        return None;
    }
    let common = admin.join(read(&admin.join("commondir")).ok()?.trim()).canonicalize().ok()?;
    if common.file_name()? != ".git" || !admin.starts_with(common.join("worktrees")) {
        return None;
    }
    common.parent().map(Path::to_owned)
}

impl Scanner<'_> {
    pub(super) fn scan_claude(&mut self) {
        let home = &self.paths.claude;
        let policy = &self.paths.claude_managed;
        let folder = self.result.folder.clone();
        let root = self.result.git_root.clone().or_else(|| folder.clone());
        let main = root.as_deref().and_then(main_checkout).filter(|path| self.paths.in_bounds(path));
        let user = layer(Scope::User, "Personal settings apply across Claude Code projects.").ranked(10);
        self.claude_user = self.config(&home.join("settings.json"), user);
        self.claude = self.claude_user.clone();
        self.config(
            &home.join("keybindings.json"),
            layer(Scope::User, "Custom key bindings for Claude Code."),
        );
        if let (Some(dir), Some(root)) = (&folder, &root)
            && dir.join(".claude") != *home
        {
            let shared = layer(
                Scope::Workspace,
                "Shared settings in the launch directory override personal defaults.",
            )
            .ranked(20);
            let config = self.config(&dir.join(".claude/settings.json"), shared);
            overlay(&mut self.claude, &config, Claude);
            let local = layer(
                Scope::Local,
                "Personal overrides for this project. Repository-root local settings win over launch-directory values.",
            ).ranked(30);
            let local_path = dir.join(".claude/settings.local.json");
            let config = self.config(&local_path, local);
            self.result.claude_local = Some(local_path);
            overlay(&mut self.claude, &config, Claude);
            let local_root = main.as_ref().unwrap_or(root);
            if local_root != dir {
                let path = local_root.join(".claude/settings.local.json");
                if can_share_local_settings(local_root, &self.paths.home) {
                    let config = self.config(&path, local.ranked(31));
                    self.result.claude_local = Some(path);
                    overlay(&mut self.claude, &config, Claude);
                } else if path.is_file() {
                    self.config(
                        &path,
                        layer(
                            Scope::Parent,
                            "Claude keeps local settings at launch when the repository root is home, \
                             ownership checks fail or the platform requires it.",
                        )
                        .with(Status::Inactive),
                    );
                }
            }
            for parent in directory_chain(dir, root).iter().filter(|p| *p != dir) {
                let cfg = parent.join(".claude/settings.json");
                if cfg.is_file() {
                    self.config(
                        &cfg,
                        layer(
                            Scope::Parent,
                            "Shared Claude settings only load from the launch directory. \
                             Open this folder to use this file.",
                        )
                        .with(Status::Inactive),
                    );
                }
            }
        }
        let managed =
            layer(Scope::Managed, "Organization policy takes priority over personal and project settings.")
                .ranked(100);
        self.claude_policy = self.config(&policy.join("managed-settings.json"), managed);
        let drop_ins = policy.join("managed-settings.d");
        if self.location(managed, &drop_ins) {
            for (i, p) in children(&drop_ins)
                .iter()
                .filter(|p| p.extension().is_some_and(|ext| ext == "json") && !fname(p).starts_with('.'))
                .enumerate()
            {
                let next = self.config(p, managed.ranked(101 + i as i32));
                overlay(&mut self.claude_policy, &next, Claude);
            }
        }
        overlay(&mut self.claude, &self.claude_policy, Claude);
        if self.claude_policy.get("allowManagedPermissionRulesOnly") == Some(&Value::Bool(true)) {
            // A malformed lower-priority value must never cause an indexing
            // panic or make non-managed rules look effective.
            if !self.claude["permissions"].is_object() {
                self.claude["permissions"] = json!({});
            }
            for key in ["allow", "deny", "ask"] {
                self.claude["permissions"][key] = self.claude_policy["permissions"][key].clone();
            }
        }
        let enterprise = layer(
            Scope::Managed,
            "Defined by your organization. Managed definitions have the highest priority.",
        )
        .ranked(10000);
        self.claude_tools(&policy.join(".claude"), enterprise);
        self.claude_tools(
            home,
            layer(
                Scope::User,
                "Personal skills and commands take priority over same-named project definitions.",
            )
            .ranked(9000),
        );
        self.skills(
            &home.join("skills/synced"),
            layer(Scope::Synced, "Local account-sync cache. Availability depends on sign-in and sync.").with(
                if self.claude.get("syncClaudeAiSkills") == Some(&Value::Bool(false)) {
                    Status::Disabled
                } else {
                    Status::Unknown
                },
            ),
            Some("anthropic-skills"),
        );

        self.claude_state(&self.paths.claude_state, root.as_deref());
        self.config(&policy.join("managed-mcp.json"), managed.ranked(500));
        if let (Some(dir), Some(root)) = (&folder, &root) {
            for (i, ancestor) in directory_chain(dir, root).into_iter().enumerate() {
                let scope = if &ancestor == dir { Scope::Workspace } else { Scope::Parent };
                let project =
                    layer(scope, "Discovered between the launch directory and the repository root.")
                        .ranked(5000 - i as i32);
                if ancestor.join(".claude") == *home {
                    continue;
                }
                self.claude_tools(&ancestor.join(".claude"), project);
                if &ancestor == root
                    && !ancestor.join(".claude/skills").exists()
                    && let Some(main) = &main
                {
                    self.skills(
                        &main.join(".claude/skills"),
                        layer(
                            Scope::Parent,
                            "The worktree has no root skills folder. Claude falls back to the main checkout.",
                        )
                        .ranked(5000),
                        None,
                    );
                }
                self.config(
                    &ancestor.join(".mcp.json"),
                    layer(scope, "Shared project MCP registration.").ranked(20 + i as i32),
                );
            }
        }
        self.claude_memory(folder.as_deref(), main.as_deref().or(root.as_deref()));
        for dir in self.nested.clone() {
            let sub = layer(
                Scope::Nested,
                "Discovered when Claude works on a file in this subfolder. \
                 Sandbox settings may restrict lazy loading.",
            )
            .with(Status::OnDemand);
            self.skills(&dir.join(".claude/skills"), sub, None);
            let inactive = layer(Scope::Nested, "Start Claude in this directory to use this source.")
                .with(Status::Inactive);
            for name in [".claude/settings.json", ".claude/settings.local.json", ".mcp.json"] {
                self.config(&dir.join(name), inactive);
            }
            for (name, kind) in
                [("commands", Kind::Command), ("agents", Kind::Agent), ("output-styles", Kind::Style)]
            {
                self.markdown_tree(&dir.join(".claude").join(name), inactive, kind, None);
            }
        }
    }

    fn claude_tools(&mut self, base: &Path, source: Layer) {
        self.skills(&base.join("skills"), source, None);
        self.markdown_tree(&base.join("commands"), source, Kind::Command, None);
        let agents = match source.scope {
            Scope::User => {
                layer(Scope::User, "Personal subagent. A project agent with the same name takes priority.")
                    .ranked(10)
            }
            Scope::Managed => source,
            _ => layer(
                source.scope,
                "Project subagent. The closest definition takes priority over personal and plugin agents.",
            )
            .ranked(7000 - source.rank),
        };
        self.markdown_tree(&base.join("agents"), agents, Kind::Agent, None);
        self.markdown_tree(
            &base.join("output-styles"),
            layer(source.scope, "Available to select as a Claude output style.").with(Status::Conditional),
            Kind::Style,
            None,
        );
    }

    fn claude_memory(&mut self, folder: Option<&Path>, root: Option<&Path>) {
        let policy = &self.paths.claude_managed;
        let mut settings = self.claude_user.clone();
        overlay(&mut settings, &self.claude_policy, Claude);
        let ids = ["cc-plugin-agents-md@builtin", "agents-md@builtin"];
        let mode = ids
            .iter()
            .find_map(|id| {
                settings.get("pluginConfigs")?.get(id)?.pointer("/options/instructionFiles")?.as_str()
            })
            .unwrap_or("claude-md-or-agents-md");
        let agents_enabled = mode != "claude-md"
            && mode != "managed-only"
            && !ids
                .iter()
                .any(|id| settings.get("enabledPlugins").and_then(|v| v.get(id)).is_some_and(|v| v == false));
        let managed_only = mode == "managed-only";
        let initial = if managed_only { Status::Disabled } else { Status::Active };
        let mut seen = HashSet::new();
        self.instruction(
            &policy.join("CLAUDE.md"),
            layer(Scope::Managed, "Organization instructions load first."),
            &mut seen,
            0,
        );
        self.instruction(
            &self.paths.claude.join("CLAUDE.md"),
            layer(Scope::User, "Personal instructions load before project files.").with(initial),
            &mut seen,
            0,
        );
        self.markdown_tree(
            &self.paths.claude.join("rules"),
            layer(Scope::User, "Personal rules apply across projects unless scoped by paths.").with(initial),
            Kind::Rule,
            None,
        );
        let Some(dir) = folder else { return };
        let ancestors: Vec<_> = dir
            .ancestors()
            .take_while(|p| p.parent().is_some() && self.paths.in_bounds(p))
            .map(Path::to_owned)
            .collect();
        let has_claude = |p: &Path| {
            ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"]
                .iter()
                .any(|n| p.join(n).is_file() && p.join(n) != self.paths.claude.join("CLAUDE.md"))
        };
        let use_agents =
            agents_enabled && (mode == "claude-md-and-agents-md" || !ancestors.iter().any(|p| has_claude(p)));
        let nested = self.nested.clone();
        for p in ancestors.iter().rev().chain(nested.iter()) {
            let is_sub = p != dir && p.starts_with(dir);
            let scope = if p == dir {
                Scope::Workspace
            } else if is_sub {
                Scope::Nested
            } else {
                Scope::Parent
            };
            let source = if is_sub {
                layer(scope, "Loaded once Claude works with a file in this subfolder.")
                    .with(if managed_only { Status::Disabled } else { Status::OnDemand })
            } else {
                layer(
                    scope,
                    "Claude combines instructions from ancestors down to the launch folder. \
                     Local notes follow shared instructions.",
                )
                .with(initial)
            };
            for filename in ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"] {
                let path = p.join(filename);
                if path == self.paths.claude.join("CLAUDE.md") {
                    continue;
                }
                let mut src = source;
                if filename == "CLAUDE.local.md" && p == dir {
                    src.scope = Scope::Local;
                }
                self.instruction(&path, src, &mut seen, 0);
            }
            let rules = p.join(".claude/rules");
            if rules != self.paths.claude.join("rules") {
                self.markdown_tree(&rules, source, Kind::Rule, None);
            }
            for name in ["AGENTS.md", ".claude/AGENTS.md"] {
                let path = p.join(name);
                if !path.is_file() {
                    continue;
                }
                let agents = if use_agents && (!is_sub || !has_claude(p) || mode == "claude-md-and-agents-md")
                {
                    layer(scope, "The built-in AGENTS.md integration includes this project file.")
                        .with(source.status)
                } else {
                    layer(
                        scope,
                        "Claude instructions or the instructionFiles preference exclude direct AGENTS.md \
                         loading. Explicit imports may still include it.",
                    )
                    .with(Status::Inactive)
                };
                self.instruction(&path, agents, &mut seen, 0);
            }
        }
        if let Some(root) = root {
            let slug: String = root
                .to_string_lossy()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let default = self.paths.claude.join("projects").join(slug).join("memory");
            // Do not follow a project-supplied pointer into an unrelated directory.
            let configured = settings.get("autoMemoryDirectory").and_then(Value::as_str).and_then(|s| {
                if let Some(rest) = s.strip_prefix("~/") {
                    Some(self.paths.home.join(rest))
                } else {
                    let p = PathBuf::from(s);
                    p.is_absolute().then_some(p)
                }
            });
            let memory = configured.unwrap_or(default);
            let enabled = self.claude.get("autoMemoryEnabled") != Some(&Value::Bool(false));
            let source = layer(
                Scope::Local,
                "Claude auto memory. Up to 200 lines or 25 KB of the index load at startup.",
            )
            .with(if enabled { Status::Active } else { Status::Disabled });
            if self.location(source, &memory) {
                for file in children(&memory).into_iter().filter(|p| p.extension().is_some_and(|s| s == "md"))
                {
                    let mut src = source;
                    if fname(&file) != "MEMORY.md" && enabled {
                        src = layer(Scope::Local, "Auto memory topic. Claude reads it when relevant.")
                            .with(Status::OnDemand);
                    }
                    self.instruction(&file, src, &mut seen, 0);
                }
            }
        }
    }

    fn instruction(&mut self, file: &Path, source: Layer, seen: &mut HashSet<PathBuf>, depth: usize) {
        if !self.location(source, file) {
            return;
        }
        let canonical = file.canonicalize().unwrap_or_else(|_| file.to_owned());
        if !seen.insert(canonical.clone()) {
            return;
        }
        let Some(text) = self.text(file) else {
            return;
        };
        let mut item = Item::from_file(Claude, Kind::Instruction, source.scope, file, fname(file), &text);
        item.summary = first_line(&text);
        source.apply(&mut item);
        if depth > 0 {
            item.lock("This is an imported document. Edit its @ reference in the parent instruction file.");
        }
        if source.scope != Scope::Managed
            && self.claude.get("claudeMdExcludes").and_then(Value::as_array).is_some_and(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .any(|p| globset::Glob::new(p).is_ok_and(|g| g.compile_matcher().is_match(file)))
            })
        {
            item.mark(Status::Disabled, "Excluded by claudeMdExcludes.");
        }
        if text.len() > 4 * 1024 * 1024 {
            item.mark(Status::Inactive, "Claude skips instruction files larger than 4 MiB.");
        }
        let mut imports = Vec::new();
        let mut code = false;
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                code = !code;
                continue;
            }
            if code || line.trim_start().starts_with("<!--") {
                continue;
            }
            for path in line.split_whitespace().filter_map(|s| s.strip_prefix('@')).filter(|s| !s.is_empty())
            {
                let target = if let Some(rest) = path.strip_prefix("~/") {
                    self.paths.home.join(rest)
                } else {
                    file.parent().unwrap().join(path)
                };
                if !target.is_file() {
                    continue;
                }
                item.fact("Import", self.paths.pretty(&target));
                if depth < 4
                    && item.status.available()
                    && let Ok(p) = target.canonicalize()
                    && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("md"))
                    && (self.result.folder.as_ref().is_some_and(|dir| p.starts_with(dir))
                        || p.starts_with(&self.paths.claude))
                {
                    imports.push(p);
                } else {
                    item.reasons.push(
                        "External imports may require approval. The referenced file is not expanded here."
                            .into(),
                    );
                }
            }
        }
        self.push(item);
        for p in imports {
            self.instruction(
                &p,
                layer(source.scope, "Imported through an @ reference.").with(source.status),
                seen,
                depth + 1,
            );
        }
    }
}
