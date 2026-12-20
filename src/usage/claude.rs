//! Claude writes a Skill request, a tool result, and often an injected
//! instruction message. Link them before counting anything.
use super::parse::{contains, dirs, field, skill_name, tag, text_parts, timestamp};
use super::{Id, Signal, Trigger, absolute, id, path_id};
use crate::Locations;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

#[derive(Default)]
pub(super) struct Session {
    calls: HashMap<Id, Call>,
    results: HashMap<Id, Id>,
    commands: HashMap<Id, Id>,
}

struct Call {
    signal: Signal,
    success: Option<bool>,
}

impl Session {
    pub(super) fn len(&self) -> usize {
        self.calls.len() + self.commands.len()
    }

    pub(super) fn relevant(&self, line: &[u8]) -> bool {
        contains(line, b"Skill\"")
            || contains(line, b"Base directory for this skill:")
            || contains(line, b"<command-name>")
            || (!self.calls.is_empty() && contains(line, b"tool_result"))
    }

    pub(super) fn record(
        &mut self,
        v: &Value,
        paths: &Locations,
        file: Id,
        row_id: impl FnOnce() -> Id,
        out: &mut Vec<Signal>,
    ) {
        let role = field(v, "type");
        if !matches!(role, Some("user" | "assistant")) || v["isCompactSummary"] == true {
            return;
        }
        let content = &v["message"]["content"];
        let session = field(v, "sessionId").or_else(|| field(v, "session_id")).map_or(file, id);
        let cwd = field(v, "cwd").and_then(|path| absolute(path, &paths.home, None));
        let uuid = field(v, "uuid").map_or_else(row_id, id);
        let signal = |unit, name, document, trigger| {
            Some(Signal {
                at: timestamp(v)?,
                session,
                unit,
                directories: dirs(cwd.as_deref()),
                name,
                document,
                trigger,
            })
        };

        if role == Some("assistant") {
            for part in content.as_array().into_iter().flatten() {
                if part["type"] != "tool_use" || part["name"] != "Skill" {
                    continue;
                }
                let Some(tool) = field(part, "id").map(id) else { continue };
                let name = field(&part["input"], "skill").and_then(skill_name);
                if let Some(event) = signal(tool, name, None, Trigger::Automatic) {
                    self.calls.entry(tool).or_insert(Call { signal: event, success: None });
                }
            }
            return;
        }

        for part in content.as_array().into_iter().flatten() {
            if part["type"] != "tool_result" {
                continue;
            }
            let Some(tool) = field(part, "tool_use_id").map(id) else { continue };
            if let Some(call) = self.calls.get_mut(&tool) {
                let result = &v["toolUseResult"];
                call.success = Some(part["is_error"] != true && result["success"] != false);
                if let Some(name) = field(result, "commandName").and_then(skill_name) {
                    call.signal.name = Some(name);
                }
                self.results.insert(uuid, tool);
            }
        }

        let parent = field(v, "parentUuid").map(id);
        let request = field(v, "sourceToolUseID")
            .map(id)
            .or_else(|| parent.and_then(|k| self.results.get(&k).copied()));
        let mut directory = None;
        for text in text_parts(content) {
            let text = text.trim_start();
            if (text.starts_with("<command-name>") || text.starts_with("<command-message>"))
                && let Some(name) = tag(text, "<command-name>", "</command-name>").and_then(skill_name)
            {
                self.commands.insert(uuid, name);
            }
            if v["isMeta"] == true
                && let Some(base) =
                    text.strip_prefix("Base directory for this skill:").and_then(|s| s.lines().next())
            {
                directory = absolute(base, &paths.home, None);
            }
        }
        let meta = &v["invokedSkill"];
        if directory.is_none() && !meta.is_object() {
            return;
        }
        let doc = directory.or_else(|| field(meta, "path").and_then(|p| absolute(p, &paths.home, None))).map(
            |dir| {
                if dir.ends_with(Path::new("SKILL.md")) {
                    path_id(&dir)
                } else {
                    path_id(&dir.join("SKILL.md"))
                }
            },
        );
        let slash = parent.and_then(|k| self.commands.get(&k).copied());
        let name = field(meta, "name").and_then(skill_name).or(slash);
        if let Some(call) = request.and_then(|tool| self.calls.get_mut(&tool)) {
            call.signal.document = doc.or(call.signal.document);
            call.signal.name = name.or(call.signal.name);
            call.success.get_or_insert(true);
            return;
        }
        let trigger = if request.is_some() {
            Trigger::Automatic
        } else if slash.is_some() {
            Trigger::Explicit
        } else {
            Trigger::Unknown
        };
        if let Some(event) = signal(request.unwrap_or(uuid), name, doc, trigger) {
            out.push(event);
        }
    }

    pub(super) fn finish(self, out: &mut Vec<Signal>) {
        out.extend(self.calls.into_values().filter(|v| v.success == Some(true)).map(|v| v.signal));
    }
}
