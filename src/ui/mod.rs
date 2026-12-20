mod activity;
mod art;
mod browser;
pub(crate) mod demo;
mod detail;
mod dialogs;
mod navigation;
mod other;
mod source;
mod style;
#[cfg(test)]
mod tests;
mod traversal;
use traversal::{Bookmark, Collection, Group, Identity};

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agent_workspace::{
    access::{AccessControl, Mode},
    history::{Entry, History},
    *,
};
use anyhow::Result;
use rune::{
    AppSpec, Color, ColorScheme, Cursor, Cx, El, FileDialogOptions, Key, KeyEvent, Latest, ScrollSpec,
    TextEdit, Titlebar, Tx, col, el, icon, row, spacer, text, text_input,
};
use rune_theme_opencode::icons as ic;
use style::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Library(Kind),
    Contents,
    Sources,
    History,
}
impl Page {
    fn browsable(self) -> bool {
        matches!(self, Self::Library(_) | Self::Contents)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Details,
    Usage,
    Source,
    Metadata,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Visibility {
    #[default]
    All,
    Available,
    Inactive,
    Linked,
    Invalid,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Origin {
    #[default]
    All,
    Project,
    Global,
    Plugins,
    Managed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Filters {
    access: Option<Invocation>,
    visibility: Visibility,
    origin: Origin,
}
#[derive(Clone, Debug)]
enum Dialog {
    Delete(usize),
    DeleteAll(usize),
    Access { index: usize, mode: Mode },
    Filters,
    Learn,
    Warnings,
    Switch,
}
struct Notice {
    body: String,
    error: bool,
    undo: Option<String>,
    until: f64,
}

struct Snapshot {
    inventory: Inventory,
    history: Vec<Entry>,
}

// A scan of Global has no folder, but is still an in-flight request.
struct ScanRequest {
    folder: Option<PathBuf>,
}

impl Snapshot {
    fn read(paths: &Locations, folder: Option<&Path>) -> Result<Self> {
        let mut inventory = scan(paths, folder)?;
        let history =
            History::for_app(paths).entries_with_warnings(&mut inventory.warnings).unwrap_or_else(|e| {
                inventory.warnings.push(format!("Could not read the recovery journal. {e}"));
                vec![]
            });
        Ok(Self { inventory, history })
    }
}

struct State {
    paths: Locations,
    inventory: Inventory,
    pairs: Vec<Option<usize>>,
    history: Vec<Entry>,
    loader: Latest<Result<Snapshot>>,
    usage: activity::Usage,
    background: bool,
    pending_scan: Option<ScanRequest>,
    demo: Option<tempfile::TempDir>,
    recent: Vec<PathBuf>,
    collection: Option<Collection>,
    trail: Vec<Bookmark>,
    page: Page,
    harness: Option<Harness>,
    selected: Option<usize>,
    selected_history: Option<String>,
    query: TextEdit,
    last_query: String,
    collapsed: BTreeSet<Group>,
    show_missing: BTreeSet<Harness>,
    filters: Filters,
    tab: Tab,
    source_cache: std::cell::RefCell<source::Cache>,
    dialog: Option<Dialog>,
    notice: Option<Notice>,
    now: f64,
    appearance: Option<bool>,
    sidebar: bool,
    dragging: bool,
    pending_selection: Option<Identity>,
}

impl State {
    fn new(
        paths: Locations,
        folder: Option<PathBuf>,
        demo: Option<tempfile::TempDir>,
        background: bool,
    ) -> Result<Self> {
        let Snapshot { inventory, history } = if background {
            let mut inventory = Inventory::default();
            inventory.folder = folder.clone();
            Snapshot { inventory, history: vec![] }
        } else {
            Snapshot::read(&paths, folder.as_deref())?
        };
        let mut s = Self {
            usage: activity::Usage::new(&paths, background),
            paths,
            inventory,
            pairs: vec![],
            history,
            loader: Latest::default(),
            pending_scan: background.then(|| ScanRequest { folder: folder.clone() }),
            background,
            demo,
            recent: if background { vec![] } else { folder.into_iter().collect() },
            collection: None,
            trail: vec![],
            page: Page::Library(Kind::Skill),
            harness: None,
            selected: None,
            selected_history: None,
            query: TextEdit::new(""),
            last_query: String::new(),
            collapsed: BTreeSet::new(),
            show_missing: BTreeSet::new(),
            filters: Filters::default(),
            tab: Tab::Details,
            source_cache: Default::default(),
            dialog: None,
            notice: None,
            now: 0.,
            appearance: None,
            sidebar: true,
            dragging: false,
            pending_selection: None,
        };
        s.sort();
        Ok(s)
    }

    fn sort(&mut self) {
        self.inventory.items.sort_by_cached_key(|item| {
            (
                item.scope,
                !item.status.available(),
                item.name.to_lowercase(),
                item.harness,
                item.source.clone(),
            )
        });
        // Keep two independently actionable definitions behind a single row
        // only if both harnesses resolve the very same skill document.
        self.pairs = vec![None; self.inventory.items.len()];
        let mut aliases = std::collections::HashMap::new();
        for (i, item) in self.inventory.items.iter().enumerate() {
            if item.kind != Kind::Skill || !item.status.available() {
                continue;
            }
            let key = (&item.canonical, &item.name, item.scope);
            if let Some(j) = aliases.remove(&key) {
                let older: &Item = &self.inventory.items[j];
                if older.harness != item.harness {
                    self.pairs[i] = Some(j);
                    self.pairs[j] = Some(i);
                }
            } else {
                aliases.insert(key, i);
            }
        }
        self.usage.rematch(&self.inventory);
    }

    fn matches_harness(&self, h: Harness) -> bool {
        self.harness.is_none_or(|selected| selected == h)
    }
    fn count(&self, kind: Kind) -> usize {
        self.inventory
            .items
            .iter()
            .enumerate()
            .filter(|(i, item)| {
                item.kind == kind
                    && self.matches_harness(item.harness)
                    && (self.harness.is_some() || self.pairs[*i].is_none_or(|j| *i < j))
            })
            .count()
    }
    fn matches_filter(&self, item: &Item) -> bool {
        let f = self.filters;
        let origin = match f.origin {
            Origin::All => true,
            Origin::Project => item.workspace.is_some() || item.scope.project(),
            Origin::Global => matches!(item.scope, Scope::User | Scope::Profile | Scope::Synced),
            Origin::Plugins => item.scope == Scope::Plugin,
            Origin::Managed => matches!(item.scope, Scope::Managed | Scope::System),
        };
        let status = match f.visibility {
            Visibility::All => true,
            Visibility::Available => item.status.available(),
            Visibility::Inactive => !item.status.available(),
            Visibility::Linked => item.is_link(),
            Visibility::Invalid => item.status == Status::Invalid,
        };
        origin && status && f.access.is_none_or(|inv| item.invocation == Some(inv) && item.status.available())
    }

    fn includes(&self, index: usize, needle: &str) -> bool {
        let item = &self.inventory.items[index];
        self.matches_harness(item.harness)
            && self.matches_filter(item)
            && self.collection.as_ref().is_none_or(|c| c.contains(item))
            && (needle.is_empty()
                || item.name.to_lowercase().contains(needle)
                || item.summary.to_lowercase().contains(needle)
                || item.source.to_string_lossy().to_lowercase().contains(needle)
                || self.paths.pretty(&item.source).to_lowercase().contains(needle)
                || item.canonical != item.source
                    && self.paths.pretty(&item.canonical).to_lowercase().contains(needle)
                || item.property().is_some_and(|key| key.to_lowercase().contains(needle))
                || item.harness.label().to_lowercase().contains(needle)
                || item.scope.label().to_lowercase().contains(needle))
    }

    fn history_indices(&self) -> Vec<usize> {
        let query = self.query.text.trim().to_lowercase();
        self.history
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.originals().any(|o| self.matches_harness(o.harness))
                    && (query.is_empty()
                        || entry.originals().any(|o| {
                            o.title.to_lowercase().contains(&query)
                                || o.harness.label().to_lowercase().contains(&query)
                                || o.scope.label().to_lowercase().contains(&query)
                                || o.target.to_string_lossy().to_lowercase().contains(&query)
                                || self.paths.pretty(&o.target).to_lowercase().contains(&query)
                        })
                        || entry.kind.label().to_lowercase().contains(&query)
                        || entry.property.as_ref().is_some_and(|k| k.to_lowercase().contains(&query))
                        || entry
                            .skill
                            .as_ref()
                            .is_some_and(|p| self.paths.pretty(p).to_lowercase().contains(&query)))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn history_position(&self, indices: &[usize]) -> usize {
        self.selected_history
            .as_ref()
            .and_then(|id| indices.iter().position(|&i| self.history[i].id == *id))
            .unwrap_or(0)
    }

    fn step_history(&mut self, delta: isize, tx: &mut Tx) {
        let indices = self.history_indices();
        if indices.is_empty() {
            return;
        }
        let pos = self.history_position(&indices).saturating_add_signed(delta).min(indices.len() - 1);
        let id = self.history[indices[pos]].id.clone();
        tx.scroll_into_view(format!("entry-{id}"));
        tx.scroll_to_instant("history-detail", 0., 0.);
        self.selected_history = Some(id);
    }
    fn peer(&self, i: usize) -> Option<usize> {
        let j = self.pairs[i]?;
        let query = self.query.text.trim().to_lowercase();
        self.includes(j, query.trim_start_matches(['/', '$'])).then_some(j)
    }
    fn row_id(&self, i: usize) -> usize {
        self.peer(i).map_or(i, |j| i.min(j))
    }
    fn results(&self) -> Vec<usize> {
        if !self.page.browsable() {
            return vec![];
        }
        let query = self.query.text.trim().to_lowercase();
        let needle = query.trim_start_matches(['/', '$']);
        let mut rows: Vec<_> = self
            .inventory
            .items
            .iter()
            .enumerate()
            .filter(|(i, item)| {
                (self.page == Page::Contents || self.page == Page::Library(item.kind))
                    && self.includes(*i, needle)
                    && self.pairs[*i].is_none_or(|j| j > *i || !self.includes(j, needle))
            })
            .map(|(i, _)| i)
            .collect();
        if self.page == Page::Contents {
            rows.sort_by_key(|i| self.group(*i));
        }
        rows
    }
    fn current(&self, results: &[usize]) -> Option<usize> {
        let shown = |i: &usize| !self.collapsed.contains(&self.group(*i));
        self.selected
            .filter(|i| shown(i) && results.iter().any(|r| r == i || self.peer(*r) == Some(*i)))
            .or_else(|| results.iter().copied().find(shown))
    }
    fn journal(&self) -> History {
        History::for_app(&self.paths)
    }

    fn scanning(&self) -> bool {
        self.pending_scan.is_some()
    }

    fn saved_change(&mut self, entry: Entry, message: String, tx: &mut Tx) {
        // Make Undo usable immediately, even while rescanning a large workspace.
        self.inform(message, false, Some(entry.id.clone()), tx);
        self.history.insert(0, entry);
        self.refresh(tx);
    }

    fn inform(&mut self, body: impl Into<String>, error: bool, undo: Option<String>, tx: &mut Tx) {
        let body = body.into();
        let ttl = if error {
            60.0
        } else if undo.is_some() {
            9.0
        } else {
            3.0
        };
        tx.wake_after(Duration::from_secs_f64(ttl));
        tx.announce(body.clone(), rune::LiveRegion::Polite);
        self.notice = Some(Notice { body, error, undo, until: self.now + ttl });
    }
    fn clear_criteria(&mut self) {
        self.query.replace_text("");
        self.last_query.clear();
        self.filters = Filters::default();
        self.collapsed.clear();
    }
    fn reset_filter(&mut self, tx: &mut Tx) {
        self.clear_criteria();
        self.reset_position(tx);
    }
    fn reset_position(&mut self, tx: &mut Tx) {
        tx.instant();
        self.selected = None;
        self.selected_history = None;
        self.tab = Tab::Details;
        self.usage.clear_selection();
        tx.scroll_to_instant("results", 0., 0.);
        tx.scroll_to_instant("details", 0., 0.);
    }
    fn navigate(&mut self, page: Page, tx: &mut Tx) {
        self.page = page;
        self.trail.clear();
        self.collection = None;
        self.dialog = None;
        self.reset_filter(tx);
    }
    fn choose_harness(&mut self, harness: Option<Harness>, tx: &mut Tx) {
        let usage = if self.tab == Tab::Usage {
            self.current(&self.results()).and_then(|i| {
                [Some(i), self.pairs[i]].into_iter().flatten().find(|&j| {
                    let item = &self.inventory.items[j];
                    item.kind == Kind::Skill && harness.is_none_or(|h| h == item.harness)
                })
            })
        } else {
            None
        };
        self.harness = harness;
        let page = match self.page {
            Page::Contents => Page::Library(Kind::Skill),
            page => page,
        };
        let Some(i) = usage else {
            self.navigate(page, tx);
            return;
        };
        // Keep the search and date filter when comparing a shared skill across
        // harnesses. Leave a collection if it excludes the other definition.
        let selection = self.usage.selection;
        let query = self.query.text.trim().to_lowercase();
        if self.page != page || !self.includes(i, query.trim_start_matches(['/', '$'])) {
            self.navigate(page, tx);
        }
        self.tab = Tab::Usage;
        self.select(i, tx);
        self.usage.selection = selection;
        tx.scroll_into_view(format!("item-{}", self.row_id(i)));
    }
    fn select(&mut self, index: usize, tx: &mut Tx) {
        tx.instant();
        self.usage.clear_selection();
        if self.tab == Tab::Usage && self.inventory.items[index].kind != Kind::Skill {
            self.tab = Tab::Details;
        }
        self.selected = Some(index);
        tx.scroll_to_instant("details", 0., 0.);
    }
    fn jump(&mut self, index: usize, tx: &mut Tx) {
        let item = &self.inventory.items[index];
        let (harness, kind) = (item.harness, item.kind);
        self.remember();
        if !self.matches_harness(harness) {
            self.harness = None;
        }
        self.page = Page::Library(kind);
        self.collection = None;
        // An absolute scroll-to-top in this transaction would override
        // Rune's request to mount and reveal a distant virtual row.
        self.clear_criteria();
        self.tab = Tab::Details;
        self.select(index, tx);
        tx.scroll_into_view(format!("item-{}", self.row_id(index)));
    }
    fn step(&mut self, delta: isize, tx: &mut Tx) {
        let mut visible = self.results();
        visible.retain(|i| !self.collapsed.contains(&self.group(*i)));
        let Some(index) = self.current(&visible) else {
            return;
        };
        let pos = visible.iter().position(|i| *i == self.row_id(index)).unwrap_or_default();
        let index = visible[pos.saturating_add_signed(delta).min(visible.len() - 1)];
        self.select(index, tx);
        tx.scroll_into_view(format!("item-{}", self.row_id(index)));
    }
    fn availability(&self, i: usize) -> Option<AccessControl> {
        self.inventory.access_control(&self.paths, i)
    }

    fn set_access(&mut self, tx: &mut Tx) {
        let Some(Dialog::Access { index, mode }) = self.dialog.take() else { return };
        if self.scanning() {
            return;
        }
        let Some(control) = self.availability(index) else {
            return;
        };
        match self.journal().set_access(&control, mode) {
            Ok(entry) => {
                let message = format!("{} availability set to {}", entry.primary.title, mode.label());
                self.pending_selection = Some(Identity::of(&self.inventory.items[index]));
                self.saved_change(entry, message, tx);
            }
            Err(error) => self.inform(format!("{error:#}"), true, None, tx),
        }
    }

    fn inspected(&self, index: usize) -> &Item {
        let item = &self.inventory.items[index];
        if self.tab == Tab::Metadata
            && let Some(metadata) = &item.metadata
        {
            metadata
        } else {
            item
        }
    }

    fn active_tab(&self, index: usize) -> Tab {
        if self.tab == Tab::Metadata && self.inventory.items[index].metadata.is_none() {
            Tab::Source
        } else if self.tab == Tab::Usage && self.inventory.items[index].kind != Kind::Skill {
            Tab::Details
        } else {
            self.tab
        }
    }

    fn dialog_delete(&mut self, i: usize, tx: &mut Tx) {
        if !self.scanning() && self.inspected(i).can_delete() {
            // A confirmation must open at its final size, even if a different
            // dialog was just dismissed. Never slide the buttons under a pointer.
            tx.instant();
            tx.scroll_to_instant("dialog-scroll", 0., 0.);
            self.dialog = Some(Dialog::Delete(i));
        }
    }

    fn dialog_delete_all(&mut self, i: usize, tx: &mut Tx) {
        if !self.scanning()
            && self.active_tab(i) != Tab::Metadata
            && self.inventory.skill_removal(i).is_some()
        {
            tx.instant();
            tx.scroll_to_instant("dialog-scroll", 0., 0.);
            self.dialog = Some(Dialog::DeleteAll(i));
        }
    }

    fn change_scope(&mut self, path: Option<PathBuf>, tx: &mut Tx) {
        if self.demo.is_some()
            && path
                .as_deref()
                .is_some_and(|p| !p.canonicalize().is_ok_and(|p| p.starts_with(&self.paths.home)))
        {
            self.inform(
                "This demo is isolated. Relaunch without --demo to inspect your own folders.",
                true,
                None,
                tx,
            );
            return;
        }
        self.dialog = None;
        self.pending_selection = None;
        self.navigate(Page::Library(Kind::Skill), tx);
        self.request_scan(path, tx);
    }
    fn open_folder(&mut self, tx: &mut Tx) {
        self.dialog = None;
        if self.demo.is_some() {
            self.change_scope(Some(self.paths.home.join("Projects/orbit")), tx);
            return;
        }
        let dialog = FileDialogOptions {
            title: "Choose a workspace".into(),
            directory: self.recent.first().cloned(),
            ..Default::default()
        };
        tx.open_folder(dialog, |s: &mut State, result, tx| match result {
            Ok(Some(p)) => s.change_scope(Some(p), tx),
            Ok(None) => {}
            Err(e) => s.inform(e.0, true, None, tx),
        });
    }
    fn refresh(&mut self, tx: &mut Tx) {
        let folder = self.pending_scan.as_ref().map_or(&self.inventory.folder, |scan| &scan.folder).clone();
        if self.pending_selection.is_none() {
            self.pending_selection = self.current(&self.results()).map(|i| {
                let item = &self.inventory.items[i];
                Identity::of(item)
            });
        }
        self.request_scan(folder, tx);
    }
    fn start_scan(&self, folder: Option<PathBuf>) {
        self.loader.request((self.paths.clone(), folder), |(paths, folder)| {
            Snapshot::read(&paths, folder.as_deref())
        });
    }

    fn request_scan(&mut self, folder: Option<PathBuf>, tx: &mut Tx) {
        self.usage.refresh(&self.paths, self.background);
        if self.background {
            self.pending_scan = Some(ScanRequest { folder: folder.clone() });
            self.start_scan(folder);
        } else {
            // Inline scans keep scripted Rune renders and the disposable demo deterministic.
            self.finish_scan(Snapshot::read(&self.paths, folder.as_deref()), tx);
        }
    }

    fn finish_scan(&mut self, result: Result<Snapshot>, tx: &mut Tx) {
        self.pending_scan = None;
        self.dialog = None;
        match result {
            Ok(snapshot) => {
                self.inventory = snapshot.inventory;
                self.history = snapshot.history;
                if let Some(folder) = &self.inventory.folder {
                    self.recent.retain(|p| p != folder);
                    self.recent.insert(0, folder.clone());
                    self.recent.truncate(6);
                }
                self.sort();
                self.selected = self.pending_selection.take().and_then(|id| id.find(&self.inventory));
                if let Some(i) = self.selected {
                    tx.scroll_into_view(format!("item-{}", self.row_id(i)));
                }
                self.return_scan_focus(tx);
            }
            Err(error) => {
                self.pending_selection = None;
                self.inform(format!("{error:#}"), true, None, tx);
            }
        }
    }

    fn return_scan_focus(&self, tx: &mut Tx) {
        // After the native picker or a removal closes, the old row may no
        // longer exist. Hand focus to the current result. Rune also publishes
        // this change to accessibility clients while the window is covered.
        if tx.text_focused() {
            tx.return_focus("search", tx.focus_visible());
            return;
        }
        let target = match self.page {
            Page::Library(_) | Page::Contents => {
                self.current(&self.results()).map(|i| format!("item-{}", self.row_id(i)))
            }
            Page::History => {
                let entries = self.history_indices();
                entries.get(self.history_position(&entries)).map(|&i| format!("entry-{}", self.history[i].id))
            }
            Page::Sources => Some("refresh".into()),
        };
        tx.return_focus(target.unwrap_or_else(|| "scope".into()), tx.focus_visible());
    }

    fn confirm_delete(&mut self, tx: &mut Tx) {
        let (i, both) = match self.dialog.take() {
            Some(Dialog::Delete(i)) => (i, false),
            Some(Dialog::DeleteAll(i)) => (i, true),
            _ => return,
        };
        if self.scanning() {
            return;
        }
        let results = self.results();
        let pos = results.iter().position(|r| *r == self.row_id(i)).unwrap_or(0);
        let metadata = self.active_tab(i) == Tab::Metadata;
        let result = if both {
            let Some(plan) = self.inventory.skill_removal(i) else { return };
            self.journal().delete_skill_for_all(&plan)
        } else {
            self.journal().delete(self.inspected(i))
        };
        match result {
            Ok(entry) => {
                let next =
                    results.iter().skip(pos + 1).chain(results.iter().take(pos).rev()).copied().find(|&r| {
                        !entry
                            .originals()
                            .any(|o| self.inventory.items[r].target() == o.target && entry.property.is_none())
                    });
                self.selected = if metadata { Some(i) } else { next };
                self.tab = Tab::Details;
                let message = if both {
                    format!("{} removed from both harnesses", entry.primary.title)
                } else {
                    format!("{} moved to history", entry.primary.title)
                };
                self.saved_change(entry, message, tx);
            }
            Err(e) => self.inform(format!("{e:#}"), true, None, tx),
        }
    }
    fn undo(&mut self, id: &str, tx: &mut Tx) {
        // Restore by journal ID, independently of the visible inventory. The
        // new scan supersedes any older in-flight snapshot in Rune's Latest.
        match self.journal().undo(id) {
            Ok(entry) => {
                self.history.retain(|e| e.id != id);
                let action = if entry.is_group() {
                    "restored for both harnesses"
                } else if entry.availability.is_some() {
                    "availability restored"
                } else {
                    "restored"
                };
                self.inform(format!("{} {action}", entry.primary.title), false, None, tx);
                self.pending_selection = Some(Identity::restored(entry));
                self.refresh(tx);
            }
            Err(e) => self.inform(format!("{e:#}"), true, None, tx),
        }
    }
    fn reveal(&mut self, path: &Path, tx: &mut Tx) {
        if let Err(e) = tx.reveal_path(path) {
            self.inform(format!("Cannot reveal this path. {e}"), true, None, tx);
        }
    }
    fn copy(&mut self, value: &str, what: &str, tx: &mut Tx) {
        tx.copy(value.to_owned());
        self.inform(format!("{what} copied"), false, None, tx);
    }
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    s.now = now;
    let mut changed = false;
    if let Some(result) = s.loader.take() {
        s.finish_scan(result, tx);
        tx.instant();
        changed = true;
    }
    if s.usage.poll(&s.paths, &s.inventory) {
        tx.instant();
        changed = true;
    }
    if s.notice.as_ref().is_some_and(|n| now >= n.until) {
        s.notice = None;
        changed = true;
    }
    if s.last_query != s.query.text {
        s.last_query = s.query.text.to_string();
        s.collapsed.clear();
        s.reset_position(tx);
        changed = true;
    }
    changed
}

fn keyboard(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.dialog.is_some() {
        if event.key == Key::Escape {
            s.dialog = None;
            return true;
        }
        return false;
    }
    if event.is_command('o') {
        s.open_folder(tx);
    } else if event.is_command('r') {
        s.refresh(tx);
    } else if event.is_command('[') && !s.trail.is_empty() {
        s.back(tx);
    } else if event.is_command('f') {
        tx.focus("search", true);
    } else if event.is_command('z') && !tx.text_focused() && !event.mods.shift {
        if let Some(id) = s.history.first().map(|e| e.id.clone()) {
            s.undo(&id, tx);
        }
    } else if event.is_command('1') {
        s.choose_harness(None, tx);
    } else if event.is_command('2') {
        s.choose_harness(Some(Harness::Claude), tx);
    } else if event.is_command('3') {
        s.choose_harness(Some(Harness::Codex), tx);
    } else if matches!(event.key, Key::Up | Key::Down) && s.page.browsable() {
        s.step(if event.key == Key::Up { -1 } else { 1 }, tx);
    } else if matches!(event.key, Key::Up | Key::Down) && s.page == Page::History {
        s.step_history(if event.key == Key::Up { -1 } else { 1 }, tx);
    } else if event.key == Key::Escape
        && (!s.query.text.is_empty() || s.notice.is_some() || tx.text_focused())
    {
        if !s.query.text.is_empty() {
            s.query.replace_text("");
        } else {
            s.notice = None;
        }
        tx.blur();
    } else if matches!(event.key, Key::Delete | Key::Backspace) && !tx.text_focused() {
        if let Some(i) = s.current(&s.results()) {
            s.dialog_delete(i, tx);
        }
    } else {
        return false;
    }
    true
}

fn dropped(s: &mut State, files: &[PathBuf], tx: &mut Tx) {
    if let Some(dir) = files.first().filter(|p| p.is_dir()) {
        s.change_scope(Some(dir.clone()), tx);
    } else {
        s.inform("Drop a folder to inspect its workspace.", true, None, tx);
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (width, height) = cx.window_size();
    let t = Theme::new(s.appearance.unwrap_or_else(|| cx.system_dark()));
    let insets = cx.chrome_insets();
    let side = if s.sidebar { if width >= 1160. { 240. } else { 208. } } else { 0. };
    let inspector = ((width - side) * 0.41).clamp(325., 510.);
    let list = width - side - inspector - 2.;
    let results = s.results();
    let selected = s.current(&results);
    let mut body = row().w_full().grow(1.).min_h(0.);
    if s.sidebar {
        body = body.child(navigation::sidebar(s, t, side, height)).child(vline(t));
    }
    body = body.child(match s.page {
        _ if s.scanning() && s.inventory.locations.is_empty() => col()
            .grow(1.)
            .h_full()
            .center()
            .gap(13.)
            .child(art::Gear::Pack.draw(48.))
            .child(label("Reading workspace…", 16., 580., t.text))
            .child(label("Checking Claude Code and Codex files", 12.5, 440., t.sub)),
        Page::Library(_) | Page::Contents => row()
            .h_full()
            .grow(1.)
            .min_w(0.)
            .child(browser::list(s, t, results, selected, list))
            .child(vline(t))
            .child(detail::inspector(s, t, selected, inspector)),
        Page::History => other::history(s, t, inspector),
        Page::Sources => other::sources(s, t),
    });
    let mut root = col()
        .key("root")
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_drop_files(dropped)
        .accepts_drag(|s: &State, files| s.dialog.is_none() && files.len() == 1)
        .on_drop_hover(|s: &mut State, over, _| s.dragging = over)
        .child(navigation::titlebar(s, t, side, insets, width))
        .child(line(t))
        .child(body);
    if let Some(n) = &s.notice {
        root = root.child(dialogs::notice(t, n, width, height));
    }
    if s.dragging {
        root = root.child(dialogs::drop_zone(t));
    }
    if let Some(dialog) = &s.dialog {
        root = root.child(dialogs::overlay(s, t, dialog, width, height));
    }
    root
}

fn spec() -> AppSpec<State> {
    AppSpec {
        min_size: Some((920., 580.)),
        setup: Some(|s: &mut State, waker| {
            s.loader.set_waker(waker.clone());
            s.usage.loader.set_waker(waker);
            if let Some(scan) = &s.pending_scan {
                s.start_scan(scan.folder.clone());
                s.usage.refresh(&s.paths, true);
            }
        }),
        poll: Some(poll),
        ..AppSpec::without_init(APP_NAME, (1320., 840.), view)
    }
}

fn app(state: State) -> rune::App<State> {
    spec()
        .with_state(state)
        .titlebar(Titlebar::new(TOP))
        .on_key_capture(keyboard)
        .on_open_files(dropped)
        .strict_keys(true)
}

pub fn run(
    paths: Locations,
    folder: Option<PathBuf>,
    demo: Option<tempfile::TempDir>,
    args: Vec<String>,
) -> Result<()> {
    let background = demo.is_none() && args.is_empty();
    let state = State::new(paths, folder, demo, background)?;
    art::set_window_icon();
    app(state).args(args).run();
    Ok(())
}
