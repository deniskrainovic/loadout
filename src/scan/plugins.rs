use super::*;
use std::collections::BTreeMap;

struct Plugin {
    id: String,
    path: PathBuf,
    status: Status,
    harness: Harness,
    project: Option<PathBuf>,
}

fn plugin_paths(harness: Harness, root: &Path, manifest: &Value, key: &str, fallback: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if manifest.get(key).is_none()
        || harness == Harness::Claude && matches!(key, "skills" | "hooks" | "mcpServers")
    {
        paths.push(root.join(fallback));
    }
    if let Some(value) = manifest.get(key) {
        let values = value.as_array().map(Vec::as_slice).unwrap_or_else(|| std::slice::from_ref(value));
        for path in values.iter().filter_map(Value::as_str) {
            let p = Path::new(path);
            if p.components().all(|part| matches!(part, Component::CurDir | Component::Normal(_))) {
                let next = root.join(p);
                if !paths.contains(&next) {
                    paths.push(next);
                }
            }
        }
    }
    paths
}

impl Scanner<'_> {
    pub(super) fn scan_plugins(&mut self) {
        let base = self.paths.claude.join("plugins");
        let registry = base.join("installed_plugins.json");
        let layer = Layer::new(
            Harness::Claude,
            Scope::Plugin,
            "Claude installation records identify the version for each scope.",
        );
        let mut installed = BTreeMap::new();
        if self.location(layer, &registry)
            && let Some(data) = self.text(&registry)
        {
            match settings::parse(&registry, &data) {
                Ok(data) => {
                    if let Some(plugins) = data.get("plugins").and_then(Value::as_object) {
                        for (id, entries) in plugins {
                            let Some(entries) = entries.as_array() else { continue };
                            let mut best = 0;
                            for entry in entries {
                                let Some(path) =
                                    entry.get("installPath").and_then(Value::as_str).map(PathBuf::from)
                                else {
                                    continue;
                                };
                                if !path.is_absolute() || !path.is_dir() {
                                    continue;
                                }
                                let project =
                                    entry.get("projectPath").and_then(Value::as_str).map(PathBuf::from);
                                let scope = entry.get("scope").and_then(Value::as_str).unwrap_or("user");
                                let priority = match scope {
                                    "managed" => 4,
                                    "local" => 3,
                                    "project" => 2,
                                    _ => 1,
                                };
                                if priority <= best {
                                    continue;
                                }
                                if matches!(scope, "local" | "project")
                                    && !project
                                        .as_ref()
                                        .zip(self.result.folder.as_ref())
                                        .is_some_and(|(p, dir)| dir.starts_with(p))
                                {
                                    continue;
                                }
                                let status = match self.claude.get("enabledPlugins").and_then(|v| v.get(id)) {
                                    Some(Value::Bool(true)) => Status::Active,
                                    Some(Value::Bool(false)) => Status::Disabled,
                                    _ => Status::Unknown,
                                };
                                best = priority;
                                installed.insert(
                                    id.clone(),
                                    Plugin {
                                        id: id.clone(),
                                        path,
                                        status,
                                        harness: Harness::Claude,
                                        project,
                                    },
                                );
                            }
                        }
                    }
                }
                Err(e) => self.warn(&registry, &e),
            }
        }
        // Some installations are provisioned by a policy before the registry
        // is written. Only inspect a fallback cache for explicitly named plugins.
        if let Some(entries) = self.claude.get("enabledPlugins").and_then(Value::as_object) {
            for id in entries.keys() {
                if installed.contains_key(id) {
                    continue;
                }
                let Some((name, market)) = id.split_once('@') else { continue };
                if !simple_name(name) || !simple_name(market) {
                    continue;
                }
                let candidates = children(&base.join("cache").join(market).join(name));
                for path in candidates.into_iter().filter(|p| p.is_dir()) {
                    installed.insert(
                        format!("{id}/{}", fname(&path)),
                        Plugin {
                            id: id.clone(),
                            path,
                            status: if entries[id] == false { Status::Disabled } else { Status::Unknown },
                            harness: Harness::Claude,
                            project: None,
                        },
                    );
                }
            }
        }
        let mut active = HashSet::new();
        for plugin in installed.into_values() {
            if let Some(name) = self.plugin(plugin) {
                active.insert(name);
            }
        }
        // A manifest next to a personal SKILL.md loads additional components.
        // Its root document retains the ordinary, unqualified skill name.
        for (root, source) in std::mem::take(&mut self.skill_plugins) {
            let file = root.join(".claude-plugin/plugin.json");
            if !self.location(source, &file) {
                continue;
            }
            let Some(text) = self.text(&file) else {
                continue;
            };
            let data = match settings::parse(&file, &text) {
                Ok(d) => d,
                Err(error) => {
                    self.warn(&file, &error);
                    continue;
                }
            };
            let Some(name) = data.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
                self.warn(&file, &"Plugin manifest has no name");
                continue;
            };
            let id = format!("{name}@skills-dir");
            let enabled = self
                .claude
                .get("enabledPlugins")
                .and_then(|v| v.get(&id))
                .and_then(Value::as_bool)
                .or_else(|| data.get("defaultEnabled").and_then(Value::as_bool))
                .unwrap_or(true);
            let lock = &self.claude_policy["strictPluginOnlyCustomization"];
            let locked = lock == true || lock.as_array().is_some_and(|a| !a.is_empty());
            let matches = |list: &Vec<Value>| {
                list.iter().any(|entry| entry.get("source").and_then(Value::as_str) == Some("skills-dir"))
            };
            let blocked = locked
                || self.claude_policy["strictKnownMarketplaces"].as_array().is_some_and(|a| !matches(a))
                || self.claude_policy["blockedMarketplaces"].as_array().is_some_and(matches);
            let status = if matches!(source.scope, Scope::Nested | Scope::Parent) {
                Status::Inactive
            } else if !enabled || blocked {
                Status::Disabled
            } else if active.contains(name) {
                Status::Shadowed
            } else if source.scope == Scope::Workspace {
                Status::Conditional
            } else {
                Status::Active
            };
            let project = source.scope.project().then(|| root.ancestors().nth(3).unwrap_or(&root).to_owned());
            if let Some(skill) = self.result.items.iter_mut().find(|item| {
                item.harness == Harness::Claude
                    && item.kind == Kind::Skill
                    && item.source == root.join("SKILL.md")
            }) {
                skill.fact("Also hosts", &id);
                skill.reasons.push("The same folder contains a Claude plugin. Moving the folder affects its other components too.".into());
            }
            if let Some(name) =
                self.plugin(Plugin { id, path: root, status, harness: Harness::Claude, project })
            {
                active.insert(name);
            }
        }

        let cache = self.paths.codex.join("plugins/cache");
        let layer = Layer::new(
            Harness::Codex,
            Scope::Plugin,
            "Cached plugin files. Account or session activation may differ.",
        );
        if self.location(layer, &cache) {
            for market in children(&cache).into_iter().filter(|p| p.is_dir() && !fname(p).starts_with('.')) {
                for plugin in
                    children(&market).into_iter().filter(|p| p.is_dir() && !fname(p).starts_with('.'))
                {
                    let id = format!("{}@{}", fname(&plugin), fname(&market));
                    let enabled = self
                        .codex
                        .get("plugins")
                        .and_then(|v| v.get(&id))
                        .and_then(|v| v.get("enabled"))
                        .and_then(Value::as_bool);
                    let versions = children(&plugin)
                        .into_iter()
                        .filter(|p| p.is_dir() && !fname(p).starts_with('.'))
                        .collect::<Vec<_>>();
                    for path in &versions {
                        let status = match enabled {
                            Some(false) => Status::Disabled,
                            Some(true) if versions.len() == 1 => Status::Active,
                            _ => Status::Unknown,
                        };
                        self.plugin(Plugin {
                            id: id.clone(),
                            path: path.clone(),
                            status,
                            harness: Harness::Codex,
                            project: None,
                        });
                    }
                }
            }
        }
    }

    fn plugin(&mut self, plugin: Plugin) -> Option<String> {
        let Plugin { id, path: root, status, harness, project } = plugin;
        let local = id.ends_with("@skills-dir");
        let manifests = if harness == Harness::Claude {
            &[".claude-plugin/plugin.json", "plugin.json"][..]
        } else {
            &[".codex-plugin/plugin.json", ".claude-plugin/plugin.json", "plugin.json"][..]
        };
        let manifest_path = manifests.iter().map(|name| root.join(name)).find(|p| p.is_file());
        let manifest = manifest_path
            .as_deref()
            .and_then(|p| {
                let text = self.text(p)?;
                settings::parse(p, &text).map_err(|e| self.warn(p, &e)).ok()
            })
            .unwrap_or_else(|| json!({}));
        let name = manifest
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| id.split('@').next().unwrap_or(&id));
        let version = manifest
            .get("version")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| if local { "Unversioned".into() } else { fname(&root) });
        let description =
            manifest.get("description").and_then(Value::as_str).unwrap_or("Plugin files on disk.");
        let note = match status {
            Status::Active => "Provided by an enabled plugin. Plugin names keep its commands separate.",
            Status::Conditional => {
                "A repository plugin requires trust for this exact launch folder. Its servers may require separate approval."
            }
            Status::Shadowed => "A marketplace or personal plugin with the same manifest name has priority.",
            Status::Inactive => {
                "A skills-directory plugin only loads from personal skills or the launch directory. Open this folder to use it."
            }
            Status::Disabled => {
                "The providing plugin is disabled by configuration, its defaults or organization policy."
            }
            _ => {
                "A cached copy exists. The active account, version or session cannot be determined from local configuration."
            }
        };
        let layer = Layer::new(harness, Scope::Plugin, note).with(status);
        let configured = self
            .result
            .items
            .iter_mut()
            .filter(|item| {
                item.kind == Kind::Plugin
                    && item.harness == harness
                    && item.name == id
                    && !item.key.is_empty()
            })
            .max_by_key(|item| item.rank);
        if let Some(item) = configured {
            item.fact("Version", &version);
            item.fact("Install folder", self.paths.pretty(&root));
            if status != Status::Active && item.status.available() {
                item.mark(status, note);
            }
            item.reasons.push("Removing a plugin setting keeps the installed plugin files on disk.".into());
            if !description.is_empty() {
                item.summary = description.into();
            }
        } else {
            let file = manifest_path.as_deref().unwrap_or(&root);
            let mut item = Item::from_file(harness, Kind::Plugin, Scope::Plugin, file, &id, "");
            item.preview =
                serde_json::to_string_pretty(&settings::masked(&manifest, &[])).unwrap_or_default().into();
            item.summary = description.into();
            item.fact("Version", &version);
            item.fact("Install folder", self.paths.pretty(&root));
            item.workspace = project.clone();
            layer.apply(&mut item);
            self.push(item);
        }
        let first = self.result.items.len();
        for dir in plugin_paths(harness, &root, &manifest, "skills", "skills") {
            if dir.join("SKILL.md").is_file() {
                self.markdown(&dir.join("SKILL.md"), layer, Kind::Skill, &fname(&dir), Some(name));
            } else if dir.is_dir() {
                self.skills(&dir, layer, Some(name));
            }
        }
        if harness == Harness::Claude {
            if !local
                && !root.join("skills").exists()
                && manifest.get("skills").is_none()
                && root.join("SKILL.md").is_file()
            {
                self.markdown(&root.join("SKILL.md"), layer, Kind::Skill, name, Some(name));
            }
            for (key, default, kind) in [
                ("agents", "agents", Kind::Agent),
                ("commands", "commands", Kind::Command),
                ("outputStyles", "output-styles", Kind::Style),
            ] {
                for p in plugin_paths(harness, &root, &manifest, key, default) {
                    if p.is_dir() {
                        self.markdown_tree(&p, layer, kind, Some(name));
                    } else if p.is_file() && p.extension().is_some_and(|s| s == "md") {
                        self.markdown(&p, layer, kind, &fname(&p.with_extension("")), Some(name));
                    }
                }
            }
        }
        for (key, default) in [("hooks", "hooks/hooks.json"), ("mcpServers", ".mcp.json")] {
            for p in plugin_paths(harness, &root, &manifest, key, default) {
                if p.is_file() {
                    self.plugin_entries(&p, key, layer);
                }
            }
            if let Some(obj) = manifest.get(key).filter(|v| v.is_object())
                && let Some(p) = manifest_path.as_deref()
            {
                self.plugin_fields(p, key, layer, obj);
            }
        }
        for item in &mut self.result.items[first..] {
            item.workspace = project.clone();
            item.plugin_id = Some(id.clone());
            if !item.facts.iter().any(|(label, _)| label == "Plugin") {
                item.fact("Plugin", name);
            }
            item.fact("Version", &version);
        }
        status.available().then(|| name.to_owned())
    }

    fn plugin_entries(&mut self, path: &Path, key: &str, layer: Layer) {
        let Some(text) = self.text(path) else {
            return;
        };
        match settings::parse(path, &text) {
            Ok(data) => self.plugin_fields(path, key, layer, data.get(key).unwrap_or(&data)),
            Err(e) => self.warn(path, &e),
        }
    }

    fn plugin_fields(&mut self, path: &Path, key: &str, layer: Layer, data: &Value) {
        let mut doc = Item::from_file(layer.harness, Kind::Config, layer.scope, path, fname(path), "");
        layer.apply(&mut doc);
        self.collect_fields(&doc, data, &mut vec![Part::Key(key.into())], blake3::hash(&[]));
    }
}
