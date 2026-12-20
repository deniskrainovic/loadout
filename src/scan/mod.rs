//! Discovery deliberately separates a file existing from it being effective.
//! Definitions carry the paths used to load them, even if they are symlinks.
mod claude;
mod codex;
mod config;
mod plugins;
mod skills;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use walkdir::WalkDir;

use crate::model::*;
use crate::settings::{self, compact};

const MAX_FILE: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Locations {
    pub home: PathBuf,
    pub claude: PathBuf,
    pub claude_state: PathBuf,
    pub codex: PathBuf,
    pub claude_managed: PathBuf,
    pub codex_system: PathBuf,
    pub history: PathBuf,
    pub previous_history: PathBuf,
    pub usage_cache: PathBuf,
    confined: bool,
}
impl Locations {
    pub fn discover() -> Result<Self> {
        let home = dirs::home_dir().context("Cannot locate your home directory")?;
        let mut paths = Self::for_home(&home);
        paths.confined = false;
        if let Some(dir) = env_path("CLAUDE_CONFIG_DIR") {
            paths.claude_state = dir.join(".claude.json");
            paths.claude = dir;
        }
        if let Some(dir) = env_path("CODEX_HOME") {
            paths.codex = dir;
        }
        paths.claude_managed = PathBuf::from(if cfg!(target_os = "macos") {
            "/Library/Application Support/ClaudeCode"
        } else if cfg!(windows) {
            r"C:\Program Files\ClaudeCode"
        } else {
            "/etc/claude-code"
        });
        paths.codex_system =
            PathBuf::from(if cfg!(windows) { r"C:\ProgramData\OpenAI\Codex" } else { "/etc/codex" });
        let data = dirs::data_local_dir().context("Cannot locate application data")?;
        paths.history = data.join(crate::APP_NAME).join("History");
        paths.previous_history = data.join("Agent Atlas").join("History");
        paths.usage_cache = dirs::cache_dir().unwrap_or(data).join(crate::APP_NAME).join("Usage");
        Ok(paths)
    }

    /// A self-contained home for tests and the example workspace. Even the
    /// simulated system locations and the undo journal stay under this root.
    pub fn for_home(home: &Path) -> Self {
        let home = home.canonicalize().unwrap_or_else(|_| home.to_owned());
        Self {
            claude: home.join(".claude"),
            claude_state: home.join(".claude.json"),
            codex: home.join(".codex"),
            claude_managed: home.join("system/claude-code"),
            codex_system: home.join("system/codex"),
            history: home.join(".loadout-history"),
            previous_history: home.join(".atlas-history"),
            usage_cache: home.join(".loadout-cache"),
            home,
            confined: true,
        }
    }
    fn in_bounds(&self, p: &Path) -> bool {
        !self.confined || p.starts_with(&self.home)
    }
    pub fn pretty(&self, path: &Path) -> String {
        if let Ok(rel) = path.strip_prefix(&self.home) {
            if rel.as_os_str().is_empty() {
                return "~".into();
            }
            format!("~/{}", rel.display())
        } else {
            path.display().to_string()
        }
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os(name).filter(|s| !s.is_empty())?);
    std::path::absolute(path).ok()
}

fn directory_chain(dir: &Path, root: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    for ancestor in dir.ancestors() {
        result.push(ancestor.to_owned());
        if ancestor == root {
            break;
        }
    }
    result.reverse();
    result
}

fn find_root(dir: &Path, markers: &[String]) -> PathBuf {
    dir.ancestors()
        .find(|ancestor| markers.iter().any(|marker| simple_name(marker) && ancestor.join(marker).exists()))
        .unwrap_or(dir)
        .to_owned()
}

fn simple_name(s: &str) -> bool {
    let mut parts = Path::new(s).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

fn children(path: &Path) -> Vec<PathBuf> {
    let mut entries: Vec<_> = fs::read_dir(path).into_iter().flatten().flatten().map(|d| d.path()).collect();
    entries.sort();
    entries
}

fn fname(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn read(path: &Path) -> Result<String> {
    let info = path.metadata()?;
    ensure!(info.is_file(), "Not a regular file");
    ensure!(info.len() <= MAX_FILE, "Larger than 8 MiB");
    let mut content = String::new();
    fs::File::open(path)?.take(MAX_FILE + 1).read_to_string(&mut content)?;
    ensure!(content.len() as u64 <= MAX_FILE, "Larger than 8 MiB");
    Ok(content)
}

#[derive(Clone, Copy)]
struct Layer {
    harness: Harness,
    scope: Scope,
    status: Status,
    note: &'static str,
    rank: i32,
}
impl Layer {
    fn new(harness: Harness, scope: Scope, note: &'static str) -> Self {
        Self { harness, scope, status: Status::Active, note, rank: 0 }
    }
    fn with(mut self, status: Status) -> Self {
        self.status = status;
        self
    }
    fn ranked(mut self, rank: i32) -> Self {
        self.rank = rank;
        self
    }
    fn apply(self, item: &mut Item) {
        item.rank = self.rank;
        item.mark(self.status, self.note);
    }
}

struct Scanner<'a> {
    paths: &'a Locations,
    result: Inventory,
    nested: Vec<PathBuf>,
    skill_plugins: Vec<(PathBuf, Layer)>,
    claude: Value,
    claude_user: Value,
    claude_policy: Value,
    codex: Value,
    codex_user: Value,
    codex_namespaces: HashMap<PathBuf, Option<(String, PathBuf)>>,
    visited: HashSet<(Harness, PathBuf)>,
}

pub fn scan(paths: &Locations, folder: Option<&Path>) -> Result<Inventory> {
    let folder = folder
        .map(|p| {
            let path = p.canonicalize().with_context(|| format!("Cannot open {}", p.display()))?;
            ensure!(path.is_dir(), "{} is not a folder", path.display());
            ensure!(paths.in_bounds(&path), "This folder is outside the isolated home.");
            Ok::<_, anyhow::Error>(path)
        })
        .transpose()?;
    let git_root = folder.as_ref().and_then(|dir| {
        dir.ancestors()
            .take_while(|p| paths.in_bounds(p))
            .find(|p| p.join(".git").exists())
            .map(Path::to_owned)
    });
    let mut scanner = Scanner {
        paths,
        result: Inventory { folder, git_root, ..Default::default() },
        nested: Vec::new(),
        skill_plugins: Vec::new(),
        claude: json!({}),
        claude_user: json!({}),
        claude_policy: json!({}),
        codex: json!({}),
        codex_user: json!({}),
        codex_namespaces: HashMap::new(),
        visited: HashSet::new(),
    };
    scanner.discover_subfolders();
    scanner.scan_claude();
    scanner.scan_codex();
    scanner.scan_plugins();
    scanner.resolve_skills();
    scanner.resolve_config();
    scanner.result.warnings.sort();
    scanner.result.warnings.dedup();
    Ok(scanner.result)
}

impl Scanner<'_> {
    fn location(&mut self, layer: Layer, path: &Path) -> bool {
        if !self.paths.in_bounds(path) {
            return false;
        }
        let exists = match fs::metadata(path) {
            Ok(_) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => false,
            Err(e) => {
                self.warn(path, &e);
                false
            }
        };
        if (layer.scope != Scope::Nested || exists) && self.visited.insert((layer.harness, path.to_owned())) {
            self.result.locations.push(Location {
                harness: layer.harness,
                scope: layer.scope,
                path: path.to_owned(),
                note: layer.note.into(),
                exists,
            });
        }
        exists
    }
    fn warn(&mut self, path: &Path, error: &dyn std::fmt::Display) {
        self.result.warnings.push(format!("{} — {}", self.paths.pretty(path), error));
    }
    fn text(&mut self, path: &Path) -> Option<String> {
        match read(path) {
            Ok(text) => Some(text),
            Err(err) => {
                self.warn(path, &err);
                None
            }
        }
    }
    fn push(&mut self, mut item: Item) {
        if !self.paths.in_bounds(&item.source) || !self.paths.in_bounds(&item.canonical) {
            item.lock("This file is outside the demo or test folder.");
        }
        if item.scope.project() && item.workspace.is_none() {
            item.workspace = match item.scope {
                Scope::Nested | Scope::Parent => {
                    let path = item
                        .source
                        .ancestors()
                        .find(|p| {
                            matches!(
                                p.file_name().and_then(|n| n.to_str()),
                                Some(".agents" | ".claude" | ".codex")
                            )
                        })
                        .unwrap_or(&item.source);
                    path.parent().map(Path::to_owned)
                }
                _ => self.result.folder.clone(),
            };
        }
        self.result.items.push(item);
    }

    fn discover_subfolders(&mut self) {
        let Some(dir) = self.result.folder.clone() else { return };
        if dir.parent().is_none()
            || dir == self.paths.home
            || dir == self.paths.codex
            || dir == self.paths.claude
        {
            self.result.warnings.push("Subfolder discovery is skipped at the home, harness and filesystem roots. Open a project folder to include its subfolders.".into());
            return;
        }
        let mut found = BTreeSet::new();
        let mut walker = WalkDir::new(&dir).min_depth(1).max_depth(32).sort_by_file_name().into_iter();
        let mut count = 0;
        while let Some(next) = walker.next() {
            let entry = match next {
                Ok(entry) => entry,
                Err(err) => {
                    self.result.warnings.push(err.to_string());
                    continue;
                }
            };
            count += 1;
            if count > 100_000 || found.len() >= 1_000 {
                self.result
                    .warnings
                    .push("Subfolder limit reached. Open a narrower folder to see more sources.".into());
                break;
            }
            let name = entry.file_name().to_string_lossy();
            let path = entry.path();
            if entry.depth() > 1
                && matches!(
                    name.as_ref(),
                    ".claude"
                        | ".codex"
                        | ".agents"
                        | "CLAUDE.md"
                        | "CLAUDE.local.md"
                        | "AGENTS.md"
                        | "AGENTS.override.md"
                        | ".mcp.json"
                )
                && let Some(parent) = path.parent()
            {
                found.insert(parent.to_owned());
            }
            if entry.file_type().is_dir()
                && (name.starts_with('.')
                    || matches!(
                        name.as_ref(),
                        "node_modules"
                            | "vendor"
                            | "build"
                            | "dist"
                            | "target"
                            | "out"
                            | "__pycache__"
                            | "DerivedData"
                            | "Pods"
                            | "coverage"
                    )
                    || path.join(".git").exists())
            {
                walker.skip_current_dir();
            }
        }
        self.nested = found.into_iter().collect();
    }
}
