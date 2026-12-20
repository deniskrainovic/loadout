//! Explicit, reversible skill preferences. Never edit SKILL.md, a plugin
//! cache or shared repository settings to change one user's availability.
use anyhow::{Context, Result, anyhow, ensure};
use jsonc_parser::cst::CstRootNode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use toml_edit::{self as edit, DocumentMut};

use crate::{Harness, Inventory, Kind, Locations, Scope, Status, settings};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    On,
    NameOnly,
    UserOnly,
    Off,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::On => "On",
            Self::NameOnly => "Name only",
            Self::UserOnly => "User only",
            Self::Off => "Off",
        }
    }
    fn claude(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::NameOnly => "name-only",
            Self::UserOnly => "user-invocable-only",
            Self::Off => "off",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AccessControl {
    pub(crate) path: PathBuf,
    pub(crate) scope: Scope,
    pub(crate) harness: Harness,
    pub(crate) name: String,
    pub(crate) source: PathBuf,
    pub(crate) canonical: PathBuf,
    pub(crate) original: Option<blake3::Hash>,
    pub(crate) skill_hash: blake3::Hash,
    current: Mode,
    manual: bool,
    pub(crate) path_rule: Option<usize>,
}

impl Inventory {
    /// Resolve the exact preference file using the same scope as discovery.
    /// Organization policy, duplicate definitions and cached sources aren't editable.
    pub fn access_control(&self, paths: &Locations, index: usize) -> Option<AccessControl> {
        let skill = self.items.get(index)?;
        if skill.kind != Kind::Skill
            || !matches!(skill.scope, Scope::User | Scope::Workspace | Scope::Parent)
            || !(skill.status.available() || skill.status == Status::Disabled && !skill.controls.is_empty())
            || skill.canonical.to_str().is_none()
        {
            return None;
        }
        let (path, scope, current) = match skill.harness {
            Harness::Claude => {
                if skill.managed_access {
                    return None;
                }
                let current = skill
                    .facts
                    .iter()
                    .find(|(k, _)| k == "skillOverrides")
                    .and_then(|(_, v)| {
                        [Mode::On, Mode::NameOnly, Mode::UserOnly, Mode::Off]
                            .into_iter()
                            .find(|m| m.claude() == v)
                    })
                    .unwrap_or(Mode::On);
                let (path, scope) = if self.folder.is_some() {
                    (self.claude_local.clone()?, Scope::Local)
                } else {
                    (paths.claude.join("settings.json"), Scope::User)
                };
                (path, scope, current)
            }
            Harness::Codex => (
                paths.codex.join("config.toml"),
                Scope::User,
                if skill.status == Status::Disabled { Mode::Off } else { Mode::On },
            ),
        };
        let document = self
            .items
            .iter()
            .find(|v| v.kind == Kind::Config && v.harness == skill.harness && v.source == path);
        let original = match document {
            Some(doc) if doc.status == Status::Active && !doc.is_link() => {
                Some(doc.action.as_ref()?.source_hash)
            }
            Some(_) => return None,
            None => None,
        };
        Some(AccessControl {
            path,
            scope,
            harness: skill.harness,
            name: skill.name.clone(),
            original,
            source: skill.source.clone(),
            canonical: skill.canonical.clone(),
            skill_hash: skill
                .action
                .as_ref()
                .map_or_else(|| blake3::hash(skill.preview.as_bytes()), |action| action.source_hash),
            current,
            manual: skill.base_user_invocable,
            path_rule: skill.codex_path_rule,
        })
    }
}

impl AccessControl {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn scope(&self) -> Scope {
        self.scope
    }
    pub fn current(&self) -> Mode {
        self.current
    }
    pub fn creates_file(&self) -> bool {
        self.original.is_none()
    }
    pub fn modes(&self) -> &'static [Mode] {
        match self.harness {
            Harness::Claude if self.manual => &[Mode::On, Mode::NameOnly, Mode::UserOnly, Mode::Off],
            Harness::Claude => &[Mode::On, Mode::NameOnly, Mode::Off],
            Harness::Codex => &[Mode::On, Mode::Off],
        }
    }

    pub(crate) fn render(&self, mode: Mode, original: Option<&str>) -> Result<(String, String)> {
        ensure!(self.modes().contains(&mode) && mode != self.current, "Choose a different availability.");
        let text = original.unwrap_or(if self.harness == Harness::Claude { "{\n}\n" } else { "" });
        let mut expected = settings::parse(&self.path, text)?;
        let body = text.trim_start_matches('\u{feff}');
        let (mut output, key) = match self.harness {
            Harness::Claude => {
                let root = CstRootNode::parse(body, &Default::default())?;
                let obj = root.object_value().context("Expected Claude settings to be an object")?;
                let map = obj
                    .object_value_or_create("skillOverrides")
                    .context("skillOverrides must be an object")?;
                if let Some(prop) = map.get(&self.name) {
                    prop.set_value(mode.claude().into());
                } else {
                    map.append(&self.name, mode.claude().into());
                }
                ensure!(
                    expected.get("skillOverrides").is_none_or(Value::is_object),
                    "Invalid skillOverrides value."
                );
                expected["skillOverrides"][&self.name] = Value::from(mode.claude());
                (root.to_string(), format!("skillOverrides.{}", self.name))
            }
            Harness::Codex => self.codex_edit(body, &mut expected, mode == Mode::On)?,
        };
        if body.len() != text.len() {
            output.insert(0, '\u{feff}');
        }
        ensure!(
            settings::parse(&self.path, &output)? == expected,
            "The change would affect unrelated settings."
        );
        Ok((output, key))
    }

    fn codex_edit(&self, body: &str, expected: &mut Value, enabled: bool) -> Result<(String, String)> {
        let mut doc =
            body.parse::<DocumentMut>().map_err(|_| anyhow!("Cannot safely edit the Codex configuration"))?;
        let path = self.canonical.to_str().context("Invalid skill path")?;
        if expected.get("skills").is_none() {
            expected["skills"] = json!({});
        }
        ensure!(expected["skills"].is_object(), "Expected a skills table");
        if expected["skills"].get("config").is_none() {
            expected["skills"]["config"] = json!([]);
        }
        let array =
            expected["skills"]["config"].as_array_mut().context("Expected a list in skills.config")?;
        let idx = if let Some(i) = self.path_rule {
            let record = array.get_mut(i).context("The matching selection rule disappeared")?;
            ensure!(record.is_object() && record.get("path").is_some(), "Invalid selection rule");
            let flag = &mut doc["skills"]["config"][i]["enabled"];
            let mut value = edit::Value::from(enabled);
            if let Some(old) = flag.as_value() {
                *value.decor_mut() = old.decor().clone();
            }
            *flag = edit::Item::Value(value);
            record["enabled"] = Value::Bool(enabled);
            i
        } else {
            // A name rule can affect several skills. Append a narrower path
            // rule, keeping earlier selectors and their ordering intact.
            let i = array.len();
            array.push(json!({ "path": path, "enabled": enabled }));
            if !doc.contains_key("skills") {
                let mut skills = edit::Table::new();
                skills.set_implicit(true);
                doc["skills"] = edit::Item::Table(skills);
            }
            let inline = doc["skills"].is_inline_table();
            if doc["skills"].get("config").is_none() {
                doc["skills"]["config"] = if inline {
                    edit::value(edit::Array::new())
                } else {
                    edit::Item::ArrayOfTables(edit::ArrayOfTables::new())
                };
            }
            let list = &mut doc["skills"]["config"];
            if let Some(tables) = list.as_array_of_tables_mut() {
                let mut table = edit::Table::new();
                table["path"] = edit::value(path);
                table["enabled"] = edit::value(enabled);
                tables.push(table);
            } else {
                let mut table = edit::InlineTable::new();
                table.insert("path", path.into());
                table.insert("enabled", enabled.into());
                list.as_array_mut().context("Invalid skills.config array")?.push(table);
            }
            i
        };
        Ok((doc.to_string(), format!("skills.config[{idx}]")))
    }
}
