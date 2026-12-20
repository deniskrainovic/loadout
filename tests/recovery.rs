mod common;
use agent_workspace::{Harness::*, Kind::*, Status, history::History};
use common::*;
use std::fs;

#[test]
fn remove_and_restore_a_skill_bundle_including_assets_after_restart() {
    let lab = Lab::new();
    let path = lab.skill("repository/app/.claude/skills/preview", "preview", "");
    let asset = lab.put("repository/app/.claude/skills/preview/assets/helper.sh", "do nothing\n");
    let inv = lab.project();
    let skill = source(&inv, Claude, &path);
    let entry = lab.history().delete(skill).unwrap();
    assert!(!path.parent().unwrap().exists());
    assert_eq!(lab.history().entries().unwrap().len(), 1);
    assert_eq!(lab.project().items.iter().filter(|i| i.kind == Skill).count(), 0);
    lab.history().undo(&entry.id).unwrap();
    assert_eq!(fs::read_to_string(asset).unwrap(), "do nothing\n");
    assert_eq!(fs::read_to_string(path).unwrap(), skill.preview.as_ref());
    assert!(lab.history().entries().unwrap().is_empty());
    assert!(lab.history().undo(&entry.id).is_err());
}

#[test]
fn restores_a_single_skill_saved_before_grouped_removals() {
    let lab = Lab::new();
    let id = "change-previous";
    let target = lab.paths.claude.join("skills/review");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    let text = "---\nname: review\ndescription: Check changes\n---\nOriginal instructions\n";
    let record = serde_json::json!({
        "id": id, "time_ms": 2024, "title": "review",
        "harness": "Claude", "scope": "User", "kind": "Skill",
        "target": target, "link": false, "link_hash": null,
        "property": null, "before": blake3::hash(text.as_bytes()).to_hex().to_string(),
        "after": null
    });
    let dir = lab.paths.history.join(id);
    fs::create_dir_all(dir.join("original")).unwrap();
    fs::write(dir.join("entry.json"), record.to_string()).unwrap();
    fs::write(dir.join("original/SKILL.md"), text).unwrap();
    let entries = lab.history().entries().unwrap();
    assert_eq!(entries.len(), 1);
    assert!(!entries[0].is_group());
    lab.history().undo(id).unwrap();
    assert_eq!(fs::read_to_string(target.join("SKILL.md")).unwrap(), text);
    assert!(lab.history().entries().unwrap().is_empty());
}

#[test]
fn loadout_keeps_overlapping_journal_ids_distinct_and_restores_each_in_place() {
    let lab = Lab::new();
    let first = lab.skill(".claude/skills/first", "first", "");
    let second = lab.skill(".agents/skills/second", "second", "");
    let old = History::new(&lab.paths.previous_history);
    let app = History::for_app(&lab.paths);
    assert!(app.entries().unwrap().is_empty());
    assert!(!app.location().exists() && !old.location().exists());
    let before = old.delete(source(&lab.global(), Claude, &first)).unwrap();
    assert_eq!(app.entries().unwrap().len(), 1);
    assert!(!app.location().exists());
    let after = app.delete(source(&lab.global(), Codex, &second)).unwrap();

    // Both apps own their IDs independently. Simulate a collision without
    // relying on chance or on the precision of the system clock.
    let dir = old.location().join(&after.id);
    fs::rename(old.location().join(&before.id), &dir).unwrap();
    let mut record = before;
    record.id = after.id.clone();
    record.time_ms = 1;
    fs::write(dir.join("entry.json"), serde_json::to_vec(&record).unwrap()).unwrap();

    let changes = app.entries().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].id, after.id);
    assert_ne!(changes[1].id, after.id);
    assert_eq!(app.location_for(&changes[0].id), app.location());
    assert_eq!(app.location_for(&changes[1].id), old.location());
    assert_eq!(app.undo(&changes[1].id).unwrap().id, changes[1].id);
    assert!(first.exists() && !second.exists() && old.entries().unwrap().is_empty());
    assert!(app.undo(&changes[1].id).is_err());
    assert!(app.location().join(&after.id).join("original/SKILL.md").is_file());
    app.undo(&changes[0].id).unwrap();
    assert!(second.exists() && app.entries().unwrap().is_empty());
}

#[test]
fn an_unreadable_history_does_not_hide_entries_from_the_other_app() {
    for previous_unreadable in [true, false] {
        let lab = Lab::new();
        let (bad, good) = if previous_unreadable {
            (&lab.paths.previous_history, &lab.paths.history)
        } else {
            (&lab.paths.history, &lab.paths.previous_history)
        };
        fs::write(bad, "occupied").unwrap();
        let path = lab.skill(".claude/skills/test", "test", "");
        History::new(good).delete(source(&lab.global(), Claude, &path)).unwrap();
        let app = History::for_app(&lab.paths);
        let mut warnings = Vec::new();
        let entries = app.entries_with_warnings(&mut warnings).unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(entries.len(), 1);
        app.undo(&entries[0].id).unwrap();
        assert!(path.exists());
        assert_eq!(fs::read_to_string(bad).unwrap(), "occupied");
    }
}

#[test]
fn json_property_roundtrip_preserves_every_other_value_and_format() {
    let lab = Lab::new();
    let original = "{\n  \"model\": \"demo\",\n  \"env\": { \"DO_NOT_TOUCH\": \"secret\", \"REMOVE\": \"secret\" },\n  \"extra\": 12\n}\n";
    let p = lab.put(".claude/settings.json", original);
    let inv = lab.global();
    let entry = lab.history().delete(item(&inv, Claude, Setting, "env.REMOVE")).unwrap();
    let after = fs::read_to_string(&p).unwrap();
    assert!(!after.contains("REMOVE"));
    assert!(after.contains("\"DO_NOT_TOUCH\": \"secret\""));
    assert!(after.contains("  \"model\": \"demo\",\n"));
    let dir = lab.paths.history.join(&entry.id);
    assert_eq!(fs::read_to_string(dir.join("original")).unwrap(), original);
    let journal = fs::read_to_string(dir.join("entry.json")).unwrap();
    assert!(!journal.contains("secret"));
    lab.history().undo(&entry.id).unwrap();
    assert_eq!(fs::read_to_string(p).unwrap(), original);
}

#[test]
fn deleting_individual_mcp_and_hook_records_leaves_siblings() {
    let lab = Lab::new();
    let p = lab.put(
        ".claude.json",
        r#"{"account":{"id":"do-not-edit"},"mcpServers":{"x":{"command":"node"},"y":{"command":"node"}}}"#,
    );
    let h = lab.put(
        ".claude/settings.json",
        r#"{"hooks":{"PreToolUse":[{"matcher":"Write","hooks":[{"type":"command","command":"a"},{"type":"command","command":"b"}]}]}}"#,
    );
    let inv = lab.global();
    let server = lab.history().delete(item(&inv, Claude, Server, "x")).unwrap();
    assert_eq!(
        fs::read_to_string(&p).unwrap(),
        r#"{"account":{"id":"do-not-edit"},"mcpServers":{"y":{"command":"node"}}}"#
    );
    let hook = lab.history().delete(item(&inv, Claude, Hook, "PreToolUse")).unwrap();
    assert!(!fs::read_to_string(&h).unwrap().contains("\"a\""));
    assert!(fs::read_to_string(&h).unwrap().contains("\"b\""));
    lab.history().undo(&hook.id).unwrap();
    lab.history().undo(&server.id).unwrap();
    assert_eq!(lab.global().items.iter().filter(|i| i.kind == Hook).count(), 2);
}

#[test]
fn toml_deletion_preserves_comments_and_is_ordered_per_file() {
    let lab = Lab::new();
    let contents = "# A note\nmodel = 'test'\n[features]\n# keep this\nb = true\nc = false\n[mcp_servers.draw]\ncommand = 'tool'\n";
    let p = lab.put(".codex/config.toml", contents);
    let first = lab.history().delete(item(&lab.global(), Codex, Setting, "features.c")).unwrap();
    assert!(fs::read_to_string(&p).unwrap().contains("# keep this\nb = true"));
    let second = lab.history().delete(item(&lab.global(), Codex, Server, "draw")).unwrap();
    assert!(!fs::read_to_string(&p).unwrap().contains("draw"));
    assert!(lab.history().undo(&first.id).is_err());
    lab.history().undo(&second.id).unwrap();
    lab.history().undo(&first.id).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), contents);
}

#[test]
fn prevents_stale_edit_and_refuses_to_replace_new_user_changes() {
    let lab = Lab::new();
    let path = lab.put(".codex/config.toml", "model='one'\n");
    let inv = lab.global();
    fs::write(&path, "model='two'\n").unwrap();
    assert!(lab.history().delete(item(&inv, Codex, Setting, "model")).is_err());
    let a = lab.history().delete(item(&lab.global(), Codex, Setting, "model")).unwrap();
    fs::write(&path, "model='three'\n").unwrap();
    assert!(lab.history().undo(&a.id).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "model='three'\n");
    assert_eq!(lab.history().entries().unwrap().len(), 1);
}

#[test]
fn moves_config_file_only_when_whole_file_is_selected() {
    let lab = Lab::new();
    let path = lab.put(".claude/settings.json", "{\"model\": \"abc\"}");
    let entry = lab.history().delete(item(&lab.global(), Claude, Config, "settings.json")).unwrap();
    assert!(!path.exists());
    fs::write(&path, "{}").unwrap();
    assert!(lab.history().undo(&entry.id).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{}");
    fs::remove_file(&path).unwrap();
    lab.history().undo(&entry.id).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\"model\": \"abc\"}");
}

#[cfg(unix)]
#[test]
fn shared_symlink_roundtrip_preserves_relative_target_and_dangling_links() {
    use std::os::unix::fs::symlink;
    let lab = Lab::new();
    let original = lab.skill(".agents/skills/foo", "foo", "");
    let root = lab.paths.claude.join("skills");
    fs::create_dir_all(&root).unwrap();
    symlink("../../.agents/skills/foo", root.join("foo")).unwrap();
    symlink("../../.agents/skills/missing", root.join("missing")).unwrap();
    let inv = lab.global();
    for name in ["foo", "missing"] {
        let row = item(&inv, Claude, Skill, name);
        assert!(row.deletes_link());
        let entry = lab.history().delete(row).unwrap();
        assert!(!root.join(name).is_symlink());
        assert!(original.is_file());
        lab.history().undo(&entry.id).unwrap();
        assert_eq!(
            root.join(name).read_link().unwrap(),
            std::path::PathBuf::from(format!("../../.agents/skills/{name}"))
        );
    }
}

#[cfg(unix)]
#[test]
fn linked_parents_are_read_only_and_link_substitution_is_rejected() {
    use std::os::unix::fs::symlink;
    let lab = Lab::new();
    lab.put("repository/app/.claude/settings.json", "{\"model\":\"one\"}");
    let inv = lab.project();
    let dir = lab.dir.join(".claude");
    let redirected = lab.paths.home.join("redirected");
    fs::rename(&dir, &redirected).unwrap();
    symlink(&redirected, &dir).unwrap();
    assert!(lab.history().delete(item(&inv, Claude, Setting, "model")).is_err());
    assert!(!item(&lab.project(), Claude, Setting, "model").can_delete());
    assert!(redirected.join("settings.json").is_file());
}

#[test]
fn invalid_managed_and_forged_records_are_not_deletable() {
    let lab = Lab::new();
    lab.put("system/codex/config.toml", "model='one'\n");
    let inv = lab.global();
    assert!(lab.history().delete(item(&inv, Codex, Setting, "model")).is_err());
    assert!(lab.history().undo("../../.codex/config.toml").is_err());
    assert!(lab.history().entries().unwrap().is_empty());
}

#[test]
fn remove_last_toml_array_of_tables_or_dotted_key_without_losing_neighbors() {
    let lab = Lab::new();
    let data = "nested.test = 'hi'\nmodel = 'small'\n[[skills.config]]\nname='release'\nenabled=false\n";
    let p = lab.put(".codex/config.toml", data);
    for name in ["skills.config[0]", "nested.test"] {
        let entry = lab.history().delete(item(&lab.global(), Codex, Setting, name)).unwrap();
        assert!(fs::read_to_string(&p).unwrap().contains("model = 'small'"));
        lab.history().undo(&entry.id).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), data);
    }
}

#[test]
fn codex_document_directly_at_the_root_never_takes_the_collection() {
    let lab = Lab::new();
    let root = lab.skill(".agents/skills", "top", "");
    let other = lab.skill(".agents/skills/skills", "named-skills", "");
    let inv = lab.global();
    let top = source(&inv, Codex, &root);
    assert_eq!(top.target(), root);
    let entry = lab.history().delete(top).unwrap();
    assert!(other.exists());
    lab.history().undo(&entry.id).unwrap();
    let child = source(&inv, Codex, &other);
    assert_eq!(child.target(), other.parent().unwrap());
    assert!(root.exists());
}

#[test]
fn one_corrupt_record_does_not_hide_unrelated_recovery_entries() {
    let lab = Lab::new();
    let a = lab.skill(".claude/skills/first", "first", "");
    let b = lab.skill(".claude/skills/second", "second", "");
    let inv = lab.global();
    let damaged = lab.history().delete(source(&inv, Claude, &a)).unwrap();
    let valid = lab.history().delete(source(&inv, Claude, &b)).unwrap();
    let dir = lab.paths.history.join(&damaged.id);
    fs::write(dir.join("entry.json"), "broken").unwrap();
    let mut warnings = vec![];
    let entries = lab.history().entries_with_warnings(&mut warnings).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(warnings.len(), 1);
    assert_eq!(entries[0].id, valid.id);
    lab.history().undo(&valid.id).unwrap();
    assert!(b.exists());
    assert!(dir.join("original/SKILL.md").is_file());
    assert!(lab.history().undo(&damaged.id).is_err());
}

#[test]
fn replaced_recovery_document_is_not_put_back_into_the_workspace() {
    let lab = Lab::new();
    let original = lab.skill(".agents/skills/one", "one", "");
    let entry = lab.history().delete(source(&lab.global(), Codex, &original)).unwrap();
    let saved = lab.paths.history.join(&entry.id).join("original/SKILL.md");
    fs::write(&saved, "manually edited backup").unwrap();
    assert!(lab.history().undo(&entry.id).is_err());
    assert!(!original.exists());
    assert!(saved.exists());
}

#[cfg(unix)]
#[test]
fn a_replaced_recovery_link_is_not_installed() {
    let lab = Lab::new();
    let target = lab.skill(".agents/skills/first", "first", "");
    let link = lab.paths.claude.join("skills/shared");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(target.parent().unwrap(), &link).unwrap();
    let entry = lab.history().delete(item(&lab.global(), Claude, Skill, "first")).unwrap();
    let saved = lab.paths.history.join(&entry.id).join("original");
    fs::remove_file(&saved).unwrap();
    std::os::unix::fs::symlink(&lab.dir, &saved).unwrap();
    assert!(lab.history().undo(&entry.id).is_err());
    assert!(!link.exists() && target.exists() && saved.is_symlink());
}
#[test]
fn global_claude_preferences_are_individual_and_keep_state_private() {
    let lab = Lab::new();
    let original = r#"{"account":{"id":"private-id"},"copyOnSelect":false,"diffTool":"terminal","other":{"token":"private-id"},"projects":{},"permissionExplainerEnabled":true}"#;
    let file = lab.put(".claude.json", original);
    let misplaced = lab.put(".claude/settings.json", r#"{"copyOnSelect":true}"#);
    let inv = lab.global();
    let preference = inv.items.iter().find(|i| i.name == "copyOnSelect" && i.source == file).unwrap();
    assert_eq!(preference.status, Status::Active);
    assert_eq!(preference.preview.as_ref(), "false");
    assert_eq!(item(&inv, Claude, Setting, "diffTool").summary, "terminal");
    assert_eq!(item(&inv, Claude, Setting, "permissionExplainerEnabled").status, Status::Inactive);
    assert!(
        inv.items
            .iter()
            .any(|i| i.source == misplaced && i.name == "copyOnSelect" && i.status == Status::Inactive)
    );
    assert!(
        !inv.items.iter().any(|i| i.source == file && i.kind == Config || i.preview.contains("private-id"))
    );
    let change = lab.history().delete(preference).unwrap();
    let modified = fs::read_to_string(&file).unwrap();
    assert_eq!(modified, original.replace("\"copyOnSelect\":false,", ""));
    lab.history().undo(&change.id).unwrap();
    assert_eq!(fs::read_to_string(file).unwrap(), original);
}
