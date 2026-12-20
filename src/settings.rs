//! Parse config for inspection. Edits use syntax trees, preserving unrelated
//! comments and the original key order, then verify the resulting data.
use crate::model::{KeyPath, Part};
use anyhow::{Context, Result, anyhow, bail, ensure};
use jsonc_parser::cst::CstRootNode;
use serde_json::Value;
use std::path::Path;
use toml_edit::{DocumentMut, Item as TomlItem};

pub(crate) fn parse(path: &Path, text: &str) -> Result<Value> {
    let text = text.trim_start_matches('\u{feff}');
    let v: Value = if path.extension().is_some_and(|s| s == "toml") {
        let data = toml::from_str::<toml::Table>(text)
            .map_err(|error| anyhow!("Invalid TOML at byte {}", error.span().unwrap_or_default().start))?;
        serde_json::to_value(data)?
    } else {
        serde_json::from_str(text)
            .map_err(|error| anyhow!("Invalid JSON at line {}, column {}", error.line(), error.column()))?
    };
    ensure!(v.is_object(), "Expected an object at the top level");
    Ok(v)
}

fn sensitive(k: &str) -> bool {
    let k = k.to_ascii_lowercase().replace(['_', '-'], "");
    [
        "password",
        "passwd",
        "secret",
        "credential",
        "apikey",
        "accesskey",
        "privatekey",
        "bearer",
        "authorization",
        "cookie",
        "headers",
        "clientkey",
        "authkey",
    ]
    .iter()
    .any(|needle| k.contains(needle))
        || (k.contains("token")
            && !k.ends_with("envvar")
            && !matches!(
                k.as_str(),
                "maxtokens"
                    | "maxoutputtokens"
                    | "maxinputtokens"
                    | "modelautocompacttokenlimit"
                    | "modelcontextwindow"
            ))
}
fn private_container(k: &str) -> bool {
    matches!(k.to_ascii_lowercase().as_str(), "env" | "environment" | "set" | "http_headers" | "headers")
}
fn looks_private(value: &str) -> bool {
    let value = value.to_ascii_lowercase();
    [
        "sk-",
        "bearer ",
        "token=",
        "password=",
        "api_key=",
        "api-key=",
        "authorization:",
        "ghp_",
        "github_pat_",
        "secret=",
        "xoxb-",
        "--token ",
        "--api-key ",
        "--password ",
        "--secret ",
        "--access-key ",
        "x-api-key:",
        "authorization=",
        "client_secret",
        "cookie:",
        "://",
    ]
    .iter()
    .any(|token| {
        if *token == "://" {
            value.contains("://") && (value.contains('@') || value.contains('?'))
        } else {
            value.contains(token)
        }
    })
}
pub(crate) fn masked(v: &Value, path: &[Part]) -> Value {
    let mask = || Value::String("••••••••".into());
    if path.iter().any(|p| matches!(p, Part::Key(k) if sensitive(k) || private_container(k)))
        && !v.is_object()
    {
        return mask();
    }
    match v {
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| {
                    let mut keys = path.to_vec();
                    keys.push(Part::Key(key.clone()));
                    (key.clone(), masked(value, &keys))
                })
                .collect(),
        ),
        Value::Array(values) => {
            if path.last().is_some_and(|k| matches!(k, Part::Key(k) if k == "args" || k == "command")) {
                return mask();
            }
            Value::Array(values.iter().map(|v| masked(v, path)).collect())
        }
        Value::String(s) if looks_private(s) => mask(),
        _ => v.clone(),
    }
}

pub(crate) fn compact(v: &Value) -> String {
    match v {
        Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => v.to_string(),
    }
}

fn remove_json(text: &str, path: &[Part]) -> Result<String> {
    let root = CstRootNode::parse(text, &Default::default())?;
    let mut node = root.value().context("Missing JSON document")?;
    for (i, part) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        match part {
            Part::Key(key) => {
                let obj = node.as_object().context("Expected an object")?;
                let prop = obj.get(key).context("Property no longer exists")?;
                if last {
                    prop.remove();
                    break;
                }
                node = prop.value().context("Missing value")?;
            }
            Part::Index(index) => {
                let array = node.as_array().context("Expected a list")?;
                let element = array.elements().get(*index).cloned().context("List changed")?;
                if last {
                    element.remove();
                    break;
                }
                node = element;
            }
        }
    }
    Ok(root.to_string())
}

fn remove_toml(item: &mut TomlItem, path: &[Part]) -> Result<()> {
    let (part, rest) = path.split_first().context("Select a setting first")?;
    let child = match part {
        Part::Key(key) => {
            let table = item.as_table_like_mut().context("Expected a table")?;
            if rest.is_empty() {
                table.remove(key).context("Setting no longer exists")?;
                return Ok(());
            }
            table.get_mut(key)
        }
        Part::Index(index) => {
            if rest.is_empty() {
                if let Some(array) = item.as_array_of_tables_mut() {
                    ensure!(*index < array.len(), "Table list changed");
                    array.remove(*index);
                } else if let Some(array) = item.as_array_mut() {
                    ensure!(*index < array.len(), "List changed");
                    array.remove(*index);
                } else {
                    bail!("Expected an array");
                }
                return Ok(());
            }
            item.get_mut(*index)
        }
    };
    remove_toml(child.context("Property no longer exists")?, rest)
}

pub(crate) fn without(path: &Path, original: &str, keys: &KeyPath) -> Result<String> {
    let mut expected = parse(path, original)?;
    let (last, prefix) = keys.split_last().context("Missing key")?;
    let mut parent = &mut expected;
    for key in prefix {
        parent = match key {
            Part::Key(k) => parent.get_mut(k),
            Part::Index(i) => parent.get_mut(*i),
        }
        .context("Setting changed")?;
    }
    match last {
        Part::Key(k) => {
            parent.as_object_mut().and_then(|o| o.remove(k)).context("Setting changed")?;
        }
        Part::Index(i) => {
            let a = parent.as_array_mut().context("Setting is no longer an array")?;
            ensure!(*i < a.len(), "List changed");
            a.remove(*i);
        }
    }
    let body = original.trim_start_matches('\u{feff}');
    let mut edited = if path.extension().is_some_and(|s| s == "toml") {
        let mut doc =
            body.parse::<DocumentMut>().map_err(|_| anyhow!("Cannot safely edit this TOML file"))?;
        remove_toml(doc.as_item_mut(), keys)?;
        doc.to_string()
    } else {
        remove_json(body, keys)?
    };
    if body.len() != original.len() {
        edited.insert(0, '\u{feff}');
    }
    let observed = parse(path, &edited)?;
    // A dotted TOML table without its own header disappears when its
    // last leaf is removed. So does an empty array of tables. Normalize
    // only empty containers on the edited path, never unrelated entries.
    if path.extension().is_some_and(|s| s == "toml") {
        trim_implicit(&mut expected, &observed, prefix);
    }
    ensure!(observed == expected, "The edit would affect other settings. No changes were made.");
    Ok(edited)
}

fn trim_implicit(expected: &mut Value, observed: &Value, path: &[Part]) {
    let Some((head, rest)) = path.split_first() else { return };
    match head {
        Part::Key(k) => {
            if let Some(obj) = expected.as_object_mut()
                && let Some(child) = obj.get_mut(k)
            {
                trim_implicit(child, &observed[k], rest);
                if observed.get(k).is_none()
                    && (child.as_object().is_some_and(|o| o.is_empty())
                        || child.as_array().is_some_and(|a| a.is_empty()))
                {
                    obj.remove(k);
                }
            }
        }
        Part::Index(i) => {
            if let Some(entry) = expected.get_mut(*i) {
                trim_implicit(entry, &observed[*i], rest);
            }
        }
    }
}
