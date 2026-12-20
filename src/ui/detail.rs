use super::*;

pub fn inspector(s: &State, t: Theme, selected: Option<usize>, width: f32) -> El {
    let mut panel =
        col().key("inspector").role("region").label("Inspector").h_full().min_h(0.).w(width).fill(t.panel);
    let Some(index) = selected else {
        return panel
            .center()
            .gap(12.)
            .child(art::Gear::Pack.draw(48.).key("empty-icon"))
            .child(label("Select an item", 14., 500., t.muted).key("empty-label"));
    };
    let item = s.inspected(index);
    let has_metadata = s.inventory.items[index].metadata.is_some();
    let has_usage = s.inventory.items[index].kind == Kind::Skill;
    let compact = has_metadata && has_usage && width < 375.;
    let padding = if width < 370. { 17. } else { 23. };
    let mut tabbar = row()
        .key("inspector-tabs")
        .w_full()
        .h(52.)
        .px(if compact { 10. } else { padding })
        .center_y()
        .gap(if compact { 2. } else { 4. });
    for (tab, name) in [
        (Tab::Details, "Details"),
        (Tab::Usage, "Usage"),
        (Tab::Source, "Source"),
        (Tab::Metadata, "Metadata"),
    ] {
        if (!has_metadata && tab == Tab::Metadata) || (!has_usage && tab == Tab::Usage) {
            continue;
        }
        let active = s.active_tab(index) == tab;
        tabbar = tabbar.child(
            control(t, format!("tab-{tab:?}"), name)
                .h(28.)
                .px(if compact {
                    5.
                } else if width < 410. {
                    7.
                } else {
                    10.
                })
                .checked(active)
                .fill(if active { t.selected } else { Color::TRANSPARENT })
                .border(1., if active { t.accent.alpha(0.37) } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.tab = tab;
                    s.usage.clear_selection();
                    tx.instant();
                    tx.scroll_to_instant("details", 0., 0.);
                })
                .child(label(
                    name,
                    if compact { 11.5 } else { 12.5 },
                    if active { 580. } else { 470. },
                    if active { t.accent } else { t.muted },
                )),
        );
    }
    tabbar = tabbar
        .child(spacer())
        .child(
            tool(t, "previous", "Previous item   ↑", &UP)
                .on_press(|s: &mut State, tx: &mut Tx| s.step(-1, tx)),
        )
        .child(tool(t, "next", "Next item   ↓", &DOWN).on_press(|s: &mut State, tx: &mut Tx| s.step(1, tx)));
    panel = panel.child(tabbar).child(line(t).key("tabs-divider"));
    let scroll = col().key("details").grow(1.).min_h(0.).w_full().scroll(SCROLL);
    let content = match s.active_tab(index) {
        Tab::Details => {
            let scroll = if matches!(item.kind, Kind::Skill | Kind::Command) {
                scroll.child(art::scene(item, t, width, false))
            } else {
                scroll
            };
            scroll.child(overview(s, t, index, padding))
        }
        Tab::Usage => scroll
            .child(art::scene(item, t, width, true))
            .child(activity::inspector(s, t, index, width, padding)),
        Tab::Source | Tab::Metadata => source::pane(s, t, index, padding),
    };
    let mut footer = row().key("inspector-actions").w_full().h(62.).px(padding).center_y().gap(6.);
    let both = item.kind == Kind::Skill && s.inventory.skill_removal(index).is_some();
    if item.can_delete() {
        let action = item.deletion_label();
        footer = footer.child(
            control(t, "delete", action)
                .help(format!("{action}  ·  {}", s.paths.pretty(item.target())))
                .gap(7.)
                .h(31.)
                .px(if both { 6. } else { 9. })
                .hover_fill(t.red.alpha(0.10))
                .child(glyph(&TRASH, 15., t.red))
                .child(label(action, 12.5, 500., t.red).truncate())
                .on_press(move |s: &mut State, tx: &mut Tx| s.dialog_delete(index, tx)),
        );
        if both {
            footer = footer.child(
                control(t, "delete-all", "Delete skill from both harnesses")
                    .help("Move the Claude Code and Codex copies to Change history together")
                    .gap(6.)
                    .h(31.)
                    .px(8.)
                    .fill(t.red.alpha(0.075))
                    .hover_fill(t.red.alpha(0.14))
                    .child(glyph(&LAYERS, 15., t.red))
                    .child(label("Delete from both", 12.5, 550., t.red))
                    .on_press(move |s: &mut State, tx: &mut Tx| s.dialog_delete_all(index, tx)),
            );
        }
    } else {
        footer = footer.child(
            row()
                .gap(6.)
                .center_y()
                .child(glyph(&LOCK, 14., t.muted))
                .child(label("Read only", 12., 500., t.muted))
                .help(item.locked.clone().unwrap_or_default()),
        );
    }
    let file = item.source.clone();
    let reveal_label = if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in folder" };
    let reveal = if both && width < 449. {
        tool(t, "reveal", reveal_label, &FOLDER).border(1., t.border)
    } else {
        button(t, "reveal", reveal_label, &FOLDER)
    };
    footer =
        footer.child(spacer()).child(reveal.on_press(move |s: &mut State, tx: &mut Tx| s.reveal(&file, tx)));
    panel.child(content).child(line(t).key("actions-divider")).child(footer)
}

fn overview(s: &State, t: Theme, index: usize, pad: f32) -> El {
    let item = &s.inventory.items[index];
    let mut content = col().key(format!("overview-{index}")).w_full().px(pad).py(18.).gap(17.);
    if let Some(peer) = s.peer(index) {
        let mut switch = row().key("provider-switch").w_full().gap(3.).padding(3.).radius(9.).fill(t.inset);
        for id in [index.min(peer), index.max(peer)] {
            let other = &s.inventory.items[id];
            let h = other.harness;
            switch = switch.child(
                control(t, format!("peer-{h:?}"), format!("Inspect {}", h.label()))
                    .checked(index == id)
                    .grow(1.)
                    .h(30.)
                    .center()
                    .gap(7.)
                    .fill(if index == id { t.raised } else { Color::TRANSPARENT })
                    .border(1., if index == id { t.border } else { Color::TRANSPARENT })
                    .on_press(move |s: &mut State, tx: &mut Tx| s.select(id, tx))
                    .child(provider(h, 16., t))
                    .child(label(h.label(), 12., 500., if index == id { t.text } else { t.muted })),
            );
        }
        content = content.child(switch);
    }
    let title = col()
        .grow(1.)
        .min_w(0.)
        .gap(4.)
        .child(label(&item.name, 21., 650., t.text).w_full().wrap().selectable(true).role("heading").level(2))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(provider(item.harness, 15., t))
                .child(label(item.harness.label(), 12., 530., t.sub))
                .child(label(format!(" ·  {}", singular(item.kind)), 12., 450., t.muted)),
        );
    let mut intro = col().key("introduction").w_full().gap(12.).child(title);
    if !item.summary.is_empty() && item.kind != Kind::Setting {
        intro = intro.child(paragraph(&item.summary, t).key("summary").max_lines(9));
    }
    if item.kind == Kind::Setting {
        let value =
            if item.preview.starts_with('"') { item.summary.clone() } else { item.preview.to_string() };
        intro = intro.child(
            col()
                .w_full()
                .py(10.)
                .px(12.)
                .radius(8.)
                .fill(t.inset)
                .gap(5.)
                .child(heading("Value", t))
                .child(mono(value, 12.5, t.text).w_full().wrap().max_lines(9).selectable(true)),
        );
    }
    if let Some(command) = item
        .display_command()
        .filter(|_| item.status.available() && item.invocation.is_some_and(Invocation::user))
    {
        let copy = command.clone();
        let mut bar = row()
            .w_full()
            .h(38.)
            .center_y()
            .pl(12.)
            .pr(4.)
            .radius(8.)
            .fill(t.inset)
            .border(1., t.line)
            .gap(9.)
            .child(mono(command, 12.5, t.accent).grow(1.).min_w(0.).truncate());
        if let Some((_, args)) = item.facts.iter().find(|(k, _)| k == "Arguments") {
            bar = bar.child(mono(args, 11.5, t.muted).truncate());
        }
        bar = bar.child(
            tool(t, "copy-command", "Copy command", &COPY)
                .on_press(move |s: &mut State, tx: &mut Tx| s.copy(&copy, "Command", tx)),
        );
        intro = intro.child(bar.key("command"));
    }
    content = content.child(intro);
    if let Some(access) = item.invocation {
        let mut capabilities = row().w_full().gap(9.);
        for (name, who, allowed) in
            [("User", Invocation::User, access.user()), ("Agent", Invocation::Agent, access.agent())]
        {
            let yes = allowed && item.status.available();
            let c = if yes { t.green } else { t.muted };
            capabilities = capabilities.child(
                row()
                    .grow(1.)
                    .h(40.)
                    .center_y()
                    .gap(8.)
                    .px(11.)
                    .radius(8.)
                    .fill(t.raised)
                    .border(1., t.line)
                    .label(format!("{name} invocation {}", if yes { "allowed" } else { "unavailable" }))
                    .child(glyph(access_icon(who), 16., if yes { t.access(who) } else { t.muted }))
                    .child(label(name, 12.5, 500., if yes { t.text } else { t.muted }))
                    .child(spacer())
                    .child(el().size(17., 17.).radius(9.).center().fill(c.alpha(0.11)).child(glyph(
                        if yes { &CHECK } else { &CLOSE },
                        12.,
                        c,
                    ))),
            );
        }
        let title = if item.status.available() { "Invocation" } else { "Invocation unavailable" };
        let mut section = row().w_full().h(25.).center_y().justify_between().child(heading(title, t));
        if let Some(control) = s.availability(index)
            && !s.scanning()
        {
            let mode = control.current();
            section = section.child(
                style::control(t, "manage-access", "Change availability")
                    .h(25.)
                    .px(6.)
                    .gap(5.)
                    .on_press(move |s: &mut State| s.dialog = Some(Dialog::Access { index, mode }))
                    .child(glyph(&SLIDERS, 14., t.accent))
                    .child(label("Manage", 12., 520., t.accent)),
            );
        }
        content = content.child(col().key("invocation").w_full().gap(8.).child(section).child(capabilities));
    }
    let mut properties = col()
        .key("facts")
        .w_full()
        .gap(11.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(label("Status", 12.5, 450., t.muted).w(101.))
                .child(status_pill(t, item.status)),
        )
        .child(property(t, "Scope", item.scope.label()));
    if matches!(item.status, Status::Conditional | Status::OnDemand)
        && let Some(why) = item.reasons.last()
    {
        properties = properties.child(paragraph(why, t).key("condition").max_lines(4));
    }
    for (n, (key, value)) in item.facts.iter().enumerate() {
        if key != "Arguments" {
            properties = properties.child(property(t, key, value).key(format!("fact-{n}")));
        }
    }
    content = content.child(properties);
    let path = item.source.clone();
    let mut path_card = col()
        .key("path-card")
        .w_full()
        .gap(8.)
        .child(
            row().w_full().center_y().justify_between().child(heading("Source file", t)).child(
                tool(t, "copy-path", "Copy absolute path", &COPY)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.copy(&path.to_string_lossy(), "Path", tx)),
            ),
        )
        .child(path_line(t, &s.paths.pretty(&item.source), &FILE));
    if item.canonical != item.source {
        path_card =
            path_card.child(path_line(t, &s.paths.pretty(&item.canonical), &LINK).key("canonical-path"));
    }
    if let Some(dir) =
        item.workspace.as_ref().filter(|p| s.inventory.folder.as_ref() != Some(p) && item.scope.project())
    {
        let dir = dir.clone();
        let explanation = format!("Use {} as the launch folder", s.paths.pretty(&dir));
        path_card = path_card.child(
            button(t, "visit-folder", "Inspect this workspace", &FOLDER)
                .mt(5.)
                .help(explanation)
                .on_press(move |s: &mut State, tx: &mut Tx| s.change_scope(Some(dir.clone()), tx)),
        );
    }
    content = content.child(col().key("source-paths").w_full().gap(3.).child(line(t)).child(path_card));
    if !item.reasons.is_empty() {
        let mut notes = col().key("reasons").w_full().gap(10.).child(heading("How it loads", t));
        for (n, note) in item.reasons.iter().enumerate() {
            notes = notes.child(
                row().key(format!("reason-{n}")).w_full().gap(10.).child(dot(t.accent, 5.).mt(7.)).child(
                    text(note.clone())
                        .font(font(12.5, 400.).lh(19.))
                        .color(t.sub)
                        .wrap()
                        .grow(1.)
                        .min_w(0.)
                        .selectable(true),
                ),
            );
        }
        content = content.child(notes);
    }
    if let Some(reason) = &item.locked {
        content = content.child(
            row()
                .w_full()
                .gap(8.)
                .child(glyph(&LOCK, 14., t.muted).mt(2.))
                .child(paragraph(reason, t).grow(1.).min_w(0.)),
        );
    }
    let collection = match item.kind {
        Kind::Config => Some(Collection::Location(item.harness, item.source.clone())),
        Kind::Plugin => Some(Collection::Plugin(item.harness, item.name.clone())),
        _ => None,
    };
    let related: Vec<_> = if let Some(c) = &collection {
        s.inventory.items.iter().enumerate().filter(|(i, other)| *i != index && c.contains(other)).collect()
    } else {
        let mut related: Vec<_> =
            s.inventory.related(index).filter(|(i, _)| s.peer(index) != Some(*i)).collect();
        if let Some(id) = &item.plugin_id {
            related.extend(s.inventory.items.iter().enumerate().filter(|(_, other)| {
                other.kind == Kind::Plugin && item.harness == other.harness && &other.name == id
            }));
        }
        related
    };
    if !related.is_empty() {
        let title = match item.kind {
            Kind::Config => "File entries",
            Kind::Plugin => "Provided by this plugin",
            _ => "Related definitions",
        };
        let mut links = col().key("related").w_full().gap(4.).child(heading(title, t).mb(6.));
        let n = related.len();
        if let Some(c) = collection {
            let label = if n == 1 { "Browse 1 entry".to_string() } else { format!("Browse all {n} entries") };
            links = links.child(
                button(t, "browse-entries", &label, &PATHS)
                    .mb(6.)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.browse(c.clone(), tx)),
            );
        }
        for (i, other) in related.into_iter().take(6) {
            let secondary = if other.canonical == item.canonical && other.kind == item.kind {
                "Same source"
            } else if item.kind == Kind::Config
                || item.kind == Kind::Plugin
                || matches!(other.kind, Kind::Config | Kind::Plugin)
            {
                singular(other.kind)
            } else {
                other.scope.label()
            };
            links = links.child(
                control(t, format!("jump-{i}"), &other.name)
                    .h(36.)
                    .w_full()
                    .px(7.)
                    .gap(8.)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.jump(i, tx))
                    .child(provider(other.harness, 16., t))
                    .child(label(&other.name, 12.5, 500., t.text).truncate().grow(1.))
                    .child(label(secondary, 11., 450., t.muted))
                    .child(glyph(&CHEV, 14., t.muted)),
            );
        }
        content = content.child(links);
    }
    content
}

fn property(t: Theme, key: &str, value: &str) -> El {
    row()
        .w_full()
        .gap(8.)
        .child(label(key, 12.5, 450., t.muted).w(93.).wrap())
        .child(label(value, 12.5, 500., t.text).grow(1.).min_w(0.).wrap().max_lines(5).selectable(true))
}

pub fn path_line(t: Theme, path: &str, g: &'static rune::Icon) -> El {
    row()
        .w_full()
        .gap(9.)
        .child(glyph(g, 15., t.muted).mt(1.))
        .child(mono(path, 11.5, t.sub).grow(1.).min_w(0.).wrap().selectable(true))
}

pub fn skill_location(t: Theme, harness: Harness, scope: Scope, path: &str, link: bool) -> El {
    let kind = if link {
        "Link"
    } else if Path::new(path).ends_with("SKILL.md") {
        "File"
    } else {
        "Folder"
    };
    row().w_full().gap(10.).child(provider_tile(harness, 31., t)).child(
        col()
            .grow(1.)
            .min_w(0.)
            .gap(4.)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(7.)
                    .child(label(harness.label(), 12.5, 580., t.text))
                    .child(label(format!("{}  ·  {kind}", scope.label()), 11.5, 450., t.muted)),
            )
            .child(mono(path, 11.5, t.sub).w_full().wrap().selectable(true)),
    )
}
