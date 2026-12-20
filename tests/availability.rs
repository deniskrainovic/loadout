mod common;
use agent_workspace::{
    Harness::*,
    access::{AccessControl, Mode},
    *,
};
use common::*;
use std::fs;

fn control(lab: &Lab, inv: &Inventory, h: Harness, name: &str) -> AccessControl {
    let i = inv
        .items
        .iter()
        .position(|item| item.kind == Kind::Skill && item.harness == h && item.name == name)
        .unwrap();
    inv.access_control(&lab.paths, i).expect("an editable skill")
}

#[test]
fn claude_project_override_is_local_and_undo_removes_a_new_file() {
    let lab = Lab::new();
    let skill = lab.skill(".claude/skills/pr", "pr", "");
    let inv = lab.project();
    let setting = control(&lab, &inv, Claude, "pr");
    assert_eq!(setting.scope(), Scope::Local);
    assert_eq!(setting.path(), lab.root.join(".claude/settings.local.json"));
    assert!(setting.creates_file());
    let history = lab.history();
    let entry = history.set_access(&setting, Mode::UserOnly).unwrap();
    assert_eq!(source(&lab.project(), Claude, &skill).invocation, Some(Invocation::User));
    assert_eq!(source(&lab.global(), Claude, &skill).invocation, Some(Invocation::Both));
    assert_eq!(lab.history().entries().unwrap().len(), 1);
    let next = control(&lab, &lab.project(), Claude, "pr");
    let second = history.set_access(&next, Mode::Off).unwrap();
    assert_eq!(source(&lab.project(), Claude, &skill).status, Status::Disabled);
    assert!(history.undo(&entry.id).is_err());
    assert_eq!(history.entries().unwrap().first().unwrap().id, second.id);
    history.undo(&second.id).unwrap();
    history.undo(&entry.id).unwrap();
    assert!(!setting.path().exists());
    assert!(!lab.root.join(".claude").exists());
    assert!(skill.is_file());
    assert!(history.entries().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn linked_worktree_shares_main_checkout_preferences_and_codex_trust() {
    let lab = Lab::new();
    let git = lab.put("linked/.git", "gitdir: ../repository/.git/worktrees/linked\n");
    lab.put("repository/.git/worktrees/linked/gitdir", &format!("{}\n", git.display()));
    lab.put("repository/.git/worktrees/linked/commondir", "../..\n");
    let tool = lab.skill("repository/.claude/skills/check", "check", "");
    let main_file = lab.put("repository/.claude/settings.local.json", r#"{"model":"main"}"#);
    let legacy = lab.put("linked/pkg/.claude/settings.local.json", r#"{"model":"legacy"}"#);
    lab.put(".codex/config.toml", &format!("[projects.'{}']\ntrust_level='trusted'\n", lab.root.display()));
    let codex = lab.put("linked/.codex/config.toml", "model='project'\n");
    let dir = lab.paths.home.join("linked/pkg");
    let inv = lab.folder(&dir);
    assert_eq!(source(&inv, Claude, &tool).status, Status::Active);
    assert_eq!(source(&inv, Codex, &codex).status, Status::Active);
    let plan = control(&lab, &inv, Claude, "check");
    assert_eq!(plan.path(), main_file);
    let entry = lab.history().set_access(&plan, Mode::UserOnly).unwrap();
    assert_eq!(source(&lab.folder(&dir), Claude, &tool).invocation, Some(Invocation::User));
    assert_eq!(fs::read_to_string(&legacy).unwrap(), r#"{"model":"legacy"}"#);
    lab.history().undo(&entry.id).unwrap();
    assert_eq!(fs::read_to_string(main_file).unwrap(), r#"{"model":"main"}"#);

    // A forged pointer without a matching back-reference must never redirect edits.
    lab.put("repository/.git/worktrees/linked/gitdir", "/missing-checkout/.git\n");
    lab.skill("linked/.claude/skills/local", "local", "");
    let inv = lab.folder(&dir);
    assert_eq!(
        control(&lab, &inv, Claude, "local").path(),
        lab.paths.home.join("linked/.claude/settings.local.json")
    );
    assert_eq!(source(&inv, Codex, &codex).status, Status::Inactive);
    assert!(!inv.items.iter().any(|i| i.source == tool));
}

#[test]
fn repository_rooted_at_home_keeps_local_overrides_in_the_launch_folder() {
    let lab = Lab::new();
    fs::create_dir_all(lab.paths.home.join(".git")).unwrap();
    let dir = lab.paths.home.join("another-project");
    fs::create_dir_all(&dir).unwrap();
    let personal = lab.skill(".claude/skills/test", "test", "");
    let home_override = lab.put(".claude/settings.local.json", r#"{"skillOverrides":{"test":"off"}}"#);
    let inv = lab.folder(&dir);
    assert_eq!(source(&inv, Claude, &home_override).status, Status::Inactive);
    assert_eq!(source(&inv, Claude, &personal).status, Status::Active);
    let plan = control(&lab, &inv, Claude, "test");
    assert_eq!(plan.path(), dir.join(".claude/settings.local.json"));
}

#[test]
fn claude_update_preserves_siblings_and_restores_exact_bytes() {
    let lab = Lab::new();
    lab.skill(".claude/skills/test", "test", "");
    let original = "{\n  \"model\": \"demo\",\n  \"skillOverrides\": { \"another\": \"off\", \"test\": \"user-invocable-only\" }\n}\n";
    let p = lab.put(".claude/settings.json", original);
    let control = control(&lab, &lab.global(), Claude, "test");
    assert_eq!(control.current(), Mode::UserOnly);
    let entry = lab.history().set_access(&control, Mode::On).unwrap();
    assert_eq!(fs::read_to_string(&p).unwrap(), original.replace("user-invocable-only", "on"));
    lab.history().undo(&entry.id).unwrap();
    assert_eq!(fs::read_to_string(p).unwrap(), original);
}

#[test]
fn nested_skill_preferences_are_keyed_by_the_resolved_command() {
    let lab = Lab::new();
    let root = lab.skill("repository/.claude/skills/check", "check", "");
    let nested = lab.skill("repository/app/.claude/skills/check", "check", "");
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &nested).name, "app:check");
    let nested_plan = control(&lab, &inv, Claude, "app:check");
    let edit = lab.history().set_access(&nested_plan, Mode::UserOnly).unwrap();
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &nested).invocation, Some(Invocation::User));
    assert_eq!(source(&inv, Claude, &root).invocation, Some(Invocation::Both));
    let root_plan = control(&lab, &inv, Claude, "check");
    let second = lab.history().set_access(&root_plan, Mode::Off).unwrap();
    let inv = lab.project();
    assert_eq!(source(&inv, Claude, &root).status, Status::Disabled);
    assert_eq!(source(&inv, Claude, &nested).status, Status::Active);
    assert_eq!(source(&inv, Claude, &nested).invocation, Some(Invocation::User));
    assert_eq!(control(&lab, &inv, Claude, "app:check").current(), Mode::UserOnly);
    lab.history().undo(&second.id).unwrap();
    lab.history().undo(&edit.id).unwrap();
    assert_eq!(source(&lab.project(), Claude, &nested).invocation, Some(Invocation::Both));
}

#[test]
fn codex_path_rule_limits_the_change_to_one_skill_with_a_shared_name() {
    let lab = Lab::new();
    let first = lab.skill(".agents/skills/first", "same", "");
    let second = lab.skill("repository/app/.agents/skills/second", "same", "");
    let original = "# preserve this\nmodel = 'test'\n[[skills.config]]\nname='same'\nenabled=false\n";
    let cfg = lab.put(".codex/config.toml", original);
    let inv = lab.project();
    let chosen = inv.items.iter().position(|i| i.source == second).unwrap();
    let plan = inv.access_control(&lab.paths, chosen).unwrap();
    let entry = lab.history().set_access(&plan, Mode::On).unwrap();
    let inv = lab.project();
    assert_eq!(source(&inv, Codex, &first).status, Status::Disabled);
    assert_eq!(source(&inv, Codex, &second).status, Status::Active);
    let next =
        inv.access_control(&lab.paths, inv.items.iter().position(|i| i.source == second).unwrap()).unwrap();
    let entry2 = lab.history().set_access(&next, Mode::Off).unwrap();
    let text = fs::read_to_string(&cfg).unwrap();
    assert_eq!(text.matches("[[skills.config]]").count(), 2);
    assert!(text.contains("# preserve this"));
    lab.history().undo(&entry2.id).unwrap();
    lab.history().undo(&entry.id).unwrap();
    assert_eq!(fs::read_to_string(cfg).unwrap(), original);
}

#[test]
fn codex_inline_config_and_unrelated_sections_survive_an_override() {
    for original in [
        "skills = { config = [] }\n[features]\nxyz = true\n",
        "[skills]\nconfig = [{name='some',enabled=false}]\n",
        "[skills.bundled]\nenabled=false\n",
        "# keep me\n[features]\nxyz = true\n",
    ] {
        let lab = Lab::new();
        lab.skill(".agents/skills/test", "test", "");
        let path = lab.put(".codex/config.toml", original);
        let plan = control(&lab, &lab.global(), Codex, "test");
        let entry = lab.history().set_access(&plan, Mode::Off).unwrap();
        assert_eq!(item(&lab.global(), Codex, Kind::Skill, "test").status, Status::Disabled);
        let next = control(&lab, &lab.global(), Codex, "test");
        let entry2 = lab.history().set_access(&next, Mode::On).unwrap();
        assert_eq!(item(&lab.global(), Codex, Kind::Skill, "test").status, Status::Active);
        lab.history().undo(&entry2.id).unwrap();
        lab.history().undo(&entry.id).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }
}

#[test]
fn stale_or_managed_preferences_are_protected() {
    let lab = Lab::new();
    let skill = lab.skill(".claude/skills/test", "test", "");
    let plan = control(&lab, &lab.global(), Claude, "test");
    let cfg = lab.put(".claude/settings.json", "{}");
    assert!(lab.history().set_access(&plan, Mode::Off).is_err());
    let plan = control(&lab, &lab.global(), Claude, "test");
    fs::write(&skill, "changed").unwrap();
    assert!(lab.history().set_access(&plan, Mode::Off).is_err());
    assert_eq!(fs::read_to_string(cfg).unwrap(), "{}");
    lab.put("system/claude-code/managed-settings.json", r#"{"skillOverrides":{"test":"off"}}"#);
    let inv = lab.global();
    let i = inv.items.iter().position(|it| it.source == skill).unwrap();
    assert!(inv.access_control(&lab.paths, i).is_none());
}

#[test]
fn undo_of_created_file_never_removes_later_user_edits() {
    let lab = Lab::new();
    lab.skill(".agents/skills/ops", "ops", "");
    let plan = control(&lab, &lab.global(), Codex, "ops");
    let entry = lab.history().set_access(&plan, Mode::Off).unwrap();
    assert!(entry.created);
    fs::write(plan.path(), "model = 'new'").unwrap();
    assert!(lab.history().undo(&entry.id).is_err());
    assert_eq!(fs::read_to_string(plan.path()).unwrap(), "model = 'new'");
}

#[cfg(unix)]
#[test]
fn access_change_does_not_follow_replaced_parent_links() {
    let lab = Lab::new();
    lab.skill(".agents/skills/test", "test", "");
    let plan = control(&lab, &lab.global(), Codex, "test");
    std::os::unix::fs::symlink(&lab.dir, &lab.paths.codex).unwrap();
    assert!(lab.history().set_access(&plan, Mode::Off).is_err());
    assert!(!lab.dir.join("config.toml").exists());
}
