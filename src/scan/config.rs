use super::*;
use Part::{Index, Key};
use std::collections::HashMap;
use std::sync::Arc;

// Unlike settings.json, .claude.json is also an account and session database.
// Only the documented global preferences and relevant MCP maps are in scope.
const CLAUDE_GLOBAL_KEYS: &[&str] = &[
    "autoConnectIde",
    "autoInstallIdeExtension",
    "claudeInChromeDefaultEnabled",
    "copyFullResponse",
    "copyOnSelect",
    "defaultToAgentsView",
    "diffTool",
    "externalEditorContext",
    "leftArrowOpensAgents",
    "permissionExplainerEnabled",
    "prStatusFooterEnabled",
    "showNotificationPreviews",
    "teammateDefaultModel",
];

/// Merge only values that participate in ordinary file-based configuration.
pub(super) fn overlay(base: &mut Value, next: &Value, harness: Harness) {
    fn apply(base: &mut Value, next: &Value, combine_lists: bool, key: &str) {
        match (base, next) {
            (Value::Object(a), Value::Object(b))
                if !matches!(key, "modelPicker" | "status_line_provider") =>
            {
                for (k, v) in b {
                    let entry = a.entry(k).or_insert(Value::Null);
                    if matches!(key, "managedMcpServers" | "extraKnownMarketplaces") {
                        *entry = v.clone();
                    } else {
                        apply(entry, v, combine_lists, k);
                    }
                }
            }
            (Value::Array(a), Value::Array(b)) if combine_lists && key != "fallbackModel" => {
                for value in b {
                    if !a.contains(value) {
                        a.push(value.clone());
                    }
                }
            }
            (a, b) => *a = b.clone(),
        }
    }
    apply(base, next, harness == Harness::Claude, "");
}

impl Scanner<'_> {
    /// Returns only active data for the precedence calculation. Other files
    /// and parse failures still appear in the inventory.
    pub(super) fn config(&mut self, file: &Path, layer: Layer) -> Value {
        if !self.location(layer, file) {
            return json!({});
        }
        let Some(text) = self.text(file) else {
            return json!({});
        };
        let mut document =
            Item::from_file(layer.harness, Kind::Config, layer.scope, file, fname(file), &text);
        layer.apply(&mut document);
        let value = match settings::parse(file, &text) {
            Ok(v) => v,
            Err(error) => {
                document.preview = Arc::from("Preview unavailable. This file could not be parsed safely.");
                document.summary = error.to_string();
                document.mark(Status::Invalid, error.to_string());
                self.warn(file, &error);
                self.push(document);
                return json!({});
            }
        };
        let first = self.result.items.len();
        self.collect_fields(&document, &value, &mut vec![], blake3::hash(text.as_bytes()));
        let count = self.result.items.len() - first;
        document.summary =
            format!("{count} {} · {}", if count == 1 { "entry" } else { "entries" }, self.paths.pretty(file));
        let cleaned = settings::masked(&value, &[]);
        // Whole files are only shown verbatim if no value needed masking.
        if cleaned != value {
            document.preview = Arc::from(serde_json::to_string_pretty(&cleaned).unwrap_or_default());
            document.fact("Preview", "Masked values · normalized JSON");
        }
        self.push(document);
        if layer.status == Status::Active { value } else { json!({}) }
    }

    /// Never create a whole-file action or preview for the Claude state file.
    pub(super) fn claude_state(&mut self, file: &Path, project_root: Option<&Path>) {
        let layer = Layer::new(
            Harness::Claude,
            Scope::User,
            "Global Claude preferences and MCP registrations. Account and session data stay hidden.",
        )
        .ranked(10);
        if !self.location(layer, file) {
            return;
        }
        let Some(text) = self.text(file) else { return };
        let data = match settings::parse(file, &text) {
            Ok(data) => data,
            Err(error) => {
                self.warn(file, &error);
                return;
            }
        };
        let mut doc = Item::from_file(layer.harness, Kind::Config, layer.scope, file, fname(file), "");
        layer.apply(&mut doc);
        let hash = blake3::hash(text.as_bytes());
        for &key in CLAUDE_GLOBAL_KEYS {
            let Some(value) = data.get(key) else { continue };
            let valid = match key {
                "diffTool" => matches!(value.as_str(), Some("auto" | "terminal")),
                "teammateDefaultModel" => value.is_string() || value.is_null(),
                _ => value.is_boolean(),
            };
            if !valid {
                self.warn(file, &format!("Unexpected value for {key}. Its contents are hidden."));
                continue;
            }
            self.add_field(&doc, value, &vec![Key(key.into())], Kind::Setting, hash);
        }
        if let Some(servers) = data.get("mcpServers") {
            self.collect_fields(&doc, servers, &mut vec![Key("mcpServers".into())], hash);
        }
        if let Some(dir) = self.result.folder.clone() {
            let paths = [Some(dir.as_path()), project_root].into_iter().flatten().collect::<BTreeSet<_>>();
            for project in paths {
                let key = project.to_string_lossy().to_string();
                let Some(servers) =
                    data.get("projects").and_then(|p| p.get(&key)).and_then(|p| p.get("mcpServers"))
                else {
                    continue;
                };
                doc.scope = Scope::Local;
                doc.rank = if project == dir { 40 } else { 35 };
                doc.reasons = vec!["Local MCP registration for this project. It takes precedence over shared and user definitions.".into()];
                let mut keys = vec![Key("projects".into()), Key(key), Key("mcpServers".into())];
                self.collect_fields(&doc, servers, &mut keys, hash);
            }
        }
    }

    pub(super) fn collect_fields(&mut self, doc: &Item, v: &Value, path: &mut KeyPath, hash: blake3::Hash) {
        let last = path.last().and_then(|p| match p {
            Key(k) => Some(k.as_str()),
            _ => None,
        });
        let parent = path.iter().rev().nth(1).and_then(|p| match p {
            Key(k) => Some(k.as_str()),
            _ => None,
        });
        let first = path.first().and_then(|p| match p {
            Key(k) => Some(k.as_str()),
            _ => None,
        });
        let label = key_label(path);
        let hook_event = matches!(first, Some("hooks"))
            && path.len() > 1
            && !matches!(path.get(1), Some(Key(k)) if k == "state" || k == "config");
        let kind = match (parent, last) {
            (Some("mcpServers" | "managedMcpServers" | "mcp_servers"), Some(_)) => Kind::Server,
            (Some("enabledPlugins" | "plugins"), Some(_)) if path.len() == 2 => Kind::Plugin,
            (Some("agents"), Some(_)) if path.len() == 2 && v.is_object() => Kind::Agent,
            _ if hook_event
                && (v.is_array() && v.as_array().is_some_and(|a| a.is_empty())
                    || path.len() >= 3 && v.is_object()) =>
            {
                Kind::Hook
            }
            _ => Kind::Setting,
        };
        let individual = label == "skills.config" || label.starts_with("permissions.") || hook_event;
        if kind == Kind::Setting {
            if let Some(obj) = v.as_object().filter(|o| !o.is_empty() || path.is_empty()) {
                for (k, value) in obj {
                    path.push(Key(k.clone()));
                    self.collect_fields(doc, value, path, hash);
                    path.pop();
                }
                return;
            }
            if individual && let Some(entries) = v.as_array().filter(|a| !a.is_empty()) {
                for (i, value) in entries.iter().enumerate() {
                    path.push(Index(i));
                    if label == "skills.config" {
                        self.add_field(doc, value, path, Kind::Setting, hash);
                    } else {
                        self.collect_fields(doc, value, path, hash);
                    }
                    path.pop();
                }
                return;
            }
        }
        // Matchers are groups. Keep an individual hook removable even when
        // several hooks share the same matcher.
        if kind == Kind::Hook
            && let Some(list) = v.get("hooks").and_then(Value::as_array).filter(|a| a.len() > 1)
        {
            path.push(Key("hooks".into()));
            for (i, child) in list.iter().enumerate() {
                path.push(Index(i));
                self.add_field(doc, child, path, kind, hash);
                if let Some(matcher) = v.get("matcher").and_then(Value::as_str)
                    && let Some(item) = self.result.items.last_mut()
                {
                    item.fact("Matcher", matcher);
                }
                path.pop();
            }
            path.pop();
            return;
        }
        self.add_field(doc, v, path, kind, hash);
    }

    fn add_field(&mut self, doc: &Item, value: &Value, path: &KeyPath, kind: Kind, hash: blake3::Hash) {
        let safe = settings::masked(value, path);
        let mut item = doc.clone();
        item.preview = Arc::from(serde_json::to_string_pretty(&safe).unwrap_or_default());
        item.kind = kind;
        item.key = path.clone();
        let label = key_label(path);
        let last = match path.last() {
            Some(Key(k)) => k.clone(),
            _ => label.clone(),
        };
        item.name = match kind {
            Kind::Hook => match path.get(1) {
                Some(Key(k)) => k.clone(),
                _ => label.clone(),
            },
            Kind::Server | Kind::Plugin | Kind::Agent => last,
            _ => label.clone(),
        };
        item.summary = match kind {
            Kind::Server => {
                let transport = if safe.get("url").is_some() { "Remote" } else { "Local" };
                format!(
                    "{transport} · {}",
                    safe.get("command")
                        .or_else(|| safe.get("url"))
                        .or_else(|| safe.get("type"))
                        .and_then(Value::as_str)
                        .unwrap_or("MCP server")
                )
            }
            Kind::Hook => {
                let hook = safe.pointer("/hooks/0").unwrap_or(&safe);
                let kind = hook.get("type").and_then(Value::as_str).unwrap_or("hook");
                let target = hook
                    .get("command")
                    .or_else(|| hook.get("url"))
                    .or_else(|| hook.get("prompt"))
                    .map(compact)
                    .unwrap_or_else(|| fname(&doc.source));
                if let Some(matcher) = safe.get("matcher").and_then(Value::as_str) {
                    item.fact("Matcher", matcher);
                }
                format!("{kind} · {target}")
            }
            Kind::Plugin => {
                let enabled = value.as_bool().or_else(|| value.get("enabled").and_then(Value::as_bool));
                match enabled {
                    Some(false) => "Disabled in configuration",
                    Some(true) => "Enabled in configuration",
                    None => "Plugin configuration",
                }
                .into()
            }
            Kind::Agent => safe
                .get("description")
                .or_else(|| safe.get("config_file"))
                .map(compact)
                .unwrap_or_else(|| compact(&safe)),
            _ => compact(&safe),
        };
        if item.summary.chars().count() > 600 {
            item.summary = item.summary.chars().take(599).chain(['…']).collect();
        }
        item.change(Change::Property(path.clone()), hash);
        if doc.harness == Harness::Claude
            && kind == Kind::Setting
            && path.len() == 1
            && CLAUDE_GLOBAL_KEYS.contains(&label.as_str())
        {
            if matches!(label.as_str(), "permissionExplainerEnabled" | "teammateDefaultModel") {
                item.mark(Status::Inactive, "This preference was removed in recent versions of Claude Code.");
            } else if doc.source != self.paths.claude_state {
                item.mark(
                    Status::Inactive,
                    "Claude reads this preference only from its global .claude.json file.",
                );
            }
        }
        if matches!(kind, Kind::Server | Kind::Plugin)
            && (value == false || value.get("enabled") == Some(&Value::Bool(false)))
        {
            item.mark(Status::Disabled, "Disabled by this entry.");
        }
        if label.starts_with("profiles.") && item.status.available() {
            item.mark(Status::Conditional, "This definition belongs to a named profile.");
        }
        if doc.harness == Harness::Codex && label.starts_with("skills.config[") && doc.scope != Scope::User {
            item.mark(
                Status::Inactive,
                "Codex reads skill selection rules from the user and session layers.",
            );
        }
        if kind == Kind::Hook && item.status == Status::Active {
            item.mark(
                Status::Conditional,
                "Runs only on a matching event, subject to hook approval and policy.",
            );
        }
        self.push(item);
    }

    pub(super) fn resolve_config(&mut self) {
        let main_checkout = self.result.git_root.as_deref().and_then(super::claude::main_checkout);
        let exclusive = self.result.items.iter().any(|item| {
            item.harness == Harness::Claude
                && item.kind == Kind::Config
                && item.status.available()
                && item.source == self.paths.claude_managed.join("managed-mcp.json")
        });
        let mut groups = HashMap::<_, Vec<usize>>::new();
        for (i, item) in self.result.items.iter_mut().enumerate() {
            if item.kind == Kind::Setting
                && item.harness == Harness::Codex
                && item.scope == Scope::User
                && let [Key(section), Key(project), ..] = item.key.as_slice()
                && section == "projects"
            {
                let key = Path::new(project);
                if self.result.folder.is_none() {
                    item.mark(
                        Status::Conditional,
                        "Codex consults this record when opening the named project.",
                    );
                } else if !self.result.folder.as_deref().is_some_and(|p| p.starts_with(key))
                    && main_checkout.as_deref() != Some(key)
                {
                    item.mark(Status::Inactive, "This saved record belongs to a different project.");
                }
            }
            if item.kind == Kind::Setting
                && item.harness == Harness::Claude
                && item.scope != Scope::Managed
                && item.status.available()
                && self.claude_policy.get("allowManagedPermissionRulesOnly") == Some(&Value::Bool(true))
                && matches!(
                    item.key.as_slice(),
                    [Key(first), Key(rule), ..]
                        if first == "permissions" && matches!(rule.as_str(), "allow" | "deny" | "ask")
                )
            {
                item.mark(Status::Disabled, "Only your organization’s permission rules are applied.");
            }
            if item.kind == Kind::Hook
                && item.harness == Harness::Claude
                && (self.claude.get("disableAllHooks").and_then(Value::as_bool) == Some(true)
                    || (self.claude_policy.get("allowManagedHooksOnly").and_then(Value::as_bool)
                        == Some(true)
                        && item.scope != Scope::Managed))
            {
                item.mark(Status::Disabled, "Hook execution is disabled by the settings for this scope.");
            }
            if item.kind == Kind::Server
                && item.harness == Harness::Claude
                && item.scope != Scope::Managed
                && (item.status.available() || item.status == Status::Unknown)
            {
                if exclusive {
                    item.mark(
                        Status::Disabled,
                        "The organization’s managed-mcp.json replaces user, project and plugin servers.",
                    );
                } else if self.claude_policy.get("deniedMcpServers").and_then(Value::as_array).is_some_and(
                    |a| a.iter().any(|v| v.get("serverName").and_then(Value::as_str) == Some(&item.name)),
                ) {
                    item.mark(Status::Disabled, "A managed deniedMcpServers rule blocks this server name.");
                } else if self
                    .claude_policy
                    .get("allowedMcpServers")
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.is_empty())
                {
                    item.mark(Status::Disabled, "The managed server allowlist is empty.");
                }
            }
            if item.kind == Kind::Server
                && item.harness == Harness::Claude
                && item.scope.project()
                && item.scope != Scope::Local
                && item.status == Status::Active
            {
                let contains = |key| {
                    self.claude
                        .get(key)
                        .and_then(Value::as_array)
                        .is_some_and(|a| a.iter().any(|v| v == &item.name))
                };
                if contains("disabledMcpjsonServers") {
                    item.mark(Status::Disabled, "Blocked by disabledMcpjsonServers.");
                } else if !contains("enabledMcpjsonServers")
                    && self.claude.get("enableAllProjectMcpServers").and_then(Value::as_bool) != Some(true)
                {
                    item.mark(
                        Status::Conditional,
                        "Interactive Claude Code may require project MCP approval.",
                    );
                }
            }
            if !matches!(item.status, Status::Active | Status::Disabled | Status::Conditional)
                || matches!(item.scope, Scope::Profile | Scope::Nested | Scope::Plugin)
                || !matches!(item.kind, Kind::Setting | Kind::Server | Kind::Plugin | Kind::Agent)
                || (item.key.is_empty() && item.kind != Kind::Agent)
                || (item.scope == Scope::Managed
                    && item.harness == Harness::Codex
                    && fname(&item.source) == "requirements.toml")
            {
                continue;
            }
            if item.harness == Harness::Claude
                && item.kind == Kind::Setting
                && (item.preview.starts_with('[') || item.key.iter().any(|p| matches!(p, Index(_))))
                && item.name != "fallbackModel"
            {
                item.reasons.push("List entries from the applicable settings files are combined.".into());
                continue;
            }
            groups.entry((item.harness, item.kind, item.name.clone())).or_default().push(i);
        }
        for indices in groups.values_mut().filter(|g| g.len() > 1) {
            indices.sort_by_key(|i| self.result.items[*i].rank);
            let winner = indices.pop().unwrap();
            let top = &self.result.items[winner];
            let message = format!("Higher priority definition in {}.", self.paths.pretty(&top.source));
            let rank = top.rank;
            for i in indices {
                let item = &mut self.result.items[*i];
                if item.rank == rank {
                    continue;
                }
                if item.harness == Harness::Codex
                    && matches!(item.kind, Kind::Server | Kind::Agent | Kind::Plugin)
                {
                    item.reasons.push(format!("Fields merge with higher-priority tables. {message}"));
                } else {
                    item.mark(Status::Shadowed, message.clone());
                }
            }
        }
        let inactive_parents = self
            .result
            .items
            .iter()
            .filter(|item| {
                item.harness == Harness::Claude
                    && matches!(item.kind, Kind::Skill | Kind::Agent | Kind::Command)
                    && !item.status.available()
            })
            .map(|item| (item.source.clone(), item.status))
            .collect::<HashMap<_, _>>();
        for hook in self
            .result
            .items
            .iter_mut()
            .filter(|item| item.kind == Kind::Hook && item.harness == Harness::Claude)
        {
            if let Some(status) = inactive_parents.get(&hook.source) {
                hook.mark(*status, "Its containing skill, command or agent is unavailable.");
            }
        }
    }
}
