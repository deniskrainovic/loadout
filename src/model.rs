use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

macro_rules! labels {
    ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
        }
    };
}

labels!(Harness { Claude => "Claude Code", Codex => "Codex" });
labels!(Kind {
    Skill => "Skills", Setting => "Settings", Instruction => "Instructions",
    Rule => "Rules", Agent => "Agents", Command => "Commands", Hook => "Hooks",
    Server => "MCP servers", Plugin => "Plugins", Style => "Output styles",
    Config => "Config files"
});
labels!(Scope {
    Workspace => "Workspace", Local => "Local", Parent => "Inherited",
    Nested => "Subfolder", User => "Global", Plugin => "Plugin",
    Profile => "Profile", Managed => "Managed", System => "System", Synced => "Synced"
});
labels!(Status {
    Active => "Active", Conditional => "Conditional", OnDemand => "On demand",
    Unknown => "Unverified", Disabled => "Disabled", Shadowed => "Overridden",
    Duplicate => "Duplicate", Invalid => "Invalid", Inactive => "Inactive",
});
labels!(Invocation {
    Both => "User + agent", User => "User only", Agent => "Agent only", Neither => "Neither"
});

impl Invocation {
    pub fn from_flags(user: bool, agent: bool) -> Self {
        match (user, agent) {
            (true, true) => Self::Both,
            (true, false) => Self::User,
            (false, true) => Self::Agent,
            _ => Self::Neither,
        }
    }
    pub fn user(self) -> bool {
        matches!(self, Self::Both | Self::User)
    }
    pub fn agent(self) -> bool {
        matches!(self, Self::Both | Self::Agent)
    }
}

impl Status {
    pub fn available(self) -> bool {
        matches!(self, Self::Active | Self::Conditional | Self::OnDemand)
    }
}

impl Scope {
    pub fn project(self) -> bool {
        matches!(self, Self::Workspace | Self::Local | Self::Parent | Self::Nested)
    }
    pub fn protected(self) -> bool {
        matches!(self, Self::Managed | Self::System | Self::Plugin | Self::Synced)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Part {
    Key(String),
    Index(usize),
}
pub(crate) type KeyPath = Vec<Part>;

pub(crate) fn key_label(parts: &[Part]) -> String {
    let mut result = String::new();
    for part in parts {
        match part {
            Part::Key(key) => {
                if !result.is_empty() {
                    result.push('.');
                }
                result.push_str(key);
            }
            Part::Index(i) => result.push_str(&format!("[{i}]")),
        }
    }
    result
}

#[derive(Debug, Clone)]
pub(crate) enum Change {
    Move(PathBuf),
    Property(KeyPath),
}

#[derive(Debug, Clone)]
pub(crate) struct Action {
    pub change: Change,
    pub source_hash: blake3::Hash,
    pub link_to: Option<PathBuf>,
}

/// A definition, config value or complete configuration document.
#[derive(Debug, Clone)]
pub struct Item {
    pub harness: Harness,
    pub kind: Kind,
    pub scope: Scope,
    pub status: Status,
    pub invocation: Option<Invocation>,
    pub name: String,
    pub summary: String,
    pub source: PathBuf,
    pub canonical: PathBuf,
    pub preview: Arc<str>,
    pub facts: Vec<(String, String)>,
    pub reasons: Vec<String>,
    pub locked: Option<String>,
    pub workspace: Option<PathBuf>,
    /// Full marketplace-qualified provider, if the definition is installed by a plugin.
    pub plugin_id: Option<String>,
    /// An adjacent Codex agents/openai.yaml document, attached to its skill.
    pub metadata: Option<Box<Item>>,
    /// Config entries responsible for this definition’s availability.
    pub(crate) controls: Vec<String>,
    pub(crate) managed_access: bool,
    pub(crate) base_user_invocable: bool,
    pub(crate) codex_path_rule: Option<usize>,
    pub(crate) action: Option<Action>,
    pub(crate) key: KeyPath,
    pub(crate) rank: i32,
}
impl Item {
    pub(crate) fn from_file(
        harness: Harness,
        kind: Kind,
        scope: Scope,
        path: &Path,
        title: impl Into<String>,
        content: &str,
    ) -> Self {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let mut item = Self {
            harness,
            kind,
            scope,
            status: Status::Active,
            invocation: None,
            name: title.into(),
            summary: String::new(),
            source: path.to_owned(),
            canonical,
            preview: Arc::from(content),
            facts: Vec::new(),
            reasons: Vec::new(),
            locked: None,
            workspace: None,
            plugin_id: None,
            metadata: None,
            controls: vec![],
            managed_access: false,
            base_user_invocable: true,
            codex_path_rule: None,
            key: vec![],
            rank: 0,
            action: None,
        };
        item.change(Change::Move(path.to_path_buf()), blake3::hash(content.as_bytes()));
        item
    }

    pub(crate) fn change(&mut self, change: Change, source_hash: blake3::Hash) {
        let reason = match self.scope {
            Scope::Managed => Some("This file is managed by your organization."),
            Scope::System => Some("This file is supplied by the harness or operating system."),
            Scope::Plugin => Some("This file belongs to a plugin. Manage its configuration in Plugins."),
            Scope::Synced => Some("This copy is managed by account sync."),
            _ => None,
        };
        if let Some(reason) = reason {
            self.lock(reason);
            return;
        }
        let target = match &change {
            Change::Move(path) => path,
            Change::Property(_) => &self.source,
        };
        if target.to_str().is_none() {
            self.lock("This path cannot be saved in the recovery journal.");
            return;
        }
        let link_to = target.read_link().ok();
        if matches!(change, Change::Property(_)) && link_to.is_some() {
            self.lock("This settings file is linked. Open the original to edit its keys.");
            return;
        }
        // A link in the final component is a removable link. An intervening
        // directory link could silently turn a deletion into one outside this tree.
        if target.parent().is_none_or(|p| p.canonicalize().as_deref().ok() != Some(p)) {
            self.lock("A parent folder is linked or inaccessible. Manage the original location instead.");
            return;
        }
        self.locked = None;
        self.action = Some(Action { change, source_hash, link_to });
    }

    pub(crate) fn lock(&mut self, why: impl Into<String>) {
        self.action = None;
        self.locked = Some(why.into());
    }
    pub(crate) fn mark(&mut self, status: Status, why: impl Into<String>) {
        self.status = status;
        self.reasons.push(why.into());
    }
    pub(crate) fn fact(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.facts.push((key.into(), value.into()));
    }
    pub fn can_delete(&self) -> bool {
        self.action.is_some()
    }
    pub fn is_link(&self) -> bool {
        self.source != self.canonical || self.deletes_link()
    }
    pub fn deletes_link(&self) -> bool {
        self.action.as_ref().is_some_and(|a| a.link_to.is_some())
    }
    pub fn property(&self) -> Option<String> {
        (!self.key.is_empty()).then(|| key_label(&self.key))
    }
    pub fn target(&self) -> &Path {
        match self.action.as_ref().map(|a| &a.change) {
            Some(Change::Move(path)) => path,
            _ => &self.source,
        }
    }
    pub fn deletion_label(&self) -> &'static str {
        if self.deletes_link() {
            "Remove link"
        } else if !self.key.is_empty() {
            match self.kind {
                Kind::Hook => "Delete hook",
                Kind::Server => "Delete server",
                Kind::Plugin => "Delete plugin setting",
                Kind::Agent => "Delete agent",
                _ => "Delete setting",
            }
        } else if self.target() != self.source {
            "Delete skill"
        } else {
            "Delete file"
        }
    }
    pub fn display_command(&self) -> Option<String> {
        matches!(self.kind, Kind::Skill | Kind::Command).then(|| {
            format!(
                "{}{}",
                if self.harness == Harness::Claude || self.kind == Kind::Command { "/" } else { "$" },
                self.name
            )
        })
    }
}

/// Includes absent locations so the user can see what was checked.
#[derive(Debug, Clone)]
pub struct Location {
    pub harness: Harness,
    pub scope: Scope,
    pub path: PathBuf,
    pub exists: bool,
    pub note: String,
}

#[derive(Debug, Default)]
pub struct Inventory {
    pub items: Vec<Item>,
    pub locations: Vec<Location>,
    pub warnings: Vec<String>,
    pub folder: Option<PathBuf>,
    pub codex_trust: Option<String>,
    pub git_root: Option<PathBuf>,
    pub codex_root: Option<PathBuf>,
    pub(crate) claude_local: Option<PathBuf>,
}

/// A reviewed cross-harness removal. Constructed only from an inventory,
/// independently of which harness, search, or availability filter is visible.
pub struct SkillRemoval<'a> {
    items: Vec<&'a Item>,
}

impl<'a> SkillRemoval<'a> {
    pub fn items(&self) -> &[&'a Item] {
        &self.items
    }
}

impl Inventory {
    /// Two independent installations can share a name, while two links to
    /// one skill may have different names. Match names only in the same
    /// global or workspace layer, then include aliases of those documents.
    pub fn skill_removal(&self, index: usize) -> Option<SkillRemoval<'_>> {
        let selected = self.items.get(index)?;
        let eligible = |item: &Item| item.kind == Kind::Skill && item.can_delete() && !item.scope.protected();
        if !eligible(selected) {
            return None;
        }
        let same_scope = |item: &Item| {
            (selected.scope == Scope::User && item.scope == Scope::User)
                || (selected.scope.project()
                    && item.scope.project()
                    && selected.workspace.is_some()
                    && selected.workspace == item.workspace)
        };
        let documents: HashSet<_> = std::iter::once(&selected.canonical)
            .chain(
                self.items
                    .iter()
                    .filter(|item| eligible(item) && item.name == selected.name && same_scope(item))
                    .map(|item| &item.canonical),
            )
            .collect();
        let mut targets = HashSet::new();
        let items: Vec<_> = std::iter::once(selected)
            .chain(&self.items)
            .filter(|item| {
                eligible(item) && documents.contains(&item.canonical) && targets.insert(item.target())
            })
            .collect();
        items.iter().any(|item| item.harness != selected.harness).then_some(SkillRemoval { items })
    }

    pub fn related(&self, index: usize) -> impl Iterator<Item = (usize, &Item)> {
        let selected = &self.items[index];
        self.items.iter().enumerate().filter(move |(i, other)| {
            *i != index
                && ((selected.kind != Kind::Config
                    && selected.canonical == other.canonical
                    && (selected.key == other.key
                        || other.kind == Kind::Config
                        || selected.harness == other.harness
                            && matches!(
                                (selected.kind, other.kind),
                                (Kind::Hook, Kind::Skill | Kind::Command | Kind::Agent)
                                    | (Kind::Skill | Kind::Command | Kind::Agent, Kind::Hook)
                            )))
                    || (selected.harness == other.harness
                        && ((other.kind == Kind::Setting && selected.controls.contains(&other.name))
                            || (selected.kind == Kind::Setting && other.controls.contains(&selected.name))))
                    || (selected.kind == other.kind
                        && selected.name == other.name
                        && (selected.harness == other.harness || selected.kind == Kind::Skill)))
        })
    }
}
