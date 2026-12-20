use super::{Id, Signal, absolute, claude, codex, id, path_id};
use crate::{Harness, Locations};
use chrono::DateTime;
use memchr::memmem;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

const MAX_LINE: u64 = 8 * 1024 * 1024;
const MAX_SESSION: u64 = 512 * 1024 * 1024;
const MAX_EVENTS: usize = 50_000;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Parsed {
    pub events: Vec<Signal>,
    pub incomplete: bool,
}

pub(super) fn contains(line: &[u8], marker: &[u8]) -> bool {
    memmem::find(line, marker).is_some()
}

pub(super) fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|s| !s.is_empty())
}

pub(super) fn tag<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(open)?;
    let (value, _) = rest.split_once(close)?;
    let value = value.trim();
    (!value.is_empty() && value.len() <= 4096 && !value.contains(['\n', '\r'])).then_some(value)
}

pub(super) fn text_parts(content: &Value) -> impl Iterator<Item = &str> {
    content.as_str().into_iter().chain(content.as_array().into_iter().flatten().filter_map(|part| {
        matches!(field(part, "type"), Some("text" | "input_text" | "output_text"))
            .then(|| field(part, "text"))
            .flatten()
    }))
}

pub(super) fn timestamp(v: &Value) -> Option<i64> {
    Some(DateTime::parse_from_rfc3339(field(v, "timestamp")?).ok()?.timestamp_millis())
}

pub(super) fn dirs(path: Option<&Path>) -> Vec<Id> {
    path.into_iter().flat_map(Path::ancestors).take(64).map(path_id).collect()
}

pub(super) fn document(raw: &str, paths: &Locations, cwd: Option<&Path>) -> Option<Id> {
    let path = if let Some(tail) = raw.strip_prefix("$CODEX_HOME/") {
        paths.codex.join(tail)
    } else {
        absolute(raw, &paths.home, cwd)?
    };
    (path.file_name()? == "SKILL.md").then(|| path_id(&path))
}

pub(super) fn skill_name(s: &str) -> Option<Id> {
    let name = s.trim().trim_start_matches(['/', '$']);
    (!name.is_empty() && name.len() <= 512 && !name.contains(['\n', '\r'])).then(|| id(name))
}

pub(super) fn parse(reader: impl Read, harness: Harness, paths: &Locations, file: Id) -> io::Result<Parsed> {
    let mut input = BufReader::with_capacity(128 * 1024, reader.take(MAX_SESSION));
    let mut line = Vec::new();
    let mut result = Parsed::default();
    let mut claude = claude::Session::default();
    let mut codex = codex::Session::new(file);
    let mut ordinal = 0u64;
    loop {
        line.clear();
        let size = input.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut line)?;
        if size == 0 {
            break;
        }
        ordinal += 1;
        if size as u64 > MAX_LINE {
            if line.last() != Some(&b'\n') {
                input.skip_until(b'\n')?;
            }
            result.incomplete = true;
            continue;
        }
        // Avoid decoding ordinary messages, images, source code and reasoning.
        let relevant = match harness {
            Harness::Claude => claude.relevant(&line),
            Harness::Codex => codex.relevant(&line),
        };
        if !relevant {
            continue;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&line) else {
            result.incomplete = true;
            continue;
        };
        let row_id = || id([file.to_le_bytes(), ordinal.to_le_bytes()].concat());
        match harness {
            Harness::Claude => claude.record(&value, paths, file, row_id, &mut result.events),
            Harness::Codex => codex.record(&value, paths, row_id, &mut result.events),
        }
        if result.events.len() + claude.len() + codex.len() >= MAX_EVENTS {
            result.incomplete = true;
            break;
        }
    }
    claude.finish(&mut result.events);
    result.incomplete |= input.get_ref().limit() == 0;
    Ok(result)
}
