mod common;
use agent_workspace::{Harness::*, Inventory, Kind::*, SkillRemoval};
use common::*;
use std::fs;
use std::path::Path;

fn plan<'a>(inventory: &'a Inventory, source: &Path) -> SkillRemoval<'a> {
    let index = inventory.items.iter().position(|i| i.kind == Skill && i.source == source).unwrap();
    inventory.skill_removal(index).expect("a skill installed for both harnesses")
}

#[test]
fn independent_copies_in_the_same_workspace_move_together_and_restore_after_restart() {
    let lab = Lab::new();
    let claude = lab.skill("repository/app/.claude/skills/check", "check", "");
    let codex = lab.skill("repository/app/.agents/skills/check", "check", "license: MIT");
    let extra = lab.skill("repository/app/.codex/skills/also", "check", "description-extra: secondary");
    let helper = lab.put("repository/app/.agents/skills/check/bin/helper", "a supporting file");
    let unrelated = lab.skill("repository/app/.agents/skills/check-other", "check-other", "");
    let parent = lab.skill("repository/.agents/skills/check", "check", "");
    let global = lab.skill(".claude/skills/check", "check", "");
    let nested = lab.skill("repository/app/web/.agents/skills/check", "check", "");
    let command = lab.put("repository/app/.claude/commands/check.md", "Legacy command");
    lab.put(".codex/config.toml", "[[skills.config]]\nname='check'\nenabled=false\n");
    let originals = [&claude, &codex, &extra, &helper].map(|p| (p, fs::read(p).unwrap()));
    let inv = lab.project();
    let remove = plan(&inv, &codex);
    assert_eq!(remove.items().len(), 3);
    let entry = lab.history().delete_skill_for_all(&remove).unwrap();
    assert!(entry.is_group());
    assert_eq!(entry.primary.harness, Codex);
    assert!(originals.iter().all(|(p, _)| !p.exists()));
    for path in [&parent, &global, &nested, &unrelated, &command] {
        assert!(path.exists(), "an unrelated source moved: {}", path.display());
    }
    let dir = lab.paths.history.join(&entry.id);
    assert_eq!(fs::read_to_string(dir.join("original/bin/helper")).unwrap(), "a supporting file");
    let mut entries = lab.history().entries().unwrap();
    assert_eq!(entries.len(), 1);
    let entry = entries.pop().unwrap();
    assert_eq!(entry.originals().count(), 3);
    lab.history().undo(&entry.id).unwrap();
    for (p, data) in originals {
        assert_eq!(fs::read(p).unwrap(), data);
    }
    assert!(lab.history().entries().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_to_a_scanned_skill_is_detached_with_the_bundle_and_undo_preserves_the_link() {
    use std::os::unix::fs::{MetadataExt, symlink};
    for start_with_link in [false, true] {
        let lab = Lab::new();
        let file = lab.skill(".agents/skills/review", "review", "");
        let link = lab.paths.claude.join("skills/review");
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let target = "../../.agents/skills/review";
        symlink(target, &link).unwrap();
        let inode = fs::metadata(&file).unwrap().ino();
        let linked_file = link.join("SKILL.md");
        let inv = lab.global();
        let group = plan(&inv, if start_with_link { &linked_file } else { &file });
        let saved = lab.history().delete_skill_for_all(&group).unwrap();
        assert!(!file.exists() && !link.is_symlink());
        assert_eq!(lab.global().items.iter().filter(|i| i.kind == Skill).count(), 0);
        let dir = lab.paths.history.join(&saved.id);
        let (bundle, pointer) =
            if start_with_link { ("original-2", "original") } else { ("original", "original-2") };
        assert_eq!(fs::metadata(dir.join(bundle).join("SKILL.md")).unwrap().ino(), inode);
        assert_eq!(dir.join(pointer).read_link().unwrap(), Path::new(target));
        lab.history().undo(&saved.id).unwrap();
        assert_eq!(link.read_link().unwrap(), Path::new(target));
        assert_eq!(fs::metadata(linked_file).unwrap().ino(), inode);
    }
}

#[cfg(unix)]
#[test]
fn two_directory_links_leave_their_external_original_in_place() {
    use std::os::unix::fs::symlink;
    let lab = Lab::new();
    let file = lab.put("original/SKILL.md", "---\ndescription: Check files\n---\nHello\n");
    let aliases = [".claude/skills/lint", ".agents/skills/review"].map(|p| lab.paths.home.join(p));
    for path in &aliases {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        symlink(file.parent().unwrap(), path).unwrap();
    }
    let inv = lab.global();
    let remove = plan(&inv, &aliases[0].join("SKILL.md"));
    assert_ne!(remove.items()[0].name, remove.items()[1].name);
    let entry = lab.history().delete_skill_for_all(&remove).unwrap();
    assert!(file.is_file() && aliases.iter().all(|p| !p.is_symlink()));
    assert!(entry.originals().all(|o| o.link));
    lab.history().undo(&entry.id).unwrap();
    assert!(aliases.iter().all(|p| p.is_symlink() && p.join("SKILL.md").is_file()));
}

#[test]
fn an_unrelated_scope_or_protected_installation_is_never_an_extra_target() {
    let lab = Lab::new();
    let local = lab.skill("repository/app/.claude/skills/check", "check", "");
    lab.skill("repository/.agents/skills/check", "check", "");
    lab.skill(".agents/skills/check", "check", "");
    lab.skill("system/claude-code/.claude/skills/check", "check", "");
    lab.skill(".codex/skills/.system/check", "check", "");
    let inv = lab.project();
    assert!(inv.items.iter().enumerate().all(|(i, _)| inv.skill_removal(i).is_none()));
    lab.skill("repository/app/.agents/skills/check", "check", "");
    assert_eq!(plan(&lab.project(), &local).items().len(), 2);
}

#[test]
fn stale_or_occupied_member_never_causes_a_partial_change() {
    let lab = Lab::new();
    let first = lab.skill(".claude/skills/x", "x", "");
    let second = lab.skill(".agents/skills/x", "x", "");
    let inv = lab.global();
    let bytes = fs::read(&second).unwrap();
    fs::write(&second, "changed externally").unwrap();
    assert!(lab.history().delete_skill_for_all(&plan(&inv, &first)).is_err());
    assert!(first.is_file() && second.is_file() && lab.history().entries().unwrap().is_empty());
    fs::write(&second, &bytes).unwrap();
    let saved = lab.history().delete_skill_for_all(&plan(&inv, &first)).unwrap();
    let on_disk = lab.paths.history.join(&saved.id);
    fs::create_dir(second.parent().unwrap()).unwrap();
    fs::write(&second, "replacement").unwrap();
    assert!(lab.history().undo(&saved.id).is_err());
    assert!(!first.exists());
    assert_eq!(fs::read_to_string(&second).unwrap(), "replacement");
    assert!(on_disk.join("original/SKILL.md").exists());
    assert_eq!(fs::read(on_disk.join("original-2/SKILL.md")).unwrap(), bytes);
    fs::rename(second.parent().unwrap(), lab.paths.home.join("keep-replacement")).unwrap();
    lab.history().undo(&saved.id).unwrap();
    assert!(first.exists() && second.exists());
}

#[test]
fn unfinished_group_is_restorable_and_rejects_an_edited_backup() {
    let lab = Lab::new();
    let first = lab.skill(".claude/skills/x", "x", "");
    let second = lab.skill(".agents/skills/x", "x", "");
    let inv = lab.global();
    let saved = lab.history().delete_skill_for_all(&plan(&inv, &first)).unwrap();
    let dir = lab.paths.history.join(&saved.id);
    let backup = dir.join("original-2/SKILL.md");
    let expected = fs::read(&backup).unwrap();
    fs::write(&backup, "different").unwrap();
    assert!(lab.history().undo(&saved.id).is_err());
    assert!(!first.exists() && !second.exists() && backup.exists());
    fs::write(&backup, expected).unwrap();
    // Simulate process interruption between successful exclusive renames.
    fs::rename(dir.join("original"), first.parent().unwrap()).unwrap();
    let mut warnings = Vec::new();
    assert_eq!(lab.history().entries_with_warnings(&mut warnings).unwrap().len(), 1);
    assert_eq!(warnings.len(), 1);
    lab.history().undo(&saved.id).unwrap();
    assert!(first.exists() && second.exists());
}

#[cfg(unix)]
#[test]
fn a_late_rename_failure_rolls_back_the_previous_move() {
    use std::os::unix::fs::PermissionsExt;
    if rustix::process::geteuid().is_root() {
        return; // Root bypasses the directory permission used to force this failure.
    }
    let lab = Lab::new();
    let first = lab.skill(".claude/skills/x", "x", "");
    let second = lab.skill(".agents/skills/x", "x", "");
    let parent = second.parent().unwrap().parent().unwrap();
    let inv = lab.global();
    let removal = plan(&inv, &first);
    fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
    let result = lab.history().delete_skill_for_all(&removal);
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
    assert!(first.exists() && second.exists() && lab.history().entries().unwrap().is_empty());
    let saved = lab.history().delete_skill_for_all(&removal).unwrap();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
    let result = lab.history().undo(&saved.id);
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(result.is_err());
    assert!(!first.exists() && !second.exists() && lab.history().entries().unwrap().len() == 1);
    lab.history().undo(&saved.id).unwrap();
    assert!(first.exists() && second.exists());
}
