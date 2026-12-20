use super::*;

pub(super) fn overlay(s: &State, t: Theme, dialog: &Dialog, width: f32, height: f32) -> El {
    let (heading, content, w): (&str, El, f32) = match dialog {
        Dialog::Delete(index) => ("Confirm removal", delete(s, t, *index), 470.),
        Dialog::DeleteAll(index) => ("Delete from both harnesses?", delete_all(s, t, *index), 516.),
        Dialog::Access { index, mode } => ("Skill availability", availability(s, t, *index, *mode), 480.),
        Dialog::Filters => ("Filter items", filters(s, t), 484.),
        Dialog::Learn => ("How loading works", learn(t), 520.),
        Dialog::Warnings => ("Scan warnings", warnings(s, t), 520.),
        Dialog::Switch => ("Workspace", workspace(s, t), 425.),
    };
    let title = row()
        .w_full()
        .h(32.)
        .center_y()
        .justify_between()
        .child(label(heading, 18., 620., t.text).role("heading").level(2))
        .child(tool(t, "dismiss", "Close   Esc", &CLOSE).on_press(|s: &mut State| s.dialog = None));
    let panel = col()
        .key("dialog")
        .role("dialog")
        .label(heading)
        .modal(true, |s: &mut State| s.dialog = None)
        .w(w.min(width - 40.))
        .max_h(height - 60.)
        .padding(22.)
        .radius(15.)
        .fill(t.panel)
        .border(1., t.border)
        .shadow(12., 44., Color::BLACK.alpha(0.26))
        .gap(15.)
        .child(title)
        .child(col().key("dialog-scroll").w_full().min_h(0.).shrink().scroll(SCROLL).child(content));
    el().key("scrim")
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .center()
        .fill(Color::BLACK.alpha(if t.dark { 0.56 } else { 0.30 }))
        .child(panel)
}

fn delete(s: &State, t: Theme, index: usize) -> El {
    let item = s.inspected(index);
    let path = item.target();
    let question = if item.deletes_link() {
        "Only the symbolic link will move to Change history. The original files stay where they are.".into()
    } else if let Some(key) = item.property() {
        format!("Remove “{key}” from this file? Other entries will be preserved.")
    } else if path != item.source {
        "Move the entire skill folder, including its scripts and assets, to Change history?".into()
    } else {
        "Move this file and all its contents to Change history?".into()
    };
    let mut body = col()
        .w_full()
        .gap(14.)
        .child(
            row().w_full().center_y().gap(10.).child(provider_tile(item.harness, 35., t)).child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(3.)
                    .child(label(&item.name, 15., 600., t.text).wrap().w_full())
                    .child(label(
                        format!("{} · {}", item.harness.label(), item.scope.label()),
                        12.,
                        450.,
                        t.muted,
                    )),
            ),
        )
        .child(paragraph(question, t))
        .child(col().w_full().padding(11.).radius(8.).fill(t.inset).child(detail::path_line(
            t,
            &s.paths.pretty(path),
            if item.deletes_link() {
                &LINK
            } else if path != item.source {
                &FOLDER
            } else {
                &FILE
            },
        )));
    let linked = s
        .inventory
        .items
        .iter()
        .enumerate()
        .filter(|(i, other)| {
            *i != index
                && other.canonical == item.canonical
                && other.kind == item.kind
                && item.property().is_none()
        })
        .count();
    let mut warnings = vec![];
    if !item.scope.project() {
        warnings.push("This change can affect every workspace.");
    }
    if linked > 0 && !item.deletes_link() {
        warnings.push(
            "Another definition uses this same source. Removing it can break links in other locations.",
        );
    }
    if contains_other_entries(s, item) {
        warnings.push("Other discovered entries inside this folder will move with it.");
    }
    if item.source == s.paths.claude_state {
        warnings.push("Undo saves a private, unencrypted copy of the complete Claude state file, including account and session data.");
    } else if item.property().is_some() {
        warnings.push("Undo keeps a private copy of the complete file, including masked values.");
    }
    if item.facts.iter().any(|(key, _)| key == "Also hosts") {
        warnings.push("This folder also supplies plugin components.");
    }
    if s.active_tab(index) == Tab::Metadata {
        warnings.push("This removes the skill’s display settings and invocation policy. Codex may select it automatically again.");
    } else if item.kind == Kind::Config {
        warnings.push("All settings and registrations in this file will be removed.");
    }
    if item.kind == Kind::Plugin && item.property().is_some() {
        warnings.push("Plugin files will stay installed. Only this setting will change.");
    }
    if !warnings.is_empty() {
        body = body.child(label(warnings.join(" "), 12.5, 500., t.yellow).wrap().w_full());
    }
    let action = if item.property().is_some() { item.deletion_label() } else { "Move to history" };
    body.child(recovery_note(s, t, false)).child(removal_buttons(t, action))
}

fn contains_other_entries(s: &State, item: &Item) -> bool {
    !item.deletes_link()
        && item.target() != item.source
        && s.inventory
            .items
            .iter()
            .any(|other| other.source != item.source && other.source.starts_with(item.target()))
}

fn delete_all(s: &State, t: Theme, index: usize) -> El {
    let Some(plan) = s.inventory.skill_removal(index) else {
        return paragraph("The selected skill is no longer available for both harnesses.", t);
    };
    let targets = plan.items();
    let mut body = col().w_full().gap(13.).child(paragraph(
        format!("“{}” will move to Change history from {} locations.", targets[0].name, targets.len()),
        t,
    ));
    let mut paths = col().w_full().padding(13.).radius(9.).fill(t.inset).gap(11.);
    for (i, item) in targets.iter().enumerate() {
        if i > 0 {
            paths = paths.child(line(t));
        }
        paths = paths.child(detail::skill_location(
            t,
            item.harness,
            item.scope,
            &s.paths.pretty(item.target()),
            item.deletes_link(),
        ));
    }
    body = body.child(paths);
    let mut notes = Vec::new();
    if targets.iter().skip(1).any(|item| item.preview != targets[0].preview) {
        notes.push("The SKILL.md files have different contents.");
    }
    if targets.iter().any(|item| !item.scope.project()) {
        notes.push("Global changes affect every workspace.");
    }
    if targets.iter().all(|item| item.deletes_link()) {
        notes.push("Only the links move. Their original files stay in place.");
    } else if targets.iter().any(|item| contains_other_entries(s, item)) {
        notes.push("A listed folder contains other definitions that will move with it.");
    } else if targets.iter().any(|item| !item.deletes_link() && item.target() != item.source) {
        notes.push("Folders move with all their contents.");
    }
    if targets.iter().any(|item| item.facts.iter().any(|(key, _)| key == "Also hosts")) {
        notes.push("A listed folder also supplies plugin components.");
    }
    if !notes.is_empty() {
        body = body.child(label(notes.join(" "), 12.5, 500., t.yellow).wrap().w_full());
    }
    body.child(recovery_note(s, t, true)).child(removal_buttons(t, "Move to history"))
}

fn recovery_note(s: &State, t: Theme, group: bool) -> El {
    let text = match (group, s.demo.is_some()) {
        (true, false) => "One Undo restores all listed locations.",
        (false, false) => "Undo restores the original from Change history.",
        (true, true) => "One Undo restores all locations. Demo history lasts until you quit.",
        (false, true) => "Undo is available until you quit the demo.",
    };
    col().w_full().gap(5.).child(paragraph(text, t)).child(detail::path_line(
        t,
        &s.paths.pretty(&s.paths.history),
        &HISTORY,
    ))
}

fn removal_buttons(t: Theme, action: &str) -> El {
    row()
        .w_full()
        .center_y()
        .gap(8.)
        .mt(5.)
        .justify_end()
        .child(
            control(t, "cancel", "Cancel")
                .px(15.)
                .h(34.)
                .center()
                .border(1., t.border)
                .on_press(|s: &mut State| s.dialog = None)
                .child(label("Cancel", 13., 520., t.text)),
        )
        .child(
            control(t, "confirm-delete", action)
                .px(15.)
                .h(34.)
                .center()
                .fill(Color::srgb(0xc34149))
                .hover_fill(Color::srgb(0xad353c))
                .on_press(State::confirm_delete)
                .child(label(action, 13., 550., Color::WHITE)),
        )
}

fn availability(s: &State, t: Theme, index: usize, selected: Mode) -> El {
    let Some(plan) = s.availability(index) else {
        return paragraph("This source is read only.", t);
    };
    let item = &s.inventory.items[index];
    let mut body = col().w_full().gap(13.).child(
        row().w_full().center_y().gap(10.).child(provider_tile(item.harness, 35., t)).child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(label(&item.name, 15., 600., t.text).wrap().w_full())
                .child(label(
                    format!(
                        "{}  ·  Currently {}",
                        item.harness.label(),
                        plan.current().label().to_lowercase()
                    ),
                    12.,
                    450.,
                    t.muted,
                )),
        ),
    );
    let mut choices = col().gap(5.).w_full();
    for &mode in plan.modes() {
        let active = selected == mode;
        let description = match mode {
            Mode::On if item.harness == Harness::Codex => "Follow this skill’s implicit invocation policy.",
            Mode::On => "Follow the skill’s frontmatter and permissions.",
            Mode::NameOnly => "Show Claude the name without the description.",
            Mode::UserOnly => "Hide from Claude. Keep an existing slash command.",
            Mode::Off => "Disable this skill and keep its files in place.",
        };
        choices = choices.child(
            control(t, format!("mode-{mode:?}"), mode.label())
                .checked(active)
                .h(52.)
                .w_full()
                .px(11.)
                .gap(10.)
                .fill(if active { t.selected } else { t.raised })
                .hover_fill(if active { t.selected } else { t.hover })
                .border(1., if active { t.accent.alpha(0.55) } else { t.line })
                .on_press(move |s: &mut State| s.dialog = Some(Dialog::Access { index, mode }))
                .child(
                    el().size(15., 15.)
                        .center()
                        .radius(8.)
                        .border(1.5, if active { t.accent } else { t.muted })
                        .child(dot(if active { t.accent } else { Color::TRANSPARENT }, 7.)),
                )
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .gap(4.)
                        .child(label(mode.label(), 13., 550., if active { t.accent } else { t.text }))
                        .child(
                            label(description, 11.8, 420., t.sub).truncate().help_when_truncated(description),
                        ),
                ),
        );
    }
    let note = match (item.harness, plan.scope()) {
        (Harness::Codex, _) => {
            "This writes a Codex rule for the resolved SKILL.md path. It applies wherever Codex loads this file."
        }
        (Harness::Claude, Scope::Local) => {
            "This sets a local override by name for this project. Keep the local settings file out of version control."
        }
        _ => {
            "This sets a personal override by name across Claude Code projects. Project settings may override it."
        }
    };
    let verb = if plan.creates_file() { "Create" } else { "Update" };
    body = body.child(choices).child(paragraph(note, t)).child(
        col()
            .w_full()
            .gap(7.)
            .padding(11.)
            .radius(8.)
            .fill(t.inset)
            .child(heading(verb, t))
            .child(detail::path_line(t, &s.paths.pretty(plan.path()), &FILE)),
    );
    let mut save = primary(t, "save-mode", "Save change");
    if selected != plan.current() {
        save = save.on_press(State::set_access);
    } else {
        save = save.opacity(0.42).focusable(false).cursor(Cursor::Default);
    }
    body.child(
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .mt(4.)
            .justify_end()
            .child(
                control(t, "cancel", "Cancel")
                    .px(15.)
                    .h(33.)
                    .center()
                    .border(1., t.border)
                    .on_press(|s: &mut State| s.dialog = None)
                    .child(label("Cancel", 13., 520., t.text)),
            )
            .child(save),
    )
}

fn option(t: Theme, key: String, name: &str, active: bool) -> El {
    control(t, key, name)
        .checked(active)
        .gap(8.)
        .h(32.)
        .px(10.)
        .radius(7.)
        .fill(if active { t.selected } else { t.raised })
        .hover_fill(if active { t.selected } else { t.hover })
        .border(1., if active { t.accent.alpha(0.4) } else { t.border })
        .child(label(name, 12., if active { 580. } else { 480. }, if active { t.accent } else { t.sub }))
}

fn filters(s: &State, t: Theme) -> El {
    let mut origins = col().w_full().gap(6.).child(heading("Scope", t).mb(3.));
    let options = [
        (Origin::All, "Any scope"),
        (Origin::Project, "Workspace"),
        (Origin::Global, "Global"),
        (Origin::Plugins, "Plugins"),
        (Origin::Managed, "Managed & system"),
    ];
    for chunk in options.chunks(3) {
        let mut r = row().gap(6.);
        for &(value, name) in chunk {
            r = r.child(option(t, format!("origin-{value:?}"), name, s.filters.origin == value).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.filters.origin = value;
                    s.reset_position(tx);
                },
            ));
        }
        origins = origins.child(r);
    }
    let mut visibility = col().w_full().gap(6.).child(heading("Availability", t).mb(3.));
    let options = [
        (Visibility::All, "Any status"),
        (Visibility::Available, "Available"),
        (Visibility::Inactive, "Unavailable"),
        (Visibility::Linked, "Linked files"),
        (Visibility::Invalid, "Invalid only"),
    ];
    for chunk in options.chunks(3) {
        let mut r = row().gap(6.);
        for &(value, name) in chunk {
            r = r.child(
                option(t, format!("visibility-{value:?}"), name, s.filters.visibility == value).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.filters.visibility = value;
                        s.reset_position(tx);
                    },
                ),
            );
        }
        visibility = visibility.child(r);
    }
    let results = s.results().len();
    col().w_full().gap(20.).child(origins).child(visibility).child(line(t)).child(
        row()
            .w_full()
            .center_y()
            .justify_between()
            .child(
                control(t, "clear-filters", "Reset filters")
                    .h(32.)
                    .px(8.)
                    .on_press(|s: &mut State, tx: &mut Tx| {
                        s.filters = Filters::default();
                        s.reset_position(tx);
                    })
                    .child(label("Reset filters", 12.5, 500., t.sub)),
            )
            .child(
                primary(
                    t,
                    "apply-filters",
                    &format!("Show {results} {}", if results == 1 { "item" } else { "items" }),
                )
                .on_press(|s: &mut State| s.dialog = None),
            ),
    )
}

pub fn primary(t: Theme, key: &str, name: &str) -> El {
    control(t, key, name)
        .h(33.)
        .px(14.)
        .center()
        .fill(Color::srgb(0x6559db))
        .hover_fill(Color::srgb(0x5749ca))
        .child(label(name, 12.5, 550., Color::WHITE))
}

fn workspace(s: &State, t: Theme) -> El {
    let mut content = col().w_full().gap(6.);
    for (i, p) in std::iter::once(None).chain(s.recent.iter().cloned().map(Some)).enumerate() {
        let active = s.inventory.folder == p;
        let name = if let Some(path) = &p { s.paths.pretty(path) } else { "Global".into() };
        let caption = if p.is_some() {
            "Folder, inherited files and global configuration"
        } else {
            "Personal, plugin and system configuration"
        };
        let mut row = control(t, format!("scope-{i}"), &name)
            .w_full()
            .h(61.)
            .px(10.)
            .gap(11.)
            .fill(if active { t.selected } else { Color::TRANSPARENT })
            .child(glyph(if p.is_some() { &FOLDER } else { &GLOBE }, 19., t.accent))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(4.)
                    .child(label(name, 13., 550., t.text).truncate_middle())
                    .child(label(caption, 11.5, 410., t.sub).truncate()),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| s.change_scope(p.clone(), tx));
        if active {
            row = row.child(glyph(&CHECK, 16., t.accent));
        }
        content = content.child(row);
    }
    content.child(line(t).mt(8.).mb(5.)).child(
        control(t, "choose-folder", "Open folder")
            .w_full()
            .h(38.)
            .gap(10.)
            .px(10.)
            .on_press(State::open_folder)
            .child(glyph(&FOLDER, 18., t.sub))
            .child(label("Open folder…", 13., 500., t.text))
            .child(spacer())
            .child(label("⌘O", 12., 500., t.muted)),
    )
}

fn warnings(s: &State, t: Theme) -> El {
    let mut content = col().w_full().gap(12.);
    for warning in &s.inventory.warnings {
        content = content.child(paragraph(warning, t)).child(line(t));
    }
    content.child(button(t, "warning-refresh", "Scan again", &REFRESH).on_press(
        |s: &mut State, tx: &mut Tx| {
            s.dialog = None;
            s.refresh(tx);
        },
    ))
}

fn learn(t: Theme) -> El {
    let mut content = col().w_full().gap(14.);
    for (title, description) in [
        (
            "Folder scope",
            "A folder acts as the launch directory. Global definitions remain visible. Inherited files come from ancestors. Subfolder entries are marked separately.",
        ),
        (
            "Claude Code",
            "Managed skills take priority over personal and project skills. Settings follow a different order. Managed settings win over local overrides, shared settings and user defaults. Most lists combine.",
        ),
        (
            "Codex",
            "Codex scans .agents/skills along the project chain and also recognizes legacy .codex skills. Equal names can coexist. Only trusted project settings override user defaults.",
        ),
        (
            "Invocation",
            "User only requires an explicit command or mention. Agent only hides the command from users. User + agent allows either. Path conditions, trust and permission prompts can still apply.",
        ),
        (
            "Local inspection",
            "Status is inferred from disk. Session flags, remote policy, account state, live server skills and built-in commands are outside this scan. No skill, hook or server is started.",
        ),
        (
            "Change history",
            "Every removal saves the original locally. Delete from both moves matching Claude Code and Codex skills together. Review the paths first. One Undo restores the whole group.",
        ),
        (
            "Keyboard",
            "⌘O opens a folder. ⌘F focuses search. ↑ and ↓ move the selection. ⌘R rescans. Delete opens a confirmation. ⌘Z undoes the most recent change when outside a text field.",
        ),
    ] {
        content = content.child(
            col().w_full().gap(5.).child(label(title, 13., 590., t.text)).child(paragraph(description, t)),
        );
    }
    content.child(primary(t, "learn-done", "Done").on_press(|s: &mut State| s.dialog = None))
}

pub(super) fn notice(t: Theme, n: &Notice, width: f32, height: f32) -> El {
    let w = if n.error { 520. } else { 386. };
    let h = if n.error { 89. } else { 48. };
    let mut bar = row()
        .key("toast")
        .role("status")
        .absolute((width - w) / 2., height - h - 20.)
        .w(w)
        .h(h)
        .center_y()
        .gap(10.)
        .pl(14.)
        .pr(8.)
        .radius(11.)
        .fill(t.raised)
        .border(1., t.border)
        .shadow(8., 25., Color::BLACK.alpha(0.23))
        .child(glyph(if n.error { &WARN } else { &CHECK }, 17., if n.error { t.red } else { t.green }))
        .child(
            label(&n.body, 12.5, 500., t.text)
                .grow(1.)
                .min_w(0.)
                .wrap()
                .max_lines(if n.error { 4 } else { 1 })
                .help(&n.body),
        );
    if let Some(id) = &n.undo {
        let id = id.clone();
        bar = bar.child(
            control(t, "toast-undo", "Undo")
                .h(29.)
                .px(9.)
                .fill(t.selected)
                .on_press(move |s: &mut State, tx: &mut Tx| s.undo(&id, tx))
                .child(label("Undo", 12., 580., t.accent)),
        );
    }
    bar.child(tool(t, "close-notice", "Dismiss", &CLOSE).on_press(|s: &mut State| s.notice = None))
}

pub fn drop_zone(t: Theme) -> El {
    el().absolute(0., 0.).w_full().h_full().fill(t.bg.alpha(0.9)).center().child(
        col().center().gap(14.).child(glyph(&FOLDER, 44., t.accent)).child(label(
            "Open this workspace",
            19.,
            600.,
            t.text,
        )),
    )
}
