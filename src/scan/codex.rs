use super::claude::main_checkout;
use super::config::overlay;
use super::skills::first_line;
use super::*;
use Harness::Codex;

fn layer(scope: Scope, note: &'static str) -> Layer {
    Layer::new(Codex, scope, note)
}

impl Scanner<'_> {
    /// Codex checks the nearest plugin manifest above the resolved document,
    /// including for a skill linked into an ordinary personal skills folder.
    /// Cache both hits and misses only for this scan.
    pub(super) fn codex_namespace(&mut self, document: &Path) -> Option<(String, PathBuf)> {
        let mut visited = Vec::new();
        let mut resolved = None;
        for dir in document.parent()?.ancestors().take_while(|p| self.paths.in_bounds(p)) {
            if let Some(known) = self.codex_namespaces.get(dir) {
                resolved = known.clone();
                break;
            }
            visited.push(dir.to_owned());
            let Some(manifest) = [".codex-plugin", ".claude-plugin", ".cursor-plugin"]
                .into_iter()
                .map(|name| dir.join(name).join("plugin.json"))
                .find(|file| file.is_file())
            else {
                continue;
            };
            let Some(data) = read(&manifest).ok().and_then(|text| settings::parse(&manifest, &text).ok())
            else {
                continue;
            };
            let name = match data.get("name") {
                None => fname(dir),
                Some(Value::String(s)) if s.trim().is_empty() => fname(dir),
                Some(Value::String(s)) => s.clone(),
                _ => continue,
            };
            resolved = Some((name, manifest));
            break;
        }
        for dir in visited {
            self.codex_namespaces.insert(dir, resolved.clone());
        }
        resolved
    }

    pub(super) fn scan_codex(&mut self) {
        let home = &self.paths.codex;
        let system = &self.paths.codex_system;
        let admin = layer(Scope::Managed, "System defaults apply before your user configuration.").ranked(1);
        self.codex = self.config(&system.join("config.toml"), admin);
        self.config(
            &system.join("requirements.toml"),
            layer(
                Scope::Managed,
                "Policy constrains allowed settings. Requirements are separate from configuration defaults.",
            )
            .ranked(1000),
        );
        self.config(
            &system.join("managed_config.toml"),
            layer(Scope::Managed, "Legacy managed configuration.").ranked(999),
        );
        let user = layer(Scope::User, "User configuration supplies defaults across all Codex workspaces.")
            .ranked(10);
        self.codex_user = self.config(&home.join("config.toml"), user);
        overlay(&mut self.codex, &self.codex_user, Codex);

        for p in children(home).into_iter().filter(|p| fname(p).ends_with(".config.toml")) {
            self.config(
                &p,
                layer(
                    Scope::Profile,
                    "Applies only when this profile is selected. Trusted project settings can override it.",
                )
                .with(Status::Conditional)
                .ranked(15),
            );
        }
        let folder = self.result.folder.clone();
        let mut chain = Vec::new();
        let mut worktree = None;
        if let Some(dir) = &folder {
            let markers = self
                .codex
                .get("project_root_markers")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>())
                .unwrap_or_else(|| vec![".git".into()]);
            let mut root = find_root(dir, &markers);
            if !self.paths.in_bounds(&root) {
                root = dir.clone();
            }
            self.result.codex_root = Some(root.clone());
            worktree =
                self.result.git_root.as_deref().and_then(main_checkout).filter(|p| self.paths.in_bounds(p));
            let repo = worktree.clone().or_else(|| self.result.git_root.clone());
            let projects = self.codex.get("projects").cloned().unwrap_or_default();
            let decision = |dir: &Path| {
                [Some(dir), Some(root.as_path()), repo.as_deref()].into_iter().flatten().find_map(|p| {
                    projects.get(p.to_string_lossy().as_ref())?.get("trust_level")?.as_str().map(String::from)
                })
            };
            self.result.codex_trust = decision(dir);
            for (i, p) in directory_chain(dir, &root).into_iter().enumerate() {
                let scope = if &p == dir { Scope::Workspace } else { Scope::Parent };
                let dot = p.join(".codex");
                let trusted = decision(&p).as_deref() == Some("trusted");
                let source = if trusted {
                    layer(
                        scope,
                        "Trusted project configuration. A closer .codex folder can override this layer.",
                    )
                } else {
                    layer(
                        scope,
                        "No saved trust for this project layer. \
                         Codex ignores its settings until the project is trusted.",
                    )
                    .with(Status::Inactive)
                }
                .ranked(20 + i as i32);
                if dot != *home
                    && dot.canonicalize().ok().zip(home.canonicalize().ok()).is_none_or(|(a, b)| a != b)
                {
                    let config = self.config(&dot.join("config.toml"), source);
                    overlay(&mut self.codex, &config, Codex);
                }
                chain.push((p, source));
            }
        }
        // Skills are deliberately discovered separately from enabled config
        // layers. The CLI also collects .agents roots outside that stack.
        self.skills(
            &self.paths.home.join(".agents/skills"),
            layer(
                Scope::User,
                "Personal skill from ~/.agents/skills. Codex can select it across workspaces.",
            )
            .ranked(11),
            None,
        );
        self.skills(
            &home.join("skills"),
            layer(Scope::User, "Legacy user skills in CODEX_HOME remain discoverable for compatibility.")
                .ranked(12),
            None,
        );
        self.skills(
            &home.join("skills/.system"),
            layer(Scope::System, "Bundled Codex skills are maintained by the CLI.").ranked(5),
            None,
        );
        self.skills(
            &system.join("skills"),
            layer(Scope::Managed, "Administrator-provided skills apply across user accounts.").ranked(1),
            None,
        );
        self.codex_extras(system, admin, None);
        self.codex_extras(home, user, None);
        self.markdown_tree(
            &home.join("prompts"),
            layer(
                Scope::User,
                "Legacy custom prompt. Use an explicit slash command where the CLI still supports it.",
            )
            .with(Status::Conditional),
            Kind::Command,
            None,
        );
        for (dir, source) in &chain {
            let dot = dir.join(".codex");
            let scope = source.scope;
            // The CLI appends .agents roots in root-to-launch order after
            // the configuration layers. Only exact path duplicates compete.
            let source_skills = layer(
                scope,
                "Repository skill discovered from the project root through the launch directory. Identical names may coexist.",
            ).ranked(-source.rank);
            if dir != &self.paths.home {
                self.skills(&dir.join(".agents/skills"), source_skills, None);
            }
            if dot != *home {
                self.skills(
                    &dot.join("skills"),
                    layer(scope, "Codex also checks skills in project .codex folders.").ranked(source.rank),
                    None,
                );
                let hooks = worktree.as_ref().and_then(|main| {
                    Some(main.join(dir.strip_prefix(self.result.git_root.as_ref()?).ok()?).join(".codex"))
                });
                self.codex_extras(&dot, *source, hooks.as_deref());
            }
        }

        let mut budget = self.codex.get("project_doc_max_bytes").and_then(Value::as_u64).unwrap_or(32768);
        let mut names = vec!["AGENTS.override.md".to_string(), "AGENTS.md".into()];
        self.codex_instructions(
            home,
            &names,
            layer(Scope::User, "Codex reads one nonempty global instruction file before the project chain."),
            &mut { u64::MAX },
        );
        if let Some(fallbacks) = self.codex.get("project_doc_fallback_filenames").and_then(Value::as_array) {
            for name in fallbacks.iter().filter_map(Value::as_str).map(str::trim) {
                if simple_name(name) && !names.iter().any(|n| n == name) {
                    names.push(name.into());
                }
            }
        }
        let untrusted = self.result.codex_trust.as_deref() == Some("untrusted");
        for (dir, source) in chain {
            let doc_layer = if untrusted {
                layer(source.scope, "Codex skips project instructions for an explicitly untrusted project.")
                    .with(Status::Inactive)
            } else {
                layer(
                    source.scope,
                    "One instruction per folder is appended from root to launch directory. More specific guidance comes last.",
                )
            };
            self.codex_instructions(&dir, &names, doc_layer, &mut budget);
        }
        for dir in self.nested.clone() {
            let sub = layer(
                Scope::Nested,
                "Outside the current launch chain. Open this folder to include it in Codex discovery.",
            )
            .with(Status::Inactive);
            self.codex_instructions(&dir, &names, sub, &mut budget);
            self.skills(&dir.join(".agents/skills"), sub, None);
            self.skills(&dir.join(".codex/skills"), sub, None);
            self.config(&dir.join(".codex/config.toml"), sub);
            self.codex_extras(&dir.join(".codex"), sub, None);
        }
    }

    fn codex_extras(&mut self, root: &Path, source: Layer, hooks: Option<&Path>) {
        self.config(&hooks.unwrap_or(root).join("hooks.json"), source);
        for (dir, ext, kind) in [("agents", "toml", Kind::Agent), ("rules", "rules", Kind::Rule)] {
            let path = root.join(dir);
            if !self.location(source, &path) {
                continue;
            }
            for file in
                children(&path).into_iter().filter(|p| p.extension().is_some_and(|s| s == ext) && p.is_file())
            {
                let Some(text) = self.text(&file) else { continue };
                let mut item = Item::from_file(Codex, kind, source.scope, &file, fname(&file), &text);
                source.apply(&mut item);
                if kind == Kind::Rule {
                    item.summary = first_line(&text);
                    item.reasons.push(
                        "Execution policy rules accumulate from enabled layers. \
                         The strictest matching decision applies."
                            .into(),
                    );
                } else {
                    match settings::parse(&file, &text) {
                        Ok(data) => {
                            let safe = settings::masked(&data, &[]);
                            if safe != data {
                                item.preview = serde_json::to_string_pretty(&safe).unwrap_or_default().into();
                            }
                            if let Some(name) = data.get("name").and_then(Value::as_str) {
                                item.name = name.into();
                            }
                            item.summary =
                                data.get("description").and_then(Value::as_str).unwrap_or_default().into();
                            if let Some(model) = data.get("model").and_then(Value::as_str) {
                                item.fact("Model", model);
                            }
                            if data.get("name").is_none()
                                || item.summary.is_empty()
                                || data.get("developer_instructions").is_none()
                            {
                                item.mark(
                                    Status::Invalid,
                                    "Standalone agent files require name, description \
                                     and developer_instructions.",
                                );
                            }
                        }
                        Err(e) => {
                            item.preview = "Invalid TOML".into();
                            item.mark(Status::Invalid, e.to_string());
                            self.warn(&file, &e);
                        }
                    }
                }
                self.push(item);
            }
        }
    }

    fn codex_instructions(&mut self, dir: &Path, names: &[String], layer: Layer, remaining: &mut u64) {
        let mut selected: Option<&str> = None;
        for name in names {
            let file = dir.join(name);
            if !self.location(layer, &file) || !file.is_file() {
                continue;
            }
            let Some(text) = self.text(&file) else { continue };
            let mut item = Item::from_file(Codex, Kind::Instruction, layer.scope, &file, name, &text);
            layer.apply(&mut item);
            item.summary = first_line(&text);
            if !matches!(name.as_str(), "AGENTS.override.md" | "AGENTS.md") {
                item.fact("Source", "Configured fallback filename");
                item.lock(
                    "This fallback may be a general project file. Manage the fallback list in Settings.",
                );
            }
            if item.status == Status::Active {
                if let Some(used) = selected {
                    item.mark(Status::Shadowed, format!("{used} was selected first in this directory."));
                } else if text.trim().is_empty() {
                    item.mark(Status::Inactive, "The instruction file is empty.");
                    if layer.scope != Scope::User {
                        selected = Some(name);
                    }
                } else if *remaining == 0 {
                    item.mark(
                        Status::Inactive,
                        "No project instruction bytes remain in project_doc_max_bytes.",
                    );
                } else {
                    selected = Some(name);
                    if text.len() as u64 > *remaining {
                        item.mark(
                            Status::Conditional,
                            format!(
                                "The project instruction budget includes only the first {} bytes of this file.",
                                *remaining
                            ),
                        );
                    }
                    *remaining = remaining.saturating_sub(text.len() as u64);
                }
            }
            self.push(item);
        }
    }
}
