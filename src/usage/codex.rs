//! Codex persists explicit <skill> injections. A skills.read of the main
//! prompt is also direct evidence. Shell reads are deliberately weaker.
use super::parse::{contains, dirs, document, field, skill_name, tag, text_parts, timestamp};
use super::{Id, Signal, Trigger, absolute, id};
use crate::Locations;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(super) struct Session {
    session: Id,
    cwd: Option<PathBuf>,
    turn: Option<Id>,
    pending: HashMap<Id, Vec<Signal>>,
}

impl Session {
    pub(super) fn new(file: Id) -> Self {
        Self { session: file, cwd: None, turn: None, pending: HashMap::new() }
    }

    pub(super) fn len(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn relevant(&self, line: &[u8]) -> bool {
        contains(line, b"session_meta\"")
            || contains(line, b"turn_context\"")
            || contains(line, b"task_started\"")
            || contains(line, b"<skill>")
            || contains(line, b"SKILL.md")
            || contains(line, b"skills.read")
            || contains(line, b"\"skills\"")
            || contains(line, b"skills__read")
            || (!self.pending.is_empty() && contains(line, b"call_output\""))
    }

    pub(super) fn record(
        &mut self,
        v: &Value,
        paths: &Locations,
        row_id: impl FnOnce() -> Id,
        out: &mut Vec<Signal>,
    ) {
        let p = &v["payload"];
        let kind = field(p, "type");
        let cwd = || field(p, "cwd").and_then(|path| absolute(path, &paths.home, None));
        match field(v, "type") {
            Some("session_meta") => {
                if let Some(session) = field(p, "id").or_else(|| field(p, "session_id")) {
                    self.session = id(session);
                }
                self.cwd = cwd();
                self.turn = None;
                self.pending.clear();
                return;
            }
            Some("turn_context") => {
                if let Some(cwd) = cwd() {
                    self.cwd = Some(cwd);
                }
                self.turn = field(p, "turn_id").map(id).or(self.turn);
                return;
            }
            Some("event_msg") if kind == Some("task_started") => {
                self.turn = field(p, "turn_id").map(id);
                return;
            }
            Some("response_item") => {}
            _ => return,
        }
        let call = field(p, "call_id").map(id);
        if matches!(kind, Some("function_call_output" | "custom_tool_call_output")) {
            if let Some(pending) = call.and_then(|k| self.pending.remove(&k))
                && successful(p)
            {
                out.extend(pending);
            }
            return;
        }
        let Some(at) = timestamp(v) else { return };
        let unit = field(p, "turn_id")
            .map(id)
            .or(self.turn)
            .or(call)
            .or_else(|| field(p, "id").map(id))
            .unwrap_or_else(row_id);
        let event = |name, doc, trigger| Signal {
            at,
            session: self.session,
            unit,
            directories: dirs(self.cwd.as_deref()),
            document: doc,
            name,
            trigger,
        };
        let doc = |path: &str| document(path, paths, self.cwd.as_deref());
        if kind == Some("message") && p["role"] == "user" {
            for body in text_parts(&p["content"]) {
                let body = body.trim();
                if !body.starts_with("<skill>") || !body.ends_with("</skill>") {
                    continue;
                }
                let Some(name) = tag(body, "<name>", "</name>").and_then(skill_name) else { continue };
                let Some(path) = tag(body, "<path>", "</path>") else { continue };
                // A supplied path is authoritative. A broken or remote path
                // cannot identify a same-named local document.
                if !path.starts_with("skill://")
                    && let Some(path) = doc(path)
                {
                    out.push(event(Some(name), Some(path), Trigger::Explicit));
                }
            }
            return;
        }

        let (Some(call), Some(tool)) = (call, field(p, "name")) else { return };
        if !matches!(kind, Some("function_call" | "custom_tool_call")) || p["status"] == "failed" {
            return;
        }
        let arguments;
        let args = if let Some(raw) = field(p, "arguments") {
            let Ok(value) = serde_json::from_str::<Value>(raw) else { return };
            arguments = value;
            &arguments
        } else {
            &p["arguments"]
        };
        if matches!(tool, "skills.read" | "skills__read") || (tool == "read" && p["namespace"] == "skills") {
            if args["cursor"].is_string() {
                return;
            }
            let resource = field(args, "resource").or_else(|| field(args, "path"));
            if resource.is_some_and(|s| s != "SKILL.md" && !s.ends_with("/SKILL.md")) {
                return;
            }
            let name = field(args, "package").or_else(|| field(args, "name")).and_then(skill_name);
            let path = match resource {
                None | Some("SKILL.md") => None,
                Some(path) if path.starts_with("skill://") => None,
                Some(path) => {
                    let Some(document) = doc(path) else { return };
                    Some(document)
                }
            };
            if name.is_some() || path.is_some() {
                self.pending.insert(call, vec![event(name, path, Trigger::Automatic)]);
            }
            return;
        }
        let mut candidates = Vec::new();
        let mut read = |cmd: &str, workdir: Option<&str>| {
            let cwd = workdir.map(|dir| absolute(dir, &paths.home, self.cwd.as_deref()));
            for path in read_paths(cmd) {
                let base = cwd.as_ref().map_or(self.cwd.as_deref(), |workdir| workdir.as_deref());
                if let Some(key) = document(&path, paths, base) {
                    candidates.push(event(None, Some(key), Trigger::Inferred));
                }
            }
        };
        match tool {
            "shell" | "shell_command" | "exec_command" => {
                let cwd = field(args, "workdir").or_else(|| field(args, "cwd"));
                if let Some(cmd) = field(args, "cmd").or_else(|| field(args, "command")) {
                    read(cmd, cwd);
                } else if let Some(argv) = args["command"].as_array() {
                    let argv: Vec<_> = argv.iter().filter_map(Value::as_str).collect();
                    if let Ok(cmd) = shlex::try_join(argv) {
                        read(&cmd, cwd);
                    }
                }
            }
            "exec" | "functions.exec" => {
                // Only examine literal shell commands in recognized wrappers.
                // Never evaluate session JavaScript or expand shell expressions.
                if let Some(body) = field(p, "input").filter(|s| s.len() <= 64 * 1024) {
                    for call in body.split("tools.exec_command(").skip(1).take(16) {
                        let Some(obj) = call.trim_start().strip_prefix('{') else { continue };
                        let Some((key, value)) = obj.split_once(':') else { continue };
                        if key.trim().trim_matches(['"', '\'']) == "cmd"
                            && let Some(literal) = literal(value.trim_start())
                        {
                            read(&literal, None);
                        }
                    }
                }
            }
            _ => return,
        }
        if !candidates.is_empty() {
            self.pending.insert(call, candidates);
        }
    }
}

fn literal(value: &str) -> Option<String> {
    let mut chars = value.chars();
    let quote = chars.next()?;
    if !matches!(quote, '\'' | '"' | '\x60') {
        return None;
    }
    let mut cmd = String::new();
    while let Some(c) = chars.next() {
        if c == quote {
            return Some(cmd);
        }
        if c == '\\' {
            let escaped = chars.next()?;
            cmd.push(match escaped {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                '\\' | '\'' | '"' | '\x60' => escaped,
                _ => return None,
            });
        } else {
            cmd.push(c);
        }
    }
    None
}

fn read_paths(command: &str) -> Vec<String> {
    let mut result = Vec::new();
    // Keep only simple read commands. A redirected path may be the output
    // file, and a heredoc or multiline script may contain example commands.
    if command.len() > 64 * 1024
        || !command.contains("SKILL.md")
        || command.contains(['<', '>', '\n', '\r', '\x60'])
        || command.contains("$(")
    {
        return result;
    }
    let Some(mut shell) = shlex::split(command) else { return result };
    if shell.get(1).is_some_and(|s| s == "-c" || s == "-lc")
        && matches!(
            shell.first().and_then(|s| Path::new(s).file_name()).and_then(|s| s.to_str()),
            Some("bash" | "sh" | "zsh")
        )
        && let Some(inner) = shell.get(2).and_then(|s| shlex::split(s))
    {
        shell = inner;
    }
    let mut program = true;
    let mut reads = false;
    for word in shell {
        if word.starts_with("-i") || word.starts_with("--in-place") {
            reads = false;
        }
        if matches!(word.as_str(), "|" | "&&" | "||" | ";") {
            program = true;
            continue;
        }
        if program {
            reads = matches!(
                Path::new(&word).file_name().and_then(|s| s.to_str()),
                Some("cat" | "head" | "tail" | "sed" | "bat" | "less")
            );
            program = false;
        } else if reads && word.trim_end_matches(';').ends_with("SKILL.md") && !word.starts_with('-') {
            result.push(word.trim_end_matches(';').to_owned());
            if result.len() == 16 {
                break;
            }
        }
        if word.ends_with(';') {
            program = true;
        }
    }
    result
}

fn successful(payload: &Value) -> bool {
    if matches!(field(payload, "status"), Some("failed" | "cancelled" | "incomplete"))
        || payload["success"] == false
        || payload["is_error"] == true
        || payload["isError"] == true
    {
        return false;
    }
    let output = &payload["output"];
    if output["isError"] == true || output["is_error"] == true || output["success"] == false {
        return false;
    }
    if let Some(status) = output["metadata"]["exit_code"].as_i64() {
        return status == 0;
    }
    let mut nonempty = false;
    for line in text_parts(output) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        nonempty = true;
        if line.starts_with('{')
            && let Ok(json) = serde_json::from_str::<Value>(line)
            && (json["isError"] == true
                || json["success"] == false
                || json["metadata"]["exit_code"].as_i64().is_some_and(|n| n != 0))
        {
            return false;
        }
        let prefix = line.get(..line.len().min(1024)).unwrap_or(line);
        if prefix.starts_with("Error")
            || prefix.starts_with("failed")
            || prefix.contains("No such file or directory")
            || prefix.contains("Permission denied")
            || prefix.contains("Script failed")
        {
            return false;
        }
        for marker in ["Process exited with code ", "Exit code: ", "exit_code\":"] {
            if let Some((_, tail)) = prefix.split_once(marker)
                && !tail.trim_start().starts_with('0')
            {
                return false;
            }
        }
    }
    nonempty || output.is_object() && output.get("content").is_some()
}
