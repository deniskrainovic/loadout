#![allow(dead_code)]
use agent_workspace::*;
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub struct Lab {
    _tmp: TempDir,
    pub paths: Locations,
    pub root: PathBuf,
    pub dir: PathBuf,
}
impl Lab {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let paths = Locations::for_home(temp.path());
        let root = paths.home.join("repository");
        let dir = root.join("app");
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(&dir).unwrap();
        Self { _tmp: temp, paths, root, dir }
    }
    pub fn put(&self, path: &str, text: &str) -> PathBuf {
        let path = self.paths.home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
    pub fn skill(&self, path: &str, name: &str, fields: &str) -> PathBuf {
        self.put(
            &format!("{path}/SKILL.md"),
            &format!("---\nname: {name}\ndescription: Check {name}\n{fields}\n---\n# {name}\n"),
        )
    }
    pub fn global(&self) -> Inventory {
        scan(&self.paths, None).unwrap()
    }
    pub fn folder(&self, dir: &Path) -> Inventory {
        scan(&self.paths, Some(dir)).unwrap()
    }
    pub fn project(&self) -> Inventory {
        self.folder(&self.dir)
    }
    pub fn history(&self) -> history::History {
        history::History::new(&self.paths.history)
    }
}

pub fn item<'a>(inv: &'a Inventory, harness: Harness, kind: Kind, name: &str) -> &'a Item {
    inv.items
        .iter()
        .find(|i| i.harness == harness && i.kind == kind && i.name == name)
        .unwrap_or_else(|| panic!("Missing {harness:?} {kind:?} {name}"))
}
pub fn source<'a>(inv: &'a Inventory, harness: Harness, path: &Path) -> &'a Item {
    inv.items
        .iter()
        .find(|i| i.harness == harness && i.source == path)
        .unwrap_or_else(|| panic!("Missing {harness:?} {}", path.display()))
}
