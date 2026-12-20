mod common;
use agent_workspace::usage::{Archive, Period, Stats, Trigger};
use agent_workspace::{Harness, Inventory, Kind};
use chrono::{Days, Local, NaiveDate};
use common::Lab;
use serde_json::{Value, json};
use std::fs;

fn when(days: u64) -> String {
    let now = Local::now();
    (now.date_naive() - Days::new(days))
        .and_hms_opt(12, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .earliest()
        .unwrap()
        .min(now)
        .to_rfc3339()
}

fn lines(rows: &[Value]) -> String {
    rows.iter().map(|r| format!("{r}\n")).collect()
}

fn skill(inv: &Inventory, h: Harness, name: &str) -> usize {
    inv.items.iter().position(|i| i.kind == Kind::Skill && i.harness == h && i.name == name).unwrap()
}

fn injected(cwd: &std::path::Path, document: &std::path::Path, turn: &str, age: u64) -> Vec<Value> {
    vec![
        json!({"type":"turn_context","payload":{"cwd":cwd,"turn_id":turn}}),
        json!({"timestamp":when(age),"type":"response_item","payload":{
            "type":"message","role":"user","id":format!("item-{turn}"),
            "content":[{"type":"input_text","text":format!("<skill>\n<name>review</name>\n<path>{}</path>\nprivate-body\n</skill>",document.display())}]
        }}),
    ]
}

fn claude_call(lab: &Lab, key: &str, success: bool) -> Vec<Value> {
    vec![
        json!({"type":"assistant","sessionId":"a","timestamp":when(1),"cwd":lab.dir,
            "message":{"content":[{"type":"tool_use","id":key,"name":"Skill","input":{"skill":"review","args":"private-argument"}}]}}),
        json!({"type":"user","uuid":format!("result-{key}"),"sessionId":"a","timestamp":when(1),
            "message":{"content":[{"type":"tool_result","tool_use_id":key,"is_error":!success}]},
            "toolUseResult":{"success":success,"commandName":"review"}}),
    ]
}

#[test]
fn claude_links_tool_result_and_meta_and_ignores_failed_or_unfinished_calls() {
    let lab = Lab::new();
    let doc = lab.skill(".claude/skills/review", "review", "");
    let mut rows = claude_call(&lab, "good", true);
    rows.push(json!({"type":"user","isMeta":true,"timestamp":when(1),"sessionId":"a","cwd":lab.dir,
        "sourceToolUseID":"good","invokedSkill":{"name":"review","path":doc},
        "message":{"content":[{"type":"text","text":format!("Base directory for this skill: {}\nprivate-body",doc.parent().unwrap().display())}]}}));
    rows.extend(claude_call(&lab, "failed", false));
    rows.push(claude_call(&lab, "interrupted", true)[0].clone());
    rows.push(
        json!({"type":"user","timestamp":when(0),"message":{"content":"I typed /review. Did it run?"}}),
    );
    rows.push(json!({"type":"attachment","attachment":{"type":"invoked_skills","skills":[{"name":"review","path":doc}]}}));
    lab.put(".claude/projects/example/agent.jsonl", &lines(&rows));
    lab.put(".claude/projects/example/fork/subagents/agent-copy.jsonl", &lines(&rows));
    let inv = lab.project();
    let act = Archive::read(&lab.paths).match_inventory(&inv);
    let list = act.visits(skill(&inv, Harness::Claude, "review"), None).collect::<Vec<_>>();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].trigger, Trigger::Automatic);
    assert!(list[0].in_project);
}

#[test]
fn claude_slash_dispatch_needs_instructions_and_respects_the_actual_document() {
    let lab = Lab::new();
    let personal = lab.skill(".claude/skills/review", "review", "");
    let local = lab.skill("repository/app/.claude/skills/review", "review", "");
    let rows = vec![
        json!({"type":"user","uuid":"slash","sessionId":"s","timestamp":when(2),"message":{"content":"<command-name>/review</command-name><command-message>review</command-message>"}}),
        json!({"type":"user","uuid":"injection","parentUuid":"slash","sessionId":"s","timestamp":when(2),"cwd":lab.dir,"isMeta":true,
             "message":{"content":format!("Base directory for this skill: {}\ncontent",local.parent().unwrap().display())}}),
        json!({"type":"user","uuid":"just-a-command","timestamp":when(0),"message":{"content":"<command-name>/review</command-name>"}}),
        json!({"type":"user","uuid":"pasted","timestamp":when(0),"message":{"content":format!("Base directory for this skill: {}",personal.parent().unwrap().display())}}),
    ];
    let mut contents = lines(&rows);
    contents.push_str(&lines(&claude_call(&lab, "ambiguous", true)));
    lab.put(".claude/projects/example/a.jsonl", &contents);
    let inv = lab.project();
    let a = Archive::read(&lab.paths).match_inventory(&inv);
    for (i, item) in inv.items.iter().enumerate().filter(|(_, it)| it.kind == Kind::Skill) {
        if item.source == personal {
            assert_eq!(a.visits(i, None).count(), 0);
        }
        if item.source == local {
            let hits = Stats::from_visits(a.visits(i, None));
            assert_eq!(hits.explicit, 1);
            assert_eq!(hits.uses(), 1);
        }
    }
}

#[test]
fn codex_reads_plain_and_multiframe_archived_zstd_per_turn_and_workspace() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let mut rows = vec![
        json!({"type":"session_meta","payload":{"id":"codex-a","cwd":lab.dir}}),
        json!({"type":"response_item","timestamp":when(0),"payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"$review"}]}}),
        json!({"type":"response_item","timestamp":when(0),"payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":format!("<skills_instructions><skill><name>review</name><path>{}</path></skill></skills_instructions>",doc.display())}]}}),
    ];
    rows.extend(injected(&lab.dir.join("child"), &doc, "1", 0));
    rows.extend(injected(&lab.dir.join("child"), &doc, "1", 0));
    rows.extend(injected(&lab.root.join("app-other"), &doc, "2", 6));
    rows.extend(injected(&lab.dir, &doc, "3", 7));
    rows.extend(injected(&lab.dir, &doc, "4", 13));
    rows.extend(injected(&lab.dir, &doc, "5", 27));
    rows.extend(injected(&lab.dir, &doc, "6", 28));
    rows.extend(injected(&lab.dir, &lab.root.join("other/SKILL.md"), "7", 0));
    lab.put(".codex/sessions/2026/12/plain.jsonl", &lines(&rows));
    let archived = lab.put(".codex/archived_sessions/a.jsonl.zst", "");
    let chunks = [
        lines(&[json!({"type":"session_meta","payload":{"id":"codex-b"}})]),
        lines(&injected(&lab.dir, &doc, "archived", 0)),
    ];
    let compressed: Vec<_> =
        chunks.iter().flat_map(|data| zstd::encode_all(data.as_bytes(), 1).unwrap()).collect();
    fs::write(archived, compressed).unwrap();
    let inv = lab.project();
    let index = skill(&inv, Harness::Codex, "review");
    let archive = Archive::read(&lab.paths);
    assert_eq!(archive.files, 2);
    assert_eq!(archive.incomplete, 0);
    let a = archive.match_inventory(&inv);
    let hits = Stats::from_visits(a.visits(index, None));
    assert_eq!((hits.explicit, hits.sessions), (7, 2));
    for (period, here, all) in [
        (Period::Week, 2, 3),
        (Period::Fortnight, 4, 5),
        (Period::Month, 5, 6),
        (Period::ThreeMonths, 6, 7),
        (Period::SixMonths, 6, 7),
    ] {
        let heat = a.calendar(index, None, period, false);
        assert!(heat.has_history);
        assert_eq!(heat.project.iter().sum::<u32>(), here);
        assert_eq!(heat.global.iter().sum::<u32>(), all);
        assert_eq!(heat.global.last(), Some(&2));
    }
    let global = lab.global();
    let ga = archive.match_inventory(&global);
    let counts = ga.calendar(skill(&global, Harness::Codex, "review"), None, Period::Month, false);
    assert_eq!(counts.global.iter().sum::<u32>(), 6);
    assert_eq!(counts.project.iter().sum::<u32>(), 0);
}

fn codex_tool(turn: &str, name: &str, args: Value, output: Value) -> [Value; 3] {
    [
        json!({"type":"event_msg","payload":{"type":"task_started","turn_id":turn}}),
        json!({"type":"response_item","timestamp":when(1),"payload":{
            "type":"function_call","name":name,"arguments":args.to_string(),"call_id":turn}}),
        json!({"type":"response_item","timestamp":when(1),"payload":{
            "type":"function_call_output","output":output,"call_id":turn}}),
    ]
}

#[test]
fn codex_counts_one_use_per_turn_and_never_promotes_a_shell_read() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let mut rows = vec![json!({"type":"session_meta","payload":{"id":"codex","cwd":lab.dir}})];
    let read = json!({"cmd":format!("cat '{}'",doc.display())});
    let ok = json!("Process exited with code 0\nOutput:\n---\nname: review");
    let primary = json!({"package":"review","resource":"SKILL.md"});
    rows.extend(codex_tool("one", "exec_command", read.clone(), ok.clone()));
    rows.extend(injected(&lab.dir, &doc, "one", 1));
    rows.extend(codex_tool(
        "two",
        "skills.read",
        primary.clone(),
        json!({"content":[{"type":"text","text":"body"}]}),
    ));
    rows.extend(codex_tool("two", "exec_command", read.clone(), ok.clone()));
    rows.extend(codex_tool(
        "three",
        "shell",
        json!({"command":["/bin/zsh","-lc","head -n 40 ~/.agents/skills/review/SKILL.md"]}),
        ok.clone(),
    ));
    rows.extend(codex_tool("four","shell_command",json!({"command":"sed -n '1,150p' ./review/SKILL.md","workdir":lab.paths.home.join(".agents/skills")}),ok.clone()));
    rows.push(json!({"type":"turn_context","payload":{"turn_id":"five","cwd":lab.root.join("elsewhere")}}));
    rows.push(json!({"type":"response_item","timestamp":when(1),"payload":{
        "type":"custom_tool_call","name":"exec","call_id":"wrapped","input":"text(await tools.exec_command({cmd:'cat ~/.agents/skills/review/SKILL.md'}))"}}));
    rows.push(json!({"type":"response_item","timestamp":when(1),"payload":{
        "type":"custom_tool_call_output","call_id":"wrapped","output":[{"type":"input_text","text":"Script completed\nOutput:\n---\nname: review"}]}}));
    rows.extend(codex_tool(
        "failed",
        "exec_command",
        read.clone(),
        json!("Process exited with code 1\nOutput:\nno file"),
    ));
    rows.extend(codex_tool(
        "failed-tool",
        "skills.read",
        primary.clone(),
        json!({"isError":true,"content":[]}),
    ));
    rows.extend(codex_tool("also-failed", "skills.read", primary.clone(), json!("{\"isError\":true}")));
    rows.extend(codex_tool(
        "paged",
        "skills.read",
        json!({"package":"review","resource":"SKILL.md","cursor":"abc"}),
        ok.clone(),
    ));
    rows.extend(codex_tool(
        "ref",
        "skills.read",
        json!({"package":"review","resource":"references/readme.md"}),
        ok.clone(),
    ));
    rows.extend(codex_tool(
        "just-args",
        "exec_command",
        json!({"cmd":"echo ~/.agents/skills/review/SKILL.md"}),
        ok.clone(),
    ));
    rows.extend(codex_tool("interrupted", "exec_command", read, ok).into_iter().take(2));
    lab.put(".codex/sessions/live.jsonl", &lines(&rows));
    let inv = lab.project();
    let index = skill(&inv, Harness::Codex, "review");
    let a = Archive::read(&lab.paths).match_inventory(&inv);
    let all = Stats::from_visits(a.visits(index, None));
    assert_eq!((all.uses(), all.explicit, all.automatic, all.inferred, all.sessions), (5, 1, 1, 3, 1));
    for (enabled, local, global) in [(false, 2, 2), (true, 4, 5)] {
        let map = a.calendar(index, None, Period::Month, enabled);
        assert!(map.has_history);
        assert_eq!(map.inferred, 3);
        assert_eq!(map.project[26], local);
        assert_eq!(map.global[26], global);
    }
}

#[test]
fn session_index_reuses_unchanged_files_and_drops_deleted_ones_without_storing_text() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let one = lines(&injected(&lab.dir, &doc, "private-turn-name", 10));
    let file = lab.put(".codex/sessions/private-session-file.jsonl", &one);
    let content = lines(&claude_call(&lab, "private-tool-key", true));
    lab.put(".claude/projects/example/thread.jsonl", &content);
    let inv = lab.project();
    let index = skill(&inv, Harness::Codex, "review");
    let cold = Archive::read(&lab.paths);
    assert_eq!((cold.files, cold.reused, cold.incomplete, cold.cached), (2, 0, 0, true));
    let warm = Archive::read(&lab.paths);
    assert_eq!((warm.files, warm.reused, warm.incomplete, warm.cached), (2, 2, 0, true));
    let before = warm.match_inventory(&inv);
    let map = before.calendar(index, None, Period::Week, false);
    assert!(map.has_history && map.global.iter().sum::<u32>() == 0);
    assert_eq!(fs::read_to_string(&file).unwrap(), one);
    let cache_dir = &lab.paths.usage_cache;
    for entry in fs::read_dir(cache_dir).unwrap() {
        let path = entry.unwrap().path();
        let data = fs::read(&path).unwrap();
        for token in [
            "private-body",
            "private-turn-name",
            "private-session-file",
            "private-argument",
            "private-tool-key",
            "review",
            "SKILL.md",
            lab.dir.to_str().unwrap(),
        ] {
            assert!(!data.windows(token.len()).any(|part| part == token.as_bytes()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
            assert_eq!(cache_dir.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
    }
    fs::write(&file, one + &lines(&injected(&lab.dir, &doc, "fresh", 0))).unwrap();
    let changed = Archive::read(&lab.paths);
    assert_eq!((changed.files, changed.reused), (2, 1));
    assert_eq!(changed.match_inventory(&inv).visits(index, None).count(), 2);
    fs::remove_file(file).unwrap();
    let removed = Archive::read(&lab.paths);
    assert_eq!((removed.files, removed.reused), (1, 1));
    assert!(!removed.match_inventory(&inv).calendar(index, None, Period::Month, false).has_history);
    let db = rusqlite::Connection::open(cache_dir.join("sessions-v1.sqlite3")).unwrap();
    let remaining: i64 = db.query_row("SELECT count(*) FROM files", [], |row| row.get(0)).unwrap();
    assert_eq!(remaining, 1);
}

#[test]
fn damaged_or_unavailable_data_is_isolated_and_the_cache_is_optional() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let mut text = lines(&injected(&lab.dir, &doc, "one", 0));
    text.push_str("{\"type\":\"turn_context\", torn\n");
    lab.put(".codex/sessions/a.jsonl", &text);
    lab.put(".codex/archived_sessions/bad.jsonl.zst", "invalid zstd");
    lab.put(".codex/sessions/outside.txt", &lines(&injected(&lab.dir, &doc, "outside", 0)));
    #[cfg(unix)]
    {
        let other = lab.put("outside.jsonl", &lines(&injected(&lab.dir, &doc, "link", 0)));
        std::os::unix::fs::symlink(other, lab.paths.codex.join("sessions/link.jsonl")).unwrap();
    }
    fs::write(&lab.paths.usage_cache, "existing file").unwrap();
    let inv = lab.project();
    let archive = Archive::read(&lab.paths);
    assert_eq!((archive.files, archive.incomplete, archive.cached), (1, 2, false));
    assert_eq!(archive.match_inventory(&inv).visits(skill(&inv, Harness::Codex, "review"), None).count(), 1);
    assert_eq!(fs::read_to_string(&lab.paths.usage_cache).unwrap(), "existing file");
}

#[test]
fn writes_and_malformed_references_cannot_become_uses_or_reads() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let mut rows = vec![json!({"type":"session_meta","payload":{"id":"codex","cwd":lab.dir}})];
    for (number, cmd) in [
        "cat temp > ~/.agents/skills/review/SKILL.md",
        "sed -i '' -e 's/old/new/' ~/.agents/skills/review/SKILL.md",
        "cat <<EOF\ncat ~/.agents/skills/review/SKILL.md\nEOF",
        "cat ~/.agents/skills/review/SKILL.md > /dev/null",
        "rg review ~/.agents/skills/review/SKILL.md",
    ]
    .into_iter()
    .enumerate()
    {
        rows.extend(codex_tool(
            &format!("write-{number}"),
            "exec_command",
            json!({"cmd":cmd}),
            json!("Process exited with code 0"),
        ));
    }
    rows.extend(injected(&lab.dir, &doc.with_extension("bak"), "other", 0));
    rows.extend(injected(&lab.dir, std::path::Path::new("skill://other/review/SKILL.md"), "remote", 0));
    lab.put(".codex/sessions/writes.jsonl", &lines(&rows));
    let inv = lab.project();
    let visits = Archive::read(&lab.paths).match_inventory(&inv);
    assert_eq!(visits.visits(skill(&inv, Harness::Codex, "review"), None).count(), 0);
}

#[test]
fn buckets_respect_local_calendar_dates_and_ignore_future_events() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let clock = |days, hour| {
        (Local::now().date_naive() - Days::new(days))
            .and_hms_opt(hour, 30, 0)
            .unwrap()
            .and_local_timezone(Local)
            .earliest()
            .unwrap()
    };
    let as_of = clock(0, 12);
    let mut rows = vec![];
    for (i, ts) in
        [clock(28, 23), clock(27, 4), clock(1, 23), clock(0, 4), clock(0, 13)].into_iter().enumerate()
    {
        let mut messages = injected(&lab.dir, &doc, &i.to_string(), 0);
        messages[1]["timestamp"] = json!(ts.to_utc().to_rfc3339());
        rows.extend(messages);
    }
    lab.put(".codex/sessions/local.jsonl", &lines(&rows));
    let inv = lab.project();
    let i = skill(&inv, Harness::Codex, "review");
    let archive = Archive::read_at(&lab.paths, as_of);
    let hits = archive.match_inventory(&inv);
    let map = hits.calendar(i, None, Period::Month, false);
    assert_eq!(map.global.iter().sum::<u32>(), 3);
    assert_eq!((map.project[0], map.project[26], map.project[27]), (1, 1, 1));
    let later = Archive::read_at(&lab.paths, clock(0, 14));
    assert_eq!(later.reused, 1);
    let updated = later.match_inventory(&inv);
    assert_eq!(updated.visits(i, None).count(), 5);
    assert_eq!(updated.calendar(i, None, Period::Month, false).global.iter().sum::<u32>(), 4);
}

#[test]
fn rolling_months_clamp_month_ends_and_cross_years() {
    let date = |s: &str| s.parse::<NaiveDate>().unwrap();
    for (through, three, six) in [
        ("2026-12-20", "2026-09-21", "2026-06-21"),
        ("2026-01-03", "2025-10-04", "2025-07-04"),
        ("2024-05-31", "2024-03-01", "2023-12-01"),
        ("2024-08-31", "2024-06-01", "2024-03-01"),
        ("2024-02-29", "2023-11-30", "2023-08-30"),
        ("2025-05-30", "2025-03-01", "2024-12-01"),
    ] {
        assert_eq!(Period::ThreeMonths.first_date(date(through)), date(three));
        assert_eq!(Period::SixMonths.first_date(date(through)), date(six));
    }
}

#[test]
fn months_cover_the_first_local_day_and_respect_project_scope_for_both_harnesses() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let other = lab.skill(".claude/skills/review", "review", "");
    let at =
        |s: &str| s.parse::<chrono::NaiveDateTime>().unwrap().and_local_timezone(Local).earliest().unwrap();
    let now = at("2024-08-31T12:00:00");
    let mut codex = Vec::new();
    let mut claude = Vec::new();
    for (key, timestamp, here) in [
        ("too-old", "2024-02-29T23:59:59", true),
        ("six-start", "2024-03-01T00:00:00", true),
        ("three-before", "2024-05-31T23:59:59", false),
        ("three-start", "2024-06-01T00:00:00", false),
        ("recent", "2024-08-31T09:30:00", true),
        ("future", "2024-08-31T12:00:01", true),
    ] {
        let timestamp = at(timestamp).to_utc().to_rfc3339();
        let cwd = if here { &lab.dir } else { &lab.root };
        let mut rows = injected(cwd, &doc, key, 0);
        rows[1]["timestamp"] = json!(timestamp);
        codex.extend(rows);
        claude.push(json!({"type":"user","uuid":key,"sessionId":"session","timestamp":timestamp,
            "cwd":cwd,"invokedSkill":{"name":"review","path":other}}));
    }
    lab.put(".codex/archived_sessions/older.jsonl", &lines(&codex));
    lab.put(".claude/projects/example/older.jsonl", &lines(&claude));
    let inv = lab.project();
    let activity = Archive::read_at(&lab.paths, now).match_inventory(&inv);
    for harness in [Harness::Codex, Harness::Claude] {
        let i = skill(&inv, harness, "review");
        assert_eq!(activity.visits(i, None).count(), 4);
        for (period, len, project, global) in
            [(Period::Month, 28, 1, 1), (Period::ThreeMonths, 92, 1, 2), (Period::SixMonths, 184, 2, 4)]
        {
            let map = activity.calendar(i, None, period, false);
            assert_eq!(map.global.len(), len);
            assert_eq!(map.date(len - 1), now.date_naive());
            assert_eq!(map.project.iter().sum::<u32>(), project);
            assert_eq!(map.global.iter().sum::<u32>(), global);
            if period.weekly() {
                assert_eq!(map.global[0], 1);
            }
        }
    }
}

#[test]
fn old_files_are_indexed_and_a_legacy_short_cache_is_rebuilt_once() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let path = lab.put(".codex/sessions/older.jsonl", &lines(&injected(&lab.dir, &doc, "older", 140)));
    let now = Local::now();
    fs::File::open(&path).unwrap().set_modified((now - Days::new(139)).into()).unwrap();
    let cold = Archive::read_at(&lab.paths, now);
    assert_eq!((cold.files, cold.reused, cold.cached), (1, 0, true));

    // Keep the correct size and timestamp but simulate the old cache's pruned result.
    let db = rusqlite::Connection::open(lab.paths.usage_cache.join("sessions-v1.sqlite3")).unwrap();
    let old = serde_json::to_vec(&json!({"events":[],"incomplete":false})).unwrap();
    assert_eq!(db.execute("UPDATE files SET signals = ?", [old]).unwrap(), 1);
    drop(db);
    let inv = lab.project();
    let i = skill(&inv, Harness::Codex, "review");
    for reused in [0, 1] {
        let archive = Archive::read_at(&lab.paths, now);
        assert_eq!((archive.files, archive.reused, archive.incomplete), (1, reused, 0));
        let activity = archive.match_inventory(&inv);
        let short = activity.calendar(i, None, Period::ThreeMonths, false);
        assert!(short.has_history && short.global.iter().all(|n| *n == 0));
        let long = activity.calendar(i, None, Period::SixMonths, false);
        assert_eq!(long.project.iter().sum::<u32>(), 1);
    }
}

#[cfg(unix)]
#[test]
fn linked_skill_preserves_harness_identity_and_ignores_out_of_scope_name_matches() {
    let lab = Lab::new();
    let doc = lab.skill(".agents/skills/review", "review", "");
    let link = lab.paths.claude.join("skills/review");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(doc.parent().unwrap(), &link).unwrap();
    let mut claude = vec![
        json!({"type":"user","uuid":"event-a","sessionId":"a","timestamp":when(2),"cwd":lab.dir.join("deep"),
               "invokedSkill":{"name":"review","path":doc}}),
        json!({"type":"user","uuid":"event-b","sessionId":"a","timestamp":when(5),"cwd":lab.root.join("app-other"),
               "invokedSkill":{"name":"review","path":link}}),
    ];
    let mut call = claude_call(&lab, "other-skill", true);
    lab.skill("repository/app/.claude/skills/personal-only", "personal-only", "");
    call[0]["cwd"] = json!(lab.root.join("app-other"));
    call[0]["message"]["content"][0]["input"]["skill"] = json!("personal-only");
    call[1]["toolUseResult"]["commandName"] = json!("personal-only");
    claude.extend(call);
    lab.put(".claude/projects/example/agent.jsonl", &lines(&claude));
    let mut codex = vec![json!({"type":"session_meta","payload":{"id":"a","cwd":lab.dir}})];
    codex.extend(injected(&lab.dir, &doc, "codex", 1));
    lab.put(".codex/archived_sessions/saved.jsonl", &lines(&codex));
    let inv = lab.project();
    let a = Archive::read(&lab.paths).match_inventory(&inv);
    let user = skill(&inv, Harness::Claude, "review");
    let peer = skill(&inv, Harness::Codex, "review");
    let both = Stats::from_visits(a.visits(user, Some(peer)));
    assert_eq!((both.claude, both.codex, both.unknown, both.sessions), (2, 1, 2, 2));
    assert_eq!(a.visits(user, Some(peer)).map(|v| v.age_days).collect::<Vec<_>>(), [1, 2, 5]);
    assert_eq!(a.visits(user, Some(peer)).filter(|v| v.in_project).count(), 2);
    assert_eq!(a.visits(skill(&inv, Harness::Claude, "personal-only"), None).count(), 0);
}
