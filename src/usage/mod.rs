//! Read-only skill activity reconstructed from local session records.
//!
//! The archive is independent of the selected workspace. Only fingerprints,
//! timestamps and trigger kinds survive parsing, even in the persistent cache.
mod archive;
mod claude;
mod codex;
mod parse;

use crate::{Harness, Inventory, Kind};
use chrono::{DateTime, Days, Local, Months, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub use archive::Archive;
type Id = u64;

fn id(value: impl AsRef<[u8]>) -> Id {
    let digest = blake3::hash(value.as_ref());
    u64::from_le_bytes(digest.as_bytes()[..8].try_into().unwrap())
}

// Session text is untrusted. Never stat, read or canonicalize a path from a log.
// The inventory supplies both the actual source and its canonical document.
fn path_id(path: &Path) -> Id {
    id(path.as_os_str().as_encoded_bytes())
}

fn absolute(path: &str, home: &Path, base: Option<&Path>) -> Option<PathBuf> {
    let raw = path.trim();
    if raw.is_empty() || raw.len() > 4096 || raw.contains(['\n', '\r', '\0']) {
        return None;
    }
    let path = if let Some(rel) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("$HOME/")) {
        home.join(rel)
    } else if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        base?.join(raw)
    };
    let mut result = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return None;
                }
            }
            _ => result.push(part),
        }
    }
    Some(result)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Trigger {
    Explicit,
    Automatic,
    Unknown,
    /// A successful command appears to have read a skill file. A file read
    /// alone cannot establish that the agent followed the instructions.
    Inferred,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Signal {
    at: i64,
    session: Id,
    // A Claude dispatch or a Codex turn. Used to collapse repeated evidence.
    unit: Id,
    directories: Vec<Id>,
    document: Option<Id>,
    name: Option<Id>,
    trigger: Trigger,
}

#[derive(Clone, Copy, Debug)]
pub struct Visit {
    pub at: DateTime<Local>,
    pub harness: Harness,
    pub trigger: Trigger,
    pub in_project: bool,
    /// Local calendar days before the archive's reference date. Today is zero.
    pub age_days: usize,
    session: Id,
}

#[derive(Default)]
pub struct Activity {
    through: NaiveDate,
    // Index into the sorted inventory, then newest first.
    rows: Vec<Vec<Visit>>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Period {
    Week,
    Fortnight,
    #[default]
    Month,
    ThreeMonths,
    SixMonths,
}
impl Period {
    pub const ALL: [Self; 5] = [Self::Week, Self::Fortnight, Self::Month, Self::ThreeMonths, Self::SixMonths];

    /// First included local date. Rolling months exclude the corresponding
    /// date N months ago, clamped to the last day of a shorter month.
    pub fn first_date(self, through: NaiveDate) -> NaiveDate {
        match self {
            Self::Week => through - Days::new(6),
            Self::Fortnight => through - Days::new(13),
            Self::Month => through - Days::new(27),
            Self::ThreeMonths => through - Months::new(3) + Days::new(1),
            Self::SixMonths => through - Months::new(6) + Days::new(1),
        }
    }

    pub fn weekly(self) -> bool {
        matches!(self, Self::ThreeMonths | Self::SixMonths)
    }
}

#[derive(Default, Debug)]
pub struct Calendar {
    pub first: NaiveDate,
    /// Both series contain one entry per date in the selected window, oldest first.
    pub project: Vec<u32>,
    pub global: Vec<u32>,
    pub inferred: u32,
    pub project_inferred: u32,
    pub has_history: bool,
}

impl Calendar {
    pub fn date(&self, day: usize) -> NaiveDate {
        self.first + Days::new(day as u64)
    }

    pub fn day_index(&self, visit: &Visit) -> Option<usize> {
        self.global.len().checked_sub(visit.age_days + 1)
    }
}

#[derive(Default, Debug)]
pub struct Stats {
    pub claude: u32,
    pub codex: u32,
    pub explicit: u32,
    pub automatic: u32,
    pub unknown: u32,
    pub inferred: u32,
    pub sessions: usize,
    pub last: Option<DateTime<Local>>,
}

impl Stats {
    pub fn uses(&self) -> u32 {
        self.claude + self.codex
    }

    pub fn from_visits<'a>(visits: impl Iterator<Item = &'a Visit>) -> Self {
        let mut stats = Self::default();
        let mut sessions = HashSet::new();
        for v in visits {
            match v.harness {
                Harness::Claude => stats.claude += 1,
                Harness::Codex => stats.codex += 1,
            }
            match v.trigger {
                Trigger::Explicit => stats.explicit += 1,
                Trigger::Automatic => stats.automatic += 1,
                Trigger::Unknown => stats.unknown += 1,
                Trigger::Inferred => stats.inferred += 1,
            }
            sessions.insert((v.harness, v.session));
            stats.last = stats.last.max(Some(v.at));
        }
        stats.sessions = sessions.len();
        stats
    }
}

impl Activity {
    pub fn has_inferred(&self) -> bool {
        self.rows.iter().flatten().any(|visit| visit.trigger == Trigger::Inferred)
    }

    /// Merge the two newest-first streams without sorting again in the inspector.
    pub fn visits(&self, index: usize, peer: Option<usize>) -> impl Iterator<Item = &Visit> {
        let row = |index| self.rows.get(index).map_or(&[][..], Vec::as_slice);
        let mut a = row(index).iter().peekable();
        let mut b = peer.map_or(&[][..], row).iter().peekable();
        std::iter::from_fn(move || match (a.peek(), b.peek()) {
            (Some(left), Some(right)) if right.at > left.at => b.next(),
            (Some(_), _) => a.next(),
            _ => b.next(),
        })
    }

    pub fn calendar(&self, index: usize, peer: Option<usize>, period: Period, inferred: bool) -> Calendar {
        let first = period.first_date(self.through);
        let days = (self.through - first).num_days() as usize + 1;
        let mut result =
            Calendar { first, project: vec![0; days], global: vec![0; days], ..Default::default() };
        for v in self.visits(index, peer) {
            result.has_history = true;
            // Visits from both harnesses are merged newest first.
            let Some(day) = result.day_index(v) else { break };
            if v.trigger == Trigger::Inferred {
                result.inferred += 1;
                result.project_inferred += u32::from(v.in_project);
                if !inferred {
                    continue;
                }
            }
            result.global[day] += 1;
            if v.in_project {
                result.project[day] += 1;
            }
        }
        result
    }
}

struct Candidate {
    document: Id,
    workspace: Option<Id>,
}

#[derive(Default)]
struct Definitions {
    documents: HashMap<(Harness, Id), Id>,
    names: HashMap<(Harness, Id), Vec<Candidate>>,
}

impl Definitions {
    fn new(inventory: &Inventory) -> Self {
        let mut map = Self::default();
        for item in &inventory.items {
            if item.kind != Kind::Skill {
                continue;
            }
            let doc = path_id(&item.canonical);
            for path in [&item.source, &item.canonical] {
                map.documents.insert((item.harness, path_id(path)), doc);
            }
            let mut add = |name: &str| {
                map.names
                    .entry((item.harness, id(name)))
                    .or_default()
                    .push(Candidate { document: doc, workspace: item.workspace.as_deref().map(path_id) });
            };
            add(&item.name);
            if item.harness == Harness::Claude
                && !item.name.contains(':')
                && let Some(alias) = item.source.parent().and_then(Path::file_name).and_then(|n| n.to_str())
                && alias != item.name
            {
                add(alias);
            }
        }
        map
    }

    fn resolve(&self, harness: Harness, signal: &Signal) -> Option<Id> {
        if let Some(doc) = signal.document {
            // A recorded path from a different project's same-named skill
            // must never fall back to the currently visible definition.
            return self.documents.get(&(harness, doc)).copied();
        }
        let candidates = self.names.get(&(harness, signal.name?))?;
        let mut docs = candidates
            .iter()
            .filter(|c| c.workspace.is_none_or(|d| signal.directories.contains(&d)))
            .map(|c| c.document);
        let one = docs.next()?;
        docs.all(|other| other == one).then_some(one)
    }
}

impl Archive {
    /// Resolve again when the inventory changes so opening a folder never
    /// requires replaying transcripts. A linked alias shares its document.
    pub fn match_inventory(&self, inventory: &Inventory) -> Activity {
        let through = self.as_of.date_naive();
        let first = Period::SixMonths.first_date(through);
        let definitions = Definitions::new(inventory);
        let folder = inventory.folder.as_deref().map(path_id);
        let mut distinct = HashMap::new();
        for (harness, signal) in &self.events {
            let Some(doc) = definitions.resolve(*harness, signal) else { continue };
            let Some(at) = DateTime::from_timestamp_millis(signal.at).map(|d| d.with_timezone(&Local)) else {
                continue;
            };
            if at.date_naive() < first || at > self.as_of {
                continue;
            }
            let visit = Visit {
                at,
                harness: *harness,
                trigger: signal.trigger,
                in_project: folder.is_some_and(|p| signal.directories.contains(&p)),
                age_days: (through - at.date_naive()).num_days() as usize,
                session: signal.session,
            };
            let slot = distinct.entry((*harness, doc, signal.unit)).or_insert(visit);
            if priority(&visit) < priority(slot) {
                *slot = visit;
            }
        }
        let mut by_document: HashMap<_, Vec<_>> = HashMap::new();
        for ((harness, doc, _), v) in distinct {
            by_document.entry((harness, doc)).or_default().push(v);
        }
        for visits in by_document.values_mut() {
            visits.sort_unstable_by_key(|v| std::cmp::Reverse(v.at));
        }
        let rows = inventory
            .items
            .iter()
            .map(|item| {
                if item.kind == Kind::Skill
                    && let Some(visits) = by_document.get(&(item.harness, path_id(&item.canonical)))
                {
                    return visits.clone();
                }
                Vec::new()
            })
            .collect();
        Activity { through, rows }
    }
}

fn priority(v: &Visit) -> (u8, DateTime<Local>) {
    let rank = match v.trigger {
        Trigger::Explicit => 0,
        Trigger::Automatic => 1,
        Trigger::Unknown => 2,
        Trigger::Inferred => 3,
    };
    (rank, v.at)
}
