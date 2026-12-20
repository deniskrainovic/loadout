use super::*;
use rune::{Env, Runtime};

const DEFAULT: (f32, f32) = (1320., 840.);
const SMALL: (f32, f32) = (920., 580.);

fn fixture(size: (f32, f32)) -> Runtime<State> {
    let (temp, paths, project) = demo::create().unwrap();
    let state = State::new(paths, Some(project), Some(temp), false).unwrap();
    let mut rt = app(state).headless_runtime(size, Env::new(true, 1.0));
    rt.frame(0.);
    rt
}
fn selected(s: &State) -> &Item {
    &s.inventory.items[s.current(&s.results()).expect("expected an item")]
}
fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent::from(key));
    rt.frame(1. / 60.);
}
fn find(rt: &mut Runtime<State>, needle: &str) {
    rt.click("search");
    press(rt, Key::Text(needle.into()));
    rt.frame(1. / 60.);
}

fn finish_scan(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while rt.state.scanning() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
        rt.frame(1. / 60.);
    }
    assert!(!rt.state.scanning());
}

#[test]
fn inventory_art_follows_selection_and_leaves_source_and_metadata_clear() {
    for window in [SMALL, DEFAULT] {
        let mut rt = fixture(window);
        assert!(rt.find("equipment").is_some());
        assert_eq!(art::Gear::for_item(selected(&rt.state)), art::Gear::Shield);
        rt.click("access-2");
        let before = selected(&rt.state).source.clone();
        assert_eq!(art::Gear::for_item(selected(&rt.state)), art::Gear::Crystal);
        rt.click("appearance");
        assert_eq!(rt.state.appearance, Some(false));
        assert_eq!(selected(&rt.state).source, before);
        assert!(rt.find("equipment").is_some());
        for key in ["tab-Metadata", "tab-Source"] {
            rt.click(key);
            assert!(rt.find("equipment").is_none());
            assert!(rt.find("copy-source").is_some());
        }
        rt.click("tab-Details");
        rt.click("appearance");
        assert_eq!(rt.state.appearance, Some(true));
        assert!(rt.find("equipment").is_some());
        assert_eq!(selected(&rt.state).source, before);
        rt.click("nav-Setting");
        assert!(rt.find("equipment").is_none());
        assert!(rt.state.history.is_empty());
    }
}

#[test]
fn inventory_labels_and_badges_have_readable_contrast_in_both_themes() {
    fn check(ink: Color, paper: Color) {
        let a = ink.luminance() + 0.05;
        let b = paper.luminance() + 0.05;
        let ratio = a.max(b) / a.min(b);
        assert!(ratio >= 4.5, "{} on {} has contrast {ratio:.2}", ink.hex(), paper.hex());
    }
    for dark in [false, true] {
        let t = Theme::new(dark);
        for paper in [t.bg, t.side, t.panel, t.inset, t.raised, t.selected, t.hover] {
            for ink in [t.text, t.sub, t.muted, t.accent, t.red, t.blue, t.green, t.yellow, t.purple] {
                check(ink, paper);
            }
        }
        for ink in
            Status::ALL.iter().map(|&v| t.status(v)).chain(Invocation::ALL.iter().map(|&v| t.access(v)))
        {
            check(ink, t.badge_fill(ink));
        }
        check(t.on_gold, t.gold);
        check(t.on_gold, t.gold_hover);
    }
}

#[test]
fn open_folder_requests_a_native_directory_and_honors_cancel_and_selection() {
    // The headless driver can simulate a chooser without its desktop
    // implementation. Make dropping the native feature a compile error here.
    let _native = rune::FileDialogs::native();
    let (_tmp, paths, project) = demo::create().unwrap();
    let state = State::new(paths, None, None, false).unwrap();
    let mut rt = app(state).headless_runtime(DEFAULT, Env::new(true, 1.));
    rt.frame(0.);
    rt.click("open-folder");
    let (kind, options) = rt.file_dialog().expect("folder chooser");
    assert_eq!(kind, rune::FileDialogKind::Folder);
    assert!(!rt.file_dialog_multiple());
    assert_eq!(options.title, "Choose a workspace");
    rt.resolve_file_dialog(Some(project.clone())).unwrap();
    rt.frame(1. / 60.);
    assert_eq!(rt.state.inventory.folder.as_ref(), Some(&project));
    assert!(rt.state.inventory.items.iter().any(|i| i.name == "accessibility-audit"));
    rt.click("open-folder");
    assert_eq!(rt.file_dialog().unwrap().1.directory.as_ref(), Some(&project));
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(1. / 60.);
    assert_eq!(rt.state.inventory.folder.as_ref(), Some(&project));
    assert!(rt.state.notice.is_none());
}

#[test]
fn filter_search_harness_and_keyboard_navigation() {
    let mut rt = fixture(SMALL);
    rt.click("access-2");
    assert_eq!(rt.state.results().len(), 2);
    assert_eq!(selected(&rt.state).name, "database-migrate");
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt.state).name, "deploy-preview");
    rt.click("access-3");
    assert_eq!(selected(&rt.state).invocation, Some(Invocation::Agent));
    rt.click("harness-2");
    assert_eq!(rt.state.harness, Some(Harness::Codex));
    find(&mut rt, "$changelog");
    assert_eq!(rt.state.results().len(), 1);
    assert_eq!(selected(&rt.state).name, "changelog");
    // Editing text may never open the removal dialog.
    press(&mut rt, Key::Backspace);
    assert!(rt.state.dialog.is_none());
    press(&mut rt, Key::Escape);
    assert!(rt.state.query.text.is_empty());
    rt.click("open-filters");
    rt.click("origin-Project");
    rt.click("apply-filters");
    assert_eq!(rt.state.results().len(), 5);
    rt.click("tab-Source");
    assert_eq!(rt.state.tab, Tab::Source);
    rt.click("next");
    assert_eq!(rt.state.tab, Tab::Source);
    assert_eq!(selected(&rt.state).name, "changelog");
}

#[test]
fn delete_cancel_undo_and_history_use_the_demo_disk() {
    let mut rt = fixture(DEFAULT);
    let skill = selected(&rt.state).source.clone();
    let before = std::fs::read(&skill).unwrap();
    rt.click("delete");
    assert!(matches!(rt.state.dialog, Some(Dialog::Delete(_))));
    rt.click("cancel");
    assert!(rt.state.history.is_empty() && skill.exists());
    press(&mut rt, Key::Backspace);
    assert!(matches!(rt.state.dialog, Some(Dialog::Delete(_))));
    press(&mut rt, Key::Escape);
    assert!(rt.state.dialog.is_none());
    rt.click("delete");
    rt.click("confirm-delete");
    assert!(!skill.exists());
    assert_eq!(rt.state.history.len(), 1);
    rt.click("toast-undo");
    assert_eq!(std::fs::read(&skill).unwrap(), before);
    assert_eq!(selected(&rt.state).source, skill);
    assert!(rt.state.history.is_empty());
    rt.click("delete");
    rt.click("confirm-delete");
    rt.click("nav-history");
    rt.click("restore");
    assert!(rt.state.history.is_empty());
    assert_eq!(std::fs::read(&skill).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn shared_skill_keeps_harness_specific_actions() {
    let mut rt = fixture(DEFAULT);
    find(&mut rt, "code-review");
    assert_eq!(rt.state.results().len(), 1);
    let link = selected(&rt.state).target().to_owned();
    assert!(link.is_symlink());
    rt.click("peer-Codex");
    let file = selected(&rt.state).source.clone();
    assert_eq!(selected(&rt.state).harness, Harness::Codex);
    assert!(!selected(&rt.state).deletes_link());
    rt.click("peer-Claude");
    rt.click("delete");
    rt.click("confirm-delete");
    assert!(file.is_file() && !link.is_symlink());
    assert_eq!(selected(&rt.state).harness, Harness::Codex);
    rt.click("undo");
    assert_eq!(selected(&rt.state).harness, Harness::Claude);
    assert!(link.is_symlink() && file.is_file());
}

#[test]
fn history_search_and_harness_filters_restore_the_visible_entry() {
    let mut rt = fixture(DEFAULT);
    let claude = selected(&rt.state).source.clone();
    rt.click("delete");
    rt.click("confirm-delete");
    assert_eq!(selected(&rt.state).harness, Harness::Codex);
    let codex = selected(&rt.state).source.clone();
    rt.click("delete");
    rt.click("confirm-delete");
    rt.click("nav-history");
    assert_eq!(rt.state.history_indices(), vec![0, 1]);
    press(&mut rt, Key::Down);
    assert_eq!(rt.state.history_position(&[0, 1]), 1);
    rt.click("harness-2");
    assert_eq!(rt.state.page, Page::History);
    assert_eq!(rt.state.history_indices(), vec![0]);
    find(&mut rt, "audit");
    assert!(rt.state.history_indices().is_empty());
    rt.click("harness-0");
    find(&mut rt, "~/Projects/orbit/.claude/skills");
    assert_eq!(rt.state.history_indices(), vec![1]);
    rt.click("restore");
    assert!(claude.exists() && !codex.exists());
    assert!(rt.state.history_indices().is_empty());
    rt.click("clear-search");
    assert_eq!(rt.state.history_indices(), vec![0]);
    rt.click("restore");
    assert!(codex.exists() && rt.state.history.is_empty());
    rt.click("nav-Skill");
    find(&mut rt, "~/Projects/orbit/.agents/skills/api-contracts");
    assert_eq!(rt.state.results().len(), 1);
    assert_eq!(selected(&rt.state).source, codex);
}

#[cfg(unix)]
#[test]
fn loadout_reveals_and_restores_changes_from_each_apps_own_folder() {
    let (temp, paths, project) = demo::create().unwrap();
    let inv = scan(&paths, Some(&project)).unwrap();
    let index = inv.items.iter().position(|i| i.name == "code-review").unwrap();
    History::new(&paths.previous_history).delete_skill_for_all(&inv.skill_removal(index).unwrap()).unwrap();
    let state = State::new(paths.clone(), Some(project), Some(temp), false).unwrap();
    let mut rt = app(state).headless_runtime(DEFAULT, Env::new(true, 1.));
    rt.frame(0.);
    assert_eq!(rt.state.history.len(), 1);
    assert!(!paths.history.exists());
    rt.click("nav-history");
    find(&mut rt, "no matching changes");
    assert!(rt.state.history_indices().is_empty());
    rt.click("reveal-history");
    assert_eq!(rt.take_path_requests()[0].path, paths.previous_history);
    rt.click("clear-search");
    rt.click("nav-Skill");
    let current = selected(&rt.state).source.clone();
    rt.click("delete");
    rt.click("confirm-delete");
    rt.click("nav-history");
    rt.click("reveal-history");
    assert_eq!(rt.take_path_requests()[0].path, paths.history);
    press(&mut rt, Key::Down);
    rt.click("reveal-history");
    assert_eq!(rt.take_path_requests()[0].path, paths.previous_history);
    rt.click("restore");
    assert!(paths.claude.join("skills/code-review").is_symlink());
    assert!(paths.home.join(".agents/skills/code-review/SKILL.md").is_file());
    assert!(!current.exists());
    rt.click("undo");
    assert!(current.exists() && rt.state.history.is_empty());
}

#[cfg(unix)]
#[test]
fn both_harnesses_can_be_removed_and_restored_from_either_filtered_view() {
    for (size, harness) in [(DEFAULT, "harness-1"), (SMALL, "harness-2")] {
        let mut rt = fixture(size);
        assert!(rt.find("delete-all").is_none());
        rt.click(harness);
        find(&mut rt, "code-review");
        let link = rt.state.paths.claude.join("skills/code-review");
        let folder = rt.state.paths.home.join(".agents/skills/code-review");
        assert!(rt.state.peer(rt.state.current(&rt.state.results()).unwrap()).is_none());
        rt.click("delete-all");
        assert!(matches!(rt.state.dialog, Some(Dialog::DeleteAll(_))));
        rt.click("cancel");
        assert!(link.is_symlink() && folder.is_dir() && rt.state.history.is_empty());
        rt.click("delete-all");
        rt.click("confirm-delete");
        assert!(!link.is_symlink() && !folder.exists());
        assert!(rt.state.results().is_empty());
        assert_eq!(rt.state.history_indices(), vec![0]);
        assert!(rt.state.history[0].is_group());
        rt.click("toast-undo");
        assert!(link.is_symlink() && folder.is_dir() && rt.state.history.is_empty());
        assert_eq!(selected(&rt.state).name, "code-review");
        rt.click("delete-all");
        rt.click("confirm-delete");
        rt.click("nav-history");
        for filter in ["harness-1", "harness-2"] {
            rt.click(filter);
            assert_eq!(rt.state.history_indices(), vec![0]);
        }
        find(&mut rt, "~/.claude/skills/code-review");
        assert_eq!(rt.state.history_indices(), vec![0]);
        rt.click("restore");
        assert!(link.is_symlink() && folder.join("SKILL.md").is_file());
        assert!(rt.state.history.is_empty());
    }
}

#[test]
fn deleting_metadata_never_targets_other_harnesses() {
    let (temp, paths, project) = demo::create().unwrap();
    let extra = project.join(".claude/skills/database-migrate");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(extra.join("SKILL.md"), "---\ndescription: Check database\n---\n").unwrap();
    let state = State::new(paths, Some(project), Some(temp), false).unwrap();
    let mut rt = app(state).headless_runtime(DEFAULT, Env::new(false, 1.));
    rt.frame(0.);
    rt.click("harness-2");
    find(&mut rt, "database-migrate");
    assert!(rt.find("delete-all").is_some());
    rt.click("tab-Metadata");
    assert!(rt.find("delete-all").is_none());
    rt.click("delete");
    rt.click("confirm-delete");
    assert!(extra.join("SKILL.md").exists());
    assert!(selected(&rt.state).source.exists());
    assert!(!rt.state.history[0].is_group());
    rt.click("undo");
    assert!(selected(&rt.state).metadata.is_some());
}

#[test]
fn switch_scope_and_browse_a_source_then_go_back() {
    let mut rt = fixture(DEFAULT);
    let project = rt.state.inventory.folder.clone();
    rt.click("scope");
    rt.click("scope-0");
    assert_eq!(rt.state.inventory.folder, None);
    assert!(rt.state.results().iter().all(|i| !rt.state.inventory.items[*i].scope.project()));
    rt.click("scope");
    rt.click("scope-1");
    assert_eq!(rt.state.inventory.folder, project);
    rt.click("nav-sources");
    rt.click("go-location-0");
    assert_eq!(rt.state.page, Page::Contents);
    assert_eq!(rt.state.results().len(), 4);
    let path = rt.state.paths.claude.join("settings.json");
    assert!(rt.state.results().iter().all(|i| rt.state.inventory.items[*i].source == path));
    rt.click("back");
    assert_eq!(rt.state.page, Page::Sources);
    assert!(rt.state.trail.is_empty());
}

#[test]
fn every_library_section_supports_selection_and_source_preview() {
    let mut rt = fixture(DEFAULT);
    for &kind in Kind::ALL {
        rt.click(&format!("nav-{kind:?}"));
        assert_eq!(rt.state.page, Page::Library(kind));
        assert_eq!(selected(&rt.state).kind, kind);
        rt.click("tab-Source");
        assert_eq!(rt.state.tab, Tab::Source);
        rt.click("tab-Details");
        assert_eq!(rt.state.tab, Tab::Details);
    }
}

#[test]
fn availability_dialog_is_a_draft_until_saved_and_can_be_undone() {
    let mut rt = fixture(DEFAULT);
    let skill = selected(&rt.state).source.clone();
    let config = rt.state.inventory.folder.as_ref().unwrap().join(".claude/settings.local.json");
    let before = std::fs::read(&config).unwrap();
    rt.click("manage-access");
    rt.click("mode-UserOnly");
    assert_eq!(std::fs::read(&config).unwrap(), before);
    rt.click("cancel");
    assert!(rt.state.history.is_empty());
    rt.click("manage-access");
    rt.click("mode-UserOnly");
    rt.click("save-mode");
    assert_eq!(selected(&rt.state).source, skill);
    assert_eq!(selected(&rt.state).invocation, Some(Invocation::User));
    assert_ne!(std::fs::read(&config).unwrap(), before);
    rt.click("toast-undo");
    assert_eq!(std::fs::read(&config).unwrap(), before);
    assert_eq!(selected(&rt.state).invocation, Some(Invocation::Both));
    rt.click("harness-2");
    let codex = selected(&rt.state).source.clone();
    rt.click("manage-access");
    rt.click("mode-Off");
    rt.click("save-mode");
    assert_eq!(selected(&rt.state).source, codex);
    assert_eq!(selected(&rt.state).status, Status::Disabled);
    assert!(codex.is_file());
    rt.click("nav-history");
    rt.click("restore");
    assert!(rt.state.history.is_empty());
    assert!(rt.state.inventory.items.iter().any(|i| i.source == codex && i.status == Status::Active));
}

#[test]
fn back_restores_the_original_filtered_results() {
    let mut rt = fixture(DEFAULT);
    rt.click("nav-Setting");
    rt.click("harness-1");
    find(&mut rt, "effortLevel");
    let name = selected(&rt.state).name.clone();
    let i = rt
        .state
        .inventory
        .items
        .iter()
        .position(|it| it.kind == Kind::Config && it.source == selected(&rt.state).source)
        .unwrap();
    rt.update(move |s, tx| s.jump(i, tx));
    rt.frame(1. / 60.);
    rt.click("browse-entries");
    assert_eq!(rt.state.page, Page::Contents);
    rt.click("back");
    assert_eq!(rt.state.page, Page::Library(Kind::Config));
    rt.click("back");
    assert_eq!(rt.state.page, Page::Library(Kind::Setting));
    assert_eq!(rt.state.harness, Some(Harness::Claude));
    assert_eq!(selected(&rt.state).name, name);
    assert_eq!(rt.state.query.text, "effortLevel");
}

#[test]
fn codex_metadata_preview_has_its_own_removal_and_undo_target() {
    let mut rt = fixture(SMALL);
    rt.click("access-2");
    let skill = selected(&rt.state).source.clone();
    let policy = selected(&rt.state).metadata.as_ref().unwrap().source.clone();
    assert!(policy.is_file() && skill.is_file());
    rt.click("tab-Metadata");
    assert_eq!(rt.state.tab, Tab::Metadata);
    assert_eq!(rt.state.inspected(rt.state.current(&rt.state.results()).unwrap()).source, policy);
    rt.click("delete");
    rt.click("confirm-delete");
    assert!(!policy.exists() && skill.is_file());
    assert_eq!(rt.state.history[0].primary.target, policy);
    rt.click("toast-undo");
    assert!(policy.is_file() && skill.is_file());
    assert_eq!(selected(&rt.state).invocation, Some(Invocation::User));
}

#[test]
fn background_refresh_preserves_typing_in_search() {
    let mut rt = fixture(DEFAULT);
    find(&mut rt, "codeview");
    for _ in 0..4 {
        press(&mut rt, Key::Left);
    }
    rt.update(|s, tx| {
        s.background = true;
        s.refresh(tx);
    });
    finish_scan(&mut rt);
    press(&mut rt, Key::Text("-re".into()));
    assert_eq!(rt.state.query.text, "code-review");
    assert_eq!(selected(&rt.state).name, "code-review");
}

#[test]
fn native_scan_publishes_only_the_last_requested_workspace() {
    let (temp, paths, project) = demo::create().unwrap();
    let state = State::new(paths, Some(project.clone()), Some(temp), true).unwrap();
    assert!(state.scanning() && state.inventory.items.is_empty());
    let mut rt = app(state).headless_runtime(DEFAULT, Env::new(false, 1.));
    rt.frame(0.);
    rt.update(|s, tx| s.change_scope(None, tx));
    rt.update(move |s, tx| s.change_scope(Some(project.clone()), tx));
    rt.update(|s, tx| s.change_scope(None, tx));
    finish_scan(&mut rt);
    assert!(rt.state.inventory.folder.is_none());
    assert!(!rt.state.inventory.items.is_empty());
    assert!(rt.state.inventory.items.iter().all(|item| !item.scope.project()));
}

#[cfg(unix)]
#[test]
fn undo_during_a_background_rescan_preserves_the_newly_requested_workspace() {
    let mut rt = fixture(DEFAULT);
    find(&mut rt, "code-review");
    rt.click("delete-all");
    // Keep the worker from publishing between these events. Even a very fast
    // scan must not hide a lost Undo or a switch back to the previous folder.
    rt.update(|s, tx| {
        s.background = true;
        s.confirm_delete(tx);
        assert!(s.scanning() && s.history.len() == 1);
        let entry = &s.history[0];
        let id = entry.id.clone();
        assert!(entry.is_group() && entry.originals().all(|o| !o.target.exists()));
        assert_eq!(s.notice.as_ref().unwrap().undo.as_ref(), Some(&id));
        s.change_scope(None, tx);
        s.undo(&id, tx);
        assert!(s.history.is_empty());
        assert!(s.paths.claude.join("skills/code-review").is_symlink());
        assert!(s.paths.home.join(".agents/skills/code-review/SKILL.md").is_file());
    });
    finish_scan(&mut rt);
    assert!(rt.state.inventory.folder.is_none());
    assert!(rt.state.history.is_empty());
    assert_eq!(rt.state.inventory.items.iter().filter(|i| i.name == "code-review").count(), 2);
}

#[test]
fn offscreen_jumps_reveal_the_destination_and_return_to_the_previous_row() {
    let (temp, paths, project) = demo::create().unwrap();
    let mut config = String::new();
    for i in 0..340 {
        config.push_str(&format!("field_{i:03} = {i}\n"));
    }
    std::fs::write(paths.codex.join("config.toml"), config).unwrap();
    let state = State::new(paths, Some(project), Some(temp), false).unwrap();
    let mut rt = app(state).headless_runtime(SMALL, Env::new(false, 1.));
    rt.frame(0.);
    rt.click("nav-Setting");
    let prior = selected(&rt.state).name.clone();
    let index = rt.state.inventory.items.iter().position(|it| it.name == "field_338").unwrap();
    let key = format!("item-{index}");
    assert!(rt.find(&key).is_none());
    rt.update(move |s, tx| s.jump(index, tx));
    for _ in 0..5 {
        rt.settle_all();
        rt.frame(1. / 60.);
    }
    assert_eq!(selected(&rt.state).name, "field_338");
    rt.click(&key);
    press(&mut rt, Key::Down);
    assert_eq!(selected(&rt.state).name, "field_339");
    rt.click("back");
    assert_eq!(selected(&rt.state).name, prior);
    let initial = rt.state.current(&rt.state.results()).unwrap();
    rt.click(&format!("item-{initial}"));
    // A cross-category roundtrip has to recreate both scroll viewports.
    rt.update(move |s, tx| s.jump(index, tx));
    rt.frame(1. / 60.);
    let skill = rt.state.inventory.items.iter().position(|it| it.kind == Kind::Skill).unwrap();
    rt.update(move |s, tx| s.jump(skill, tx));
    rt.frame(1. / 60.);
    rt.click("back");
    rt.click(&key);
    assert_eq!(selected(&rt.state).name, "field_338");
}

#[test]
fn path_search_includes_absent_locations_and_collapsed_categories_skip_navigation() {
    let mut rt = fixture(DEFAULT);
    rt.click("group-Origin(Workspace)");
    assert_ne!(selected(&rt.state).scope, Scope::Workspace);
    rt.click("group-Origin(Workspace)");
    assert_eq!(selected(&rt.state).scope, Scope::Workspace);
    rt.click("nav-sources");
    find(&mut rt, "managed-settings.json");
    let loc =
        rt.state.inventory.locations.iter().position(|l| l.path.ends_with("managed-settings.json")).unwrap();
    assert!(!rt.state.inventory.locations[loc].exists);
    assert!(rt.find(&format!("path-{loc}")).is_some());
}

fn usage_totals(s: &State) -> (u32, u32) {
    let i = s.current(&s.results()).unwrap();
    let calendar = s.usage.calendar(i, s.peer(i));
    (calendar.project.iter().sum(), calendar.global.iter().sum())
}

#[cfg(unix)]
#[test]
fn shared_skills_align_with_single_harness_names_and_expose_both_harnesses() {
    for size in [SMALL, (1190., 742.), (1244., 790.), DEFAULT] {
        let mut rt = fixture(size);
        let elements = rt.elements();
        let first = elements
            .iter()
            .find(|e| e.text.as_deref() == Some("accessibility-audit") && e.rect[0] < size.0 * 0.6)
            .unwrap();
        assert!(!first.text_cut, "first skill is clipped at {size:?}");
        let heading = elements.iter().find(|e| e.text.as_deref() == Some("Project")).unwrap();
        let group = rt.find("group-Origin(Workspace)").unwrap();
        assert!((heading.rect[1] + heading.rect[3] / 2. - group.1).abs() <= 1.);
        rt.click("group-Origin(Workspace)");
        rt.settle_all();
        rt.frame(1. / 60.);
        let rows = rt.elements();
        for name in ["brainstorm", "code-review", "debug"] {
            let row = rows.iter().find(|e| e.text.as_deref() == Some(name)).unwrap();
            assert!((row.rect[0] - first.rect[0]).abs() <= 1., "{name} is misaligned at {size:?}");
        }
        let shared = rows
            .iter()
            .filter(|e| e.role == "option")
            .filter_map(|e| e.accessible_name.as_ref())
            .find(|name| name.starts_with("code-review"))
            .unwrap();
        for text in ["Claude Code", "Codex", "User + agent"] {
            assert!(shared.contains(text), "{shared} is missing {text}");
        }
    }
}

#[test]
fn selected_day_keeps_the_range_totals_and_shows_all_three_events_above_the_footer() {
    let mut rt = fixture((1244., 790.));
    rt.click("tab-Usage");
    rt.click("day-Project-21");
    rt.click("by-trigger");
    rt.settle_all();
    rt.frame(1. / 60.);
    assert_eq!(usage_totals(&rt.state), (24, 24));
    let elements = rt.elements();
    assert!(elements.iter().any(|e| e.text.as_deref().is_some_and(|s| s.ends_with("3 events"))));
    let recent = elements.iter().find(|e| e.key.as_deref() == Some("usage-recent")).unwrap();
    assert!(recent.visible[3] >= recent.rect[3] - 1., "the footer clips the selected day's activity");
    let events = elements.iter().filter(|e| {
        e.rect[1] > recent.rect[1] && matches!(e.text.as_deref(), Some("User request" | "Agent call"))
    });
    assert_eq!(events.count(), 3);
}

#[test]
fn usage_clicks_open_the_right_skill_and_filter_both_maps_in_both_layouts() {
    for size in [SMALL, DEFAULT] {
        let mut rt = fixture(size);
        let i = rt.state.results()[1];
        rt.click(&format!("usage-{i}"));
        assert_eq!(selected(&rt.state).name, "api-contracts");
        assert_eq!(rt.state.tab, Tab::Usage);
        assert!(rt.find("map-Project").is_some() && rt.find("map-Global").is_some());
        assert!(rt.find("week-labels").is_some());
        rt.click("day-Global-27");
        assert_eq!(rt.state.usage.selection.day, Some(27));
        assert!(rt.find("day-filter").is_some());
        rt.click("day-Project-27");
        assert_eq!(rt.state.usage.selection.day, None);
        assert!(rt.find("day-filter").is_none());
        rt.click("day-Global-10");
        rt.click("days-7");
        assert!(rt.find("day-Global-7").is_none());
        assert!(rt.find("day-Project-6").is_some());
        assert!(rt.find("week-labels").is_none());
        assert!(rt.state.usage.selection.day.is_none());
        rt.click("days-14");
        assert!(rt.find("day-Global-14").is_none());
        assert!(rt.find("day-Project-13").is_some());
        assert!(rt.find("week-labels").is_some());
        rt.click("days-28");
        rt.click("day-Project-0");
        rt.click("clear-day");
        assert!(rt.state.usage.selection.day.is_none());
        rt.click("day-Project-5");
        press(&mut rt, Key::Down);
        assert_eq!(selected(&rt.state).name, "changelog");
        assert!(rt.state.usage.selection.day.is_none());
        assert_eq!(rt.state.tab, Tab::Usage);
        rt.click("tab-Details");
        rt.click("nav-Setting");
        assert!(rt.find("tab-Usage").is_none());
        assert!(rt.find("days-7").is_none());
    }
}

#[cfg(unix)]
#[test]
fn usage_follows_shared_skill_across_harnesses_and_global_view() {
    let mut rt = fixture(DEFAULT);
    find(&mut rt, "code-review");
    rt.click("peer-Codex");
    let i = rt.state.results()[0];
    rt.click(&format!("usage-{i}"));
    assert_eq!(selected(&rt.state).harness, Harness::Codex);
    assert_eq!(usage_totals(&rt.state), (18, 45));
    rt.click("days-7");
    assert_eq!(usage_totals(&rt.state), (8, 17));
    rt.click("days-28");
    rt.click("by-trigger");
    rt.click("day-Global-27");
    rt.click("by-harness");
    rt.click("harness-1");
    assert_eq!(selected(&rt.state).name, "code-review");
    assert_eq!(rt.state.tab, Tab::Usage);
    assert_eq!(rt.state.usage.selection.day, Some(27));
    assert_eq!(rt.state.query.text, "code-review");
    assert_eq!(usage_totals(&rt.state), (9, 22));
    rt.click("harness-2");
    assert_eq!(usage_totals(&rt.state), (9, 23));
    assert_eq!(rt.state.usage.selection.day, Some(27));
    rt.click("harness-0");
    assert_eq!(usage_totals(&rt.state), (18, 45));
    rt.click("scope");
    rt.click("scope-0");
    find(&mut rt, "code-review");
    rt.click("tab-Usage");
    assert!(rt.find("map-Project").is_none());
    assert!(rt.find("map-Global").is_some());
    assert_eq!(usage_totals(&rt.state), (0, 45));
}

#[test]
fn usage_separates_inferred_reads_and_handles_new_or_missing_records_on_refresh() {
    let mut rt = fixture(DEFAULT);
    find(&mut rt, "triage");
    let index = rt.state.results()[0];
    rt.click(&format!("usage-{index}"));
    assert_eq!(usage_totals(&rt.state), (0, 0));
    assert!(rt.find("usage-empty").is_some());
    rt.click("include-reads");
    assert_eq!(usage_totals(&rt.state), (3, 3));
    assert!(rt.find("usage-stats").is_some());
    rt.click("usage-reads");
    assert_eq!(usage_totals(&rt.state), (0, 0));
    rt.click("usage-reads");
    assert_eq!(usage_totals(&rt.state), (3, 3));
    rt.click("days-7");
    assert_eq!(usage_totals(&rt.state), (1, 1));
    let file = rt.state.paths.codex.join("sessions/example.jsonl");
    let original = std::fs::read(&file).unwrap();
    std::fs::write(&file, "").unwrap();
    rt.click("refresh");
    assert_eq!(usage_totals(&rt.state), (0, 0));
    assert!(rt.find("usage-empty").is_some());
    std::fs::write(&file, &original).unwrap();
    rt.click("refresh");
    assert_eq!(usage_totals(&rt.state), (1, 1));
    rt.click("include-reads");
    assert_eq!(usage_totals(&rt.state), (0, 0));
    assert_eq!(std::fs::read(&file).unwrap(), original);
    assert!(rt.state.history.is_empty());
}

#[test]
fn usage_paging_restarts_on_day_and_period_changes() {
    let mut rt = fixture(DEFAULT);
    rt.click("tab-Usage");
    assert!(rt.find("events-page-0").is_some());
    rt.click("events-older");
    assert!(rt.find("events-page-1").is_some());
    rt.click("events-newer");
    assert!(rt.find("events-page-0").is_some());
    rt.click("events-older");
    rt.click("day-Global-21");
    assert!(rt.find("events-older").is_none());
    rt.click("clear-day");
    assert!(rt.find("events-page-0").is_some());
    rt.click("events-older");
    rt.click("days-7");
    assert!(rt.find("events-page-0").is_some());
}

#[cfg(unix)]
#[test]
fn long_ranges_drill_down_from_weeks_to_days_and_keep_both_harnesses_in_sync() {
    for size in [SMALL, DEFAULT] {
        let mut rt = fixture(size);
        find(&mut rt, "code-review");
        let i = rt.state.results()[0];
        rt.click("months-3");
        rt.click(&format!("usage-{i}"));
        let three = usage_totals(&rt.state);
        assert!(three.0 > 18 && three.1 > 45);
        assert!(rt.find("week-Global-13").is_some());
        assert!(rt.find("week-Global-14").is_none());
        assert!(rt.find("week-days").is_none());
        rt.click("week-Global-13");
        assert!(rt.find("week-days").is_some());
        assert!(rt.find("week-filter").is_some());
        assert_eq!(rt.state.usage.selection.week, Some(13));
        rt.click("months-6");
        assert!(rt.state.usage.selection.week.is_none());
        assert!(rt.find("week-days").is_none());
        let six = usage_totals(&rt.state);
        assert!(six.0 > three.0 && six.1 > three.1);
        let usage = rt.elements().into_iter().find(|e| e.key == Some(format!("usage-{i}"))).unwrap();
        let summary = usage.accessible_name.unwrap();
        assert!(
            summary.contains(&format!("Project {}", six.0)) && summary.contains(&format!("Global {}", six.1))
        );
        rt.click("week-Project-27");
        let has_events = |rt: &Runtime<State>, n| {
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|s| s.ends_with(&format!("·  {n} events"))))
        };
        assert!(has_events(&rt, 17));
        let last = rt.state.usage.calendar(i, rt.state.peer(i)).global.len() - 1;
        assert!(rt.find(&format!("day-Project-{}", last - 7)).is_none());
        rt.click(&format!("day-Global-{last}"));
        assert!(has_events(&rt, 4));
        assert_eq!(usage_totals(&rt.state), six);
        rt.click("harness-1");
        assert_eq!(rt.state.usage.selection.day, Some(last));
        assert_eq!(rt.state.usage.selection.week, Some(27));
        assert!(has_events(&rt, 2));
        rt.click("harness-2");
        assert!(has_events(&rt, 2));
        rt.click("harness-0");
        assert!(has_events(&rt, 4));
        rt.click(&format!("day-Project-{last}"));
        assert!(has_events(&rt, 17));
        rt.click("clear-day");
        assert!(rt.find("week-days").is_none());
        assert!(rt.state.usage.selection.week.is_none());
        rt.click("week-Global-27");
        rt.click("days-28");
        assert!(rt.find("week-filter").is_none());
        assert!(rt.find("week-days").is_none());
        assert_eq!(usage_totals(&rt.state), (18, 45));
    }
}

#[test]
fn first_partial_week_and_inferred_reads_are_scoped_to_the_active_window() {
    let mut rt = fixture(DEFAULT);
    find(&mut rt, "triage");
    rt.click("months-6");
    rt.click("tab-Usage");
    assert_eq!(usage_totals(&rt.state), (0, 0));
    rt.click("include-reads");
    let i = rt.state.results()[0];
    let len = rt.state.usage.calendar(i, None).global.len();
    let six = usage_totals(&rt.state);
    assert!(six.1 > 3 && six.0 == six.1);
    let first_week = 28 - len.div_ceil(7);
    assert!(rt.find("week-Project-0").is_none());
    rt.click(&format!("week-Project-{first_week}"));
    let included = (len - 1) % 7 + 1;
    for day in 0..7 {
        assert_eq!(rt.find(&format!("day-Global-{day}")).is_some(), day < included);
    }
    rt.click("day-Global-0");
    assert_eq!(rt.state.usage.selection.day, Some(0));
    rt.click("months-3");
    assert!(rt.state.usage.selection.day.is_none() && rt.state.usage.selection.week.is_none());
    let three = usage_totals(&rt.state);
    assert!(three.1 > 3 && three.1 < six.1);
    rt.click("days-28");
    assert_eq!(usage_totals(&rt.state), (3, 3));
    rt.click("usage-reads");
    rt.click("months-6");
    assert_eq!(usage_totals(&rt.state), (0, 0));
}

#[test]
fn usage_background_scan_uses_the_most_recent_workspace_even_during_refresh() {
    let (temp, paths, project) = demo::create().unwrap();
    let state = State::new(paths, None, Some(temp), true).unwrap();
    let mut rt = app(state).headless_runtime(DEFAULT, Env::new(true, 1.));
    rt.frame(0.);
    rt.update(|s, tx| {
        s.change_scope(Some(project.clone()), tx);
        s.refresh(tx);
        s.change_scope(None, tx);
        s.change_scope(Some(project.clone()), tx);
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while (rt.state.scanning() || rt.state.usage.loader.is_busy()) && std::time::Instant::now() < deadline {
        std::thread::yield_now();
        rt.frame(1. / 60.);
    }
    assert_eq!(rt.state.inventory.folder.as_ref(), Some(&project));
    assert!(!rt.state.scanning() && !rt.state.usage.loader.is_busy());
    assert_eq!(selected(&rt.state).name, "accessibility-audit");
    assert_eq!(usage_totals(&rt.state), (24, 24));
    rt.click("tab-Usage");
    assert!(rt.find("day-Project-27").is_some());
}

#[test]
fn skill_descriptions_stay_searchable_and_visible_in_details() {
    for size in [SMALL, DEFAULT] {
        let mut rt = fixture(size);
        find(&mut rt, "maintainability");
        assert_eq!(rt.state.results().len(), 1);
        assert_eq!(selected(&rt.state).name, "code-review");
        assert!(rt.find("summary").is_some());
        rt.click("tab-Usage");
        assert!(rt.find("summary").is_none());
        assert_eq!(selected(&rt.state).name, "code-review");
        rt.click("tab-Details");
        assert!(rt.find("summary").is_some());
    }
}
