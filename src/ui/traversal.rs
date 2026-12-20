//! Jump between files, definitions and their providers without losing the
//! original search, scope, grouping or selected harness.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Group {
    Origin(Scope),
    Category(Kind),
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Self::Origin(Scope::Plugin) => "Plugins",
            Self::Origin(Scope::Nested) => "Subfolders",
            Self::Origin(scope) => scope.label(),
            Self::Category(kind) => kind.label(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum Collection {
    Location(Harness, PathBuf),
    Plugin(Harness, String),
}

impl Collection {
    pub fn contains(&self, item: &Item) -> bool {
        match self {
            Self::Location(h, path) => item.harness == *h && item.source.starts_with(path),
            Self::Plugin(h, id) => item.harness == *h && item.plugin_id.as_ref() == Some(id),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Location(_, p) => p.file_name().unwrap_or_default().to_string_lossy().to_string(),
            Self::Plugin(_, id) => id.split('@').next().unwrap_or(id).to_owned(),
        }
    }
    pub fn subtitle(&self, paths: &Locations) -> String {
        match self {
            Self::Location(h, p) => format!("{}  ·  {}", h.label(), paths.pretty(p)),
            Self::Plugin(h, id) => format!("{}  ·  Provided by {id}", h.label()),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Identity {
    harness: Harness,
    kind: Kind,
    source: PathBuf,
    name: String,
    property: Option<String>,
}
impl Identity {
    pub fn of(item: &Item) -> Self {
        Self {
            harness: item.harness,
            kind: item.kind,
            source: item.source.clone(),
            name: item.name.clone(),
            property: item.property(),
        }
    }
    pub fn restored(entry: Entry) -> Self {
        if let Some(source) = entry.skill {
            return Self {
                harness: entry.primary.harness,
                kind: entry.kind,
                source,
                name: entry.primary.title,
                property: None,
            };
        }
        let source = if entry.kind == Kind::Skill && entry.primary.target.is_dir() {
            entry.primary.target.join("SKILL.md")
        } else {
            entry.primary.target
        };
        Self {
            harness: entry.primary.harness,
            kind: entry.kind,
            source,
            name: entry.primary.title,
            property: entry.property,
        }
    }
    pub fn find(&self, inv: &Inventory) -> Option<usize> {
        inv.items.iter().position(|item| {
            item.harness == self.harness
                && ((item.kind == self.kind
                    && item.source == self.source
                    && item.name == self.name
                    && item.property() == self.property)
                    || item
                        .metadata
                        .as_ref()
                        .is_some_and(|doc| doc.source == self.source && doc.kind == self.kind))
        })
    }
}

pub(super) struct Bookmark {
    page: Page,
    harness: Option<Harness>,
    selected: Option<Identity>,
    tab: Tab,
    collapsed: BTreeSet<Group>,
    filters: Filters,
    query: String,
    collection: Option<Collection>,
}

impl State {
    pub(super) fn group(&self, i: usize) -> Group {
        let item = &self.inventory.items[i];
        if self.page == Page::Contents { Group::Category(item.kind) } else { Group::Origin(item.scope) }
    }

    pub(super) fn remember(&mut self) {
        if self.trail.len() >= 40 {
            self.trail.remove(0);
        }
        self.trail.push(Bookmark {
            page: self.page,
            harness: self.harness,
            filters: self.filters,
            tab: self.tab,
            selected: self.current(&self.results()).map(|i| Identity::of(&self.inventory.items[i])),
            query: self.query.text.to_string(),
            collapsed: self.collapsed.clone(),
            collection: self.collection.clone(),
        });
    }

    pub(super) fn browse(&mut self, collection: Collection, tx: &mut Tx) {
        self.remember();
        self.reset_filter(tx);
        self.page = Page::Contents;
        self.collection = Some(collection);
    }

    pub(super) fn back(&mut self, tx: &mut Tx) {
        let Some(old) = self.trail.pop() else { return };
        tx.instant();
        tx.scroll_to_instant("details", 0., 0.);
        let location = match &self.collection {
            Some(Collection::Location(h, path)) if old.page == Page::Sources => {
                self.inventory.locations.iter().position(|l| l.harness == *h && &l.path == path)
            }
            _ => None,
        };
        self.page = old.page;
        self.collection = old.collection;
        self.harness = old.harness;
        self.tab = old.tab;
        self.filters = old.filters;
        self.collapsed = old.collapsed;
        self.query.replace_text(&old.query);
        self.last_query = old.query;
        self.selected = old.selected.and_then(|id| id.find(&self.inventory));
        if let Some(i) = self.selected {
            tx.scroll_into_view(format!("item-{}", self.row_id(i)));
        } else if let Some(i) = location {
            tx.scroll_into_view(format!("path-{i}"));
        } else {
            tx.scroll_to_instant("results", 0., 0.);
        }
    }
}
