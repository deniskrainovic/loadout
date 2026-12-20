use super::*;
use std::collections::HashMap;

pub(super) fn frontmatter(text: &str) -> (Result<Value>, &str) {
    let source = text.trim_start_matches('\u{feff}').trim_start();
    let mut lines = source.split_inclusive('\n');
    if lines.next().is_none_or(|line| line.trim_end() != "---") {
        return (Ok(Value::Null), source);
    }
    let mut header = String::new();
    for line in lines {
        if line.trim_end() == "---" {
            let body_start = source.find('\n').unwrap_or(0) + 1 + header.len() + line.len();
            let body = source.get(body_start..).unwrap_or_default();
            let result = serde_yaml_ng::from_str::<Value>(&header)
                .or_else(|original| {
                    // Codex accepts an unquoted prose description containing ": ".
                    let repaired = header
                        .lines()
                        .map(|line| {
                            let Some((key, value)) = line.split_once(':') else { return line.to_owned() };
                            let v = value.trim();
                            if matches!(key, "description" | "argument-hint" | "name" | "when_to_use")
                                && v.contains(": ")
                                && !v.starts_with(['"', '\'', '[', '{', '|', '>'])
                            {
                                format!("{key}: {}", Value::String(v.into()))
                            } else {
                                line.to_owned()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    serde_yaml_ng::from_str::<Value>(&repaired).map_err(|_| original)
                })
                .map_err(|err| {
                    anyhow::anyhow!(
                        "Invalid YAML frontmatter near line {}",
                        err.location().map_or(1, |l| l.line() + 1)
                    )
                });
            return (result, body);
        }
        header.push_str(line);
    }
    (Err(anyhow::anyhow!("Unclosed YAML frontmatter")), source)
}

pub(super) fn first_line(text: &str) -> String {
    text.lines()
        .map(|s| s.trim().trim_start_matches('#').trim())
        .find(|l| !l.is_empty() && !l.starts_with("<!--"))
        .unwrap_or("")
        .chars()
        .take(400)
        .collect()
}

fn allowed_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && !name.contains("  ")
        && !name.chars().any(|c| {
            c.is_control()
                || (c != ' ' && c.is_whitespace())
                || matches!(
                    c,
                    '<' | '>'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}'
                        | '\u{e000}'..='\u{f8ff}'
                        | '\u{feff}'
                )
        })
}

fn flag(v: &Value, key: &str, fallback: bool) -> bool {
    v.get(key).and_then(|v| v.as_bool().or_else(|| v.as_str()?.parse().ok())).unwrap_or(fallback)
}

fn denied(rule: &str, name: &str) -> bool {
    if matches!(rule, "Skill" | "Skill(*)") {
        return true;
    }
    let Some(inner) = rule.strip_prefix("Skill(").and_then(|s| s.strip_suffix(')')) else {
        return false;
    };
    let inner = inner.strip_prefix("skill:").unwrap_or(inner);
    let pat = inner.trim_end_matches(" *");
    if pat == name {
        return true;
    }
    if pat.contains('*') {
        return globset::Glob::new(pat).is_ok_and(|g| g.compile_matcher().is_match(name));
    }
    inner.ends_with(" *") && name.strip_prefix(pat).is_some_and(|tail| tail.starts_with(':'))
}

impl Scanner<'_> {
    pub(super) fn skills(&mut self, root: &Path, layer: Layer, plugin: Option<&str>) {
        if !self.location(layer, root) {
            return;
        }
        let direct = layer.harness == Harness::Claude && layer.scope != Scope::Synced
            || matches!(layer.scope, Scope::Plugin | Scope::System);
        let mut walk = WalkDir::new(root)
            .min_depth(1)
            .max_depth(if direct { 1 } else { 7 })
            .follow_links(layer.scope != Scope::System)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| {
                !e.file_name().to_string_lossy().starts_with('.')
                    && !(layer.harness == Harness::Claude
                        && layer.scope != Scope::Synced
                        && e.depth() == 1
                        && e.file_name().eq_ignore_ascii_case("synced"))
            });
        let mut directories = 0;
        for (index, entry) in (&mut walk).enumerate() {
            if index >= 20_000 || directories >= 2_000 {
                self.warn(root, &"Skill scan limit reached");
                break;
            }
            let entry = match entry {
                Ok(e) => e,
                Err(err) => {
                    if let Some(link) =
                        err.path().filter(|p| p.is_symlink() && !p.exists() && p.parent() == Some(root))
                    {
                        let mut item =
                            Item::from_file(layer.harness, Kind::Skill, layer.scope, link, fname(link), "");
                        layer.apply(&mut item);
                        item.summary = "Broken skill link".into();
                        item.mark(
                            Status::Invalid,
                            "This link points to a missing skill. Only the link can be removed.",
                        );
                        if let Ok(target) = link.read_link() {
                            item.fact("Link target", target.display().to_string());
                        }
                        self.push(item);
                    } else {
                        self.warn(root, &err);
                    }
                    continue;
                }
            };
            if entry.file_type().is_dir() {
                directories += 1;
                // Direct layouts probe only SKILL.md. Walking assets inside a
                // skill would also follow unrelated links and produce false errors.
                if direct {
                    if layer.harness == Harness::Claude
                        && matches!(
                            layer.scope,
                            Scope::User | Scope::Parent | Scope::Workspace | Scope::Nested
                        )
                        && entry.path().join(".claude-plugin/plugin.json").is_file()
                    {
                        self.skill_plugins.push((entry.path().to_owned(), layer));
                    }
                    let file = entry.path().join("SKILL.md");
                    match file.try_exists() {
                        Ok(true) => self.markdown(&file, layer, Kind::Skill, &fname(entry.path()), plugin),
                        Err(error) => self.warn(&file, &error),
                        Ok(false) if file.is_symlink() => self.warn(&file, &"Broken SKILL.md link"),
                        Ok(false) => {}
                    }
                }
            } else if !direct && entry.file_type().is_file() && entry.file_name() == "SKILL.md" {
                let path = entry.path();
                let folder = path.parent().unwrap_or(root);
                self.markdown(path, layer, Kind::Skill, &fname(folder), plugin);
                if folder == root
                    && let Some(item) = self.result.items.last_mut().filter(|item| item.source == path)
                {
                    // A document directly in a discovery root must never move
                    // the collection of sibling skill folders with it.
                    item.change(Change::Move(path.to_owned()), blake3::hash(item.preview.as_bytes()));
                }
            }
        }
    }

    pub(super) fn markdown_tree(&mut self, dir: &Path, layer: Layer, kind: Kind, plugin: Option<&str>) {
        if !self.location(layer, dir) {
            return;
        }
        let walk = WalkDir::new(dir)
            .min_depth(1)
            .max_depth(16)
            .sort_by_file_name()
            .follow_links(true)
            .into_iter()
            .filter_entry(|entry| !entry.file_name().to_string_lossy().starts_with('.'));
        for (i, entry) in walk.enumerate() {
            if i >= 10_000 {
                self.warn(dir, &"Directory scan limit reached");
                break;
            }
            let entry = match entry {
                Ok(e) => e,
                Err(err) => {
                    self.warn(dir, &err);
                    continue;
                }
            };
            let file = entry.path();
            if !entry.file_type().is_file() || !file.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                continue;
            }
            let name = file
                .strip_prefix(dir)
                .unwrap_or(file)
                .with_extension("")
                .to_string_lossy()
                .replace(['/', '\\'], if kind == Kind::Command { ":" } else { "/" });
            self.markdown(file, layer, kind, &name, plugin);
        }
    }

    pub(super) fn markdown(
        &mut self,
        file: &Path,
        layer: Layer,
        kind: Kind,
        fallback: &str,
        plugin: Option<&str>,
    ) {
        let Some(text) = self.text(file) else {
            return;
        };
        let (header, body) = frontmatter(&text);
        let mut item = Item::from_file(layer.harness, kind, layer.scope, file, fallback, &text);
        layer.apply(&mut item);
        let meta = match header {
            Ok(meta) => meta,
            Err(e) => {
                item.mark(Status::Invalid, e.to_string());
                self.warn(file, &e);
                Value::Null
            }
        };
        let name = meta.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
        if kind != Kind::Command
            && let Some(n) = name
        {
            if layer.harness == Harness::Codex || allowed_name(n) {
                item.name = n.split_whitespace().collect::<Vec<_>>().join(" ");
            } else {
                item.reasons.push("The declared name is invalid. The folder name is used.".into());
            }
        }
        let namespace = (item.harness == Harness::Codex && kind == Kind::Skill && plugin.is_none())
            .then(|| self.codex_namespace(&item.canonical))
            .flatten();
        if let Some((_, manifest)) = &namespace {
            item.fact("Namespace source", self.paths.pretty(manifest));
        }
        if let Some(plugin) = plugin.or_else(|| namespace.as_ref().map(|(name, _)| name.as_str())) {
            if item.harness == Harness::Codex || !item.name.starts_with(&format!("{plugin}:")) {
                item.name = format!("{plugin}:{}", item.name);
            }
            item.fact("Plugin", plugin);
        }
        let description = meta
            .get("description")
            .and_then(Value::as_str)
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty());
        item.summary = description.clone().unwrap_or_else(|| first_line(body));
        for (key, label) in [
            ("argument-hint", "Arguments"),
            ("context", "Context"),
            ("agent", "Agent"),
            ("model", "Model"),
            ("effort", "Effort"),
            ("tools", "Tools"),
            ("allowed-tools", "Allowed tools"),
            ("disallowed-tools", "Denied tools"),
            ("skills", "Skills"),
            ("when_to_use", "When to use"),
            ("paths", "Paths"),
            ("memory", "Memory"),
            ("background", "Background"),
            ("isolation", "Isolation"),
        ] {
            if let Some(value) = meta.get(key)
                && !(layer.harness == Harness::Codex || kind == Kind::Command && key == "paths")
            {
                item.fact(label, compact(value));
            }
        }
        if kind == Kind::Skill
            && let Some(folder) = file.parent()
        {
            // A linked document can be detached without moving its containing
            // folder. For a linked bundle, detach the directory link itself.
            if folder.is_symlink() || !file.is_symlink() {
                item.change(Change::Move(folder.to_owned()), blake3::hash(text.as_bytes()));
            }
        }
        if kind == Kind::Command && item.harness == Harness::Codex {
            item.name = format!("prompts:{fallback}");
            item.invocation = Some(Invocation::User);
        } else if matches!(kind, Kind::Skill | Kind::Command) {
            if item.harness == Harness::Claude {
                Self::claude_invocation(&mut item, &meta, fallback);
            } else {
                if meta.is_null() || description.is_none() {
                    item.mark(
                        Status::Invalid,
                        "Codex requires YAML frontmatter with a nonempty description.",
                    );
                } else if name.unwrap_or(fallback).chars().count() > 64 {
                    item.mark(Status::Invalid, "The Codex skill name exceeds 64 characters.");
                } else if item.name.chars().count() > 129 {
                    item.mark(Status::Invalid, "The qualified Codex skill name exceeds 129 characters.");
                } else if name.is_none() {
                    item.reasons
                        .push("No name declared. Codex CLI uses the folder name as a fallback.".into());
                }
                self.codex_invocation(&mut item);
            }
        }
        if layer.harness == Harness::Claude
            && kind != Kind::Command
            && meta.get("paths").is_some_and(|v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()))
            && item.status == Status::Active
        {
            item.mark(Status::Conditional, "Path filters limit when this definition is used.");
        }
        if item.kind == Kind::Agent
            && item.harness == Harness::Claude
            && (name.is_none() || description.is_none())
        {
            item.mark(Status::Invalid, "A Claude subagent needs a name and a description.");
        }
        if item.harness == Harness::Claude
            && matches!(kind, Kind::Skill | Kind::Agent | Kind::Command)
            && let Some(hooks) = meta.get("hooks").filter(|h| h.is_object())
        {
            let mut document = Item::from_file(item.harness, Kind::Config, item.scope, file, &item.name, "");
            layer.apply(&mut document);
            let start = self.result.items.len();
            self.collect_fields(
                &document,
                hooks,
                &mut vec![Part::Key("hooks".into())],
                blake3::hash(text.as_bytes()),
            );
            for hook in &mut self.result.items[start..] {
                hook.fact("Declared by", &item.name);
                hook.reasons.push("Only in scope while the containing skill or agent is active.".into());
                hook.lock("This hook is embedded in Markdown frontmatter. Inspect its parent definition to manage the file.");
            }
            item.fact("Scoped hooks", (self.result.items.len() - start).to_string());
        }
        self.push(item);
    }

    fn claude_invocation(item: &mut Item, meta: &Value, fallback: &str) {
        let user = flag(meta, "user-invocable", true);
        item.base_user_invocable = user;
        let agent = !flag(meta, "disable-model-invocation", false);
        if !agent {
            item.reasons.push("disable-model-invocation prevents Claude from selecting this skill.".into());
        }
        if !user {
            item.reasons.push("user-invocable is false, so the slash command is unavailable to you.".into());
        }
        if item.scope != Scope::Plugin && item.scope != Scope::Synced {
            if !allowed_name(fallback)
                || fallback == "anthropic-skills"
                || fallback.starts_with("anthropic-skills:")
            {
                item.mark(
                    Status::Invalid,
                    "This command name is reserved or contains unsupported characters.",
                );
            }
            if fallback != item.name {
                item.fact("Folder alias", format!("/{fallback}"));
            }
        }
        item.invocation = Some(Invocation::from_flags(user, agent));
    }

    // Apply preferences only after names have been resolved. For example,
    // "deploy" and "app:deploy" may have entirely different visibility.
    fn apply_claude_preferences(
        item: &mut Item,
        settings: &Value,
        policy: &Value,
        deny_keys: &HashMap<String, String>,
    ) {
        let Some(base) = item.invocation else { return };
        let (mut user, mut agent) = (base.user(), base.agent());
        if item.scope != Scope::Plugin
            && let Some(mode) =
                settings.get("skillOverrides").and_then(|all| all.get(&item.name)).and_then(Value::as_str)
        {
            item.managed_access |= policy.get("skillOverrides").and_then(|v| v.get(&item.name)).is_some();
            item.fact("skillOverrides", mode);
            item.controls.push(format!("skillOverrides.{}", item.name));
            match mode {
                "off" => {
                    agent = false;
                    user = false;
                    if item.status.available() {
                        item.mark(Status::Disabled, "skillOverrides turns this skill off.");
                    }
                }
                "user-invocable-only" => {
                    agent = false;
                    item.reasons.push("skillOverrides hides this skill from Claude.".into());
                }
                "name-only" => item.reasons.push("Only the skill name is advertised to Claude.".into()),
                _ => {}
            }
        }
        let alias = item
            .source
            .parent()
            .and_then(Path::file_name)
            .and_then(|p| p.to_str())
            .filter(|_| item.kind == Kind::Skill && !item.name.contains(':'));
        if let Some(rules) = settings.pointer("/permissions/deny").and_then(Value::as_array)
            && let Some(rule) = rules
                .iter()
                .filter_map(Value::as_str)
                .find(|r| denied(r, &item.name) || alias.is_some_and(|alias| denied(r, alias)))
        {
            if let Some(key) = deny_keys.get(rule) {
                item.controls.push(key.clone());
            }
            agent = false;
            item.reasons.push(format!("The permission rule {rule} blocks Claude’s Skill tool."));
        }
        let access = Invocation::from_flags(user, agent);
        if access == Invocation::Neither && item.status.available() {
            item.mark(Status::Disabled, "Neither direct nor automatic invocation is enabled.");
        }
        item.invocation = Some(access);
    }

    fn codex_invocation(&mut self, item: &mut Item) {
        let mut implicit = true;
        let linked_document = item.source.is_symlink();
        let document = if linked_document { &item.canonical } else { &item.source };
        let yaml = document.parent().unwrap().join("agents/openai.yaml");
        if yaml.is_file()
            && let Some(metadata) = self.text(&yaml)
        {
            let mut document =
                Item::from_file(Harness::Codex, Kind::Config, item.scope, &yaml, "openai.yaml", &metadata);
            if linked_document {
                document.lock(
                    "This metadata belongs to the original linked skill. Manage it at the original location.",
                );
            }
            document.summary = format!("Codex metadata for {}", item.name);
            match serde_yaml_ng::from_str::<Value>(&metadata) {
                Ok(data) => {
                    let cleaned = settings::masked(&data, &[]);
                    if cleaned != data {
                        document.preview = serde_yaml_ng::to_string(&cleaned).unwrap_or_default().into();
                        document.fact("Preview", "Sensitive values masked");
                    }
                    if let Some(display) = data.pointer("/interface/display_name").and_then(Value::as_str) {
                        item.fact("Display name", display);
                    }
                    if let Some(value) =
                        data.pointer("/policy/allow_implicit_invocation").and_then(Value::as_bool)
                    {
                        implicit = value;
                        item.fact("Implicit use", value.to_string());
                    }
                    item.fact("Metadata", self.paths.pretty(&yaml));
                }
                Err(_) => {
                    document.mark(Status::Invalid, "Could not read the skill policy.");
                    document.preview =
                        "Preview unavailable. This YAML file could not be parsed safely.".into();
                    self.warn(&yaml, &"Invalid Codex skill metadata");
                    item.reasons.push("Could not parse agents/openai.yaml. Default invocation shown.".into());
                }
            }
            item.metadata = Some(Box::new(document));
        }
        if !implicit {
            item.reasons.push(
                "agents/openai.yaml sets allow_implicit_invocation to false. Mention this skill explicitly."
                    .into(),
            );
        }
        item.invocation = Some(Invocation::from_flags(true, implicit));
        if item.scope == Scope::System
            && self.codex.pointer("/skills/bundled/enabled").and_then(Value::as_bool) == Some(false)
        {
            item.mark(Status::Disabled, "Bundled Codex skills are disabled.");
        }
        if let Some(entries) = self.codex_user.pointer("/skills/config").and_then(Value::as_array) {
            let mut last = None;
            for (i, rule) in entries.iter().enumerate() {
                let matched = match (
                    rule.get("name").and_then(Value::as_str),
                    rule.get("path").and_then(Value::as_str),
                ) {
                    (Some(name), None) => name.trim() == item.name,
                    (None, Some(path)) => {
                        let p = if let Some(rest) = path.strip_prefix("~/") {
                            self.paths.home.join(rest)
                        } else {
                            self.paths.codex.join(path)
                        };
                        p.canonicalize().unwrap_or(p) == item.canonical
                    }
                    _ => false,
                };
                if matched && let Some(enabled) = rule.get("enabled").and_then(Value::as_bool) {
                    last = Some((i, enabled));
                }
            }
            if let Some((i, enabled)) = last {
                if entries[i].get("path").is_some() {
                    item.codex_path_rule = Some(i);
                }
                item.fact("Selection rule", format!("skills.config[{i}]"));
                item.controls.push(format!("skills.config[{i}]"));
                if !enabled {
                    item.mark(Status::Disabled, "A matching rule in your Codex config disables this skill.");
                }
            }
        }
    }

    pub(super) fn resolve_skills(&mut self) {
        let mut by_path = HashMap::<_, usize>::new();
        let mut by_name = HashMap::<String, usize>::new();
        let mut indices = (0..self.result.items.len()).collect::<Vec<_>>();
        indices.sort_by_key(|i| {
            let item = &self.result.items[*i];
            (item.kind == Kind::Command, std::cmp::Reverse(item.rank))
        });
        let lock = self.claude_policy.get("strictPluginOnlyCustomization");
        for i in indices {
            let item = &mut self.result.items[i];
            if item.harness == Harness::Claude && !matches!(item.scope, Scope::Plugin | Scope::Managed) {
                let kind = match item.kind {
                    Kind::Skill | Kind::Command => "skills",
                    Kind::Agent => "agents",
                    Kind::Hook => "hooks",
                    Kind::Server => "mcp",
                    _ => "",
                };
                if !kind.is_empty()
                    && lock.is_some_and(|v| {
                        v == true
                            || v.as_array().is_some_and(|a| a.iter().any(|entry| entry == kind))
                            || v.get(kind).is_some_and(|v| v == true)
                    })
                {
                    item.managed_access = true;
                    item.mark(
                        Status::Disabled,
                        "An organization policy limits this customization to plugins.",
                    );
                }
            }
            if !matches!(item.kind, Kind::Skill | Kind::Command) || !item.status.available() {
                continue;
            }
            let canonical = (item.harness, item.canonical.clone());
            if let Some(&primary) = by_path.get(&canonical) {
                let message = format!(
                    "Already discovered at {}. The harness loads this source once.",
                    self.paths.pretty(&self.result.items[primary].source)
                );
                self.result.items[i].mark(Status::Duplicate, message);
                continue;
            }
            by_path.insert(canonical, i);
            if item.harness != Harness::Claude || matches!(item.scope, Scope::Plugin | Scope::Synced) {
                continue;
            }
            let item = &self.result.items[i];
            if let Some(&j) = by_name.get(&item.name) {
                let earlier = &self.result.items[j];
                let qualify = earlier.scope.project()
                    && item.scope.project()
                    && earlier.kind == Kind::Skill
                    && item.kind == Kind::Skill
                    && earlier.workspace != item.workspace;
                let earlier_path = self.paths.pretty(&earlier.source);
                let item = &mut self.result.items[i];
                if qualify {
                    let root = self.result.git_root.as_ref().or(self.result.folder.as_ref());
                    if let Some(prefix) = root.and_then(|r| item.workspace.as_ref()?.strip_prefix(r).ok()) {
                        item.name = format!("{}:{}", prefix.display(), item.name);
                        item.reasons.push(
                            "A root skill uses the short name. Use this folder-qualified command.".into(),
                        );
                    }
                } else {
                    item.mark(Status::Shadowed, format!("The same command resolves to {earlier_path}."));
                }
            } else {
                by_name.insert(item.name.clone(), i);
            }
        }
        let deny_keys = self
            .result
            .items
            .iter()
            .filter(|item| {
                item.harness == Harness::Claude
                    && item.name.starts_with("permissions.deny[")
                    && item.status == Status::Active
            })
            .map(|i| (i.summary.clone(), i.name.clone()))
            .collect();
        for item in &mut self.result.items {
            if item.harness == Harness::Claude && matches!(item.kind, Kind::Skill | Kind::Command) {
                Self::apply_claude_preferences(item, &self.claude, &self.claude_policy, &deny_keys);
            }
        }
    }
}
