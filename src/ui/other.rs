use super::*;
use chrono::{DateTime, Local};

fn when(e: &Entry) -> String {
    DateTime::from_timestamp_millis(e.time_ms)
        .map(|d| d.with_timezone(&Local).format("%b %-d, %Y at %H:%M").to_string())
        .unwrap_or_default()
}

pub fn history(s: &State, t: Theme, width: f32) -> El {
    let rows = s.history_indices();
    // A filter can hide every row before Loadout has a history of its own.
    let mut recovery_entry = s.history.first();
    let mut list = col()
        .grow(1.)
        .min_h(0.)
        .h_full()
        .min_w(0.)
        .child(
            col().w_full().px(22.).py(18.).gap(6.).child(label("Change history", 23., 610., t.text)).child(
                label(
                    format!(
                        "All workspaces  ·  {} {}",
                        rows.len(),
                        if rows.len() == 1 { "change" } else { "changes" }
                    ),
                    12.,
                    450.,
                    t.muted,
                ),
            ),
        )
        .child(line(t));
    let mut detail =
        col().key("history-detail").w(width).h_full().min_h(0.).fill(t.panel).padding(25.).gap(14.);
    if rows.is_empty() {
        let empty = s.history.is_empty();
        list = list.child(col().w_full().pt(95.).gap(14.).center().child(art::Gear::Chest.draw(48.)).child(
            label(if empty { "No changes to undo" } else { "No matching changes" }, 16., 580., t.text),
        ));
        let note = if empty {
            "Removed files and previous settings stay here until you restore them. Undo checks for newer edits first."
        } else {
            "Search by item, setting or path. Select All harnesses to include both Claude Code and Codex."
        };
        detail = detail.child(heading("Recovery", t)).child(paragraph(note, t));
    } else {
        let active_index = rows[s.history_position(&rows)];
        let selected = &s.history[active_index];
        recovery_entry = Some(selected);
        let keys = rows.clone();
        let entries = col()
            .key("history-rows")
            .w_full()
            .gap(4.)
            .padding(12.)
            .role("listbox")
            .label("Changes")
            .growth(rune::GrowthSpec::default())
            .reveal_selected(true)
            .virtual_selected_row(Some(&format!("entry-{}", selected.id)))
            .virtual_rows(
                rows.len(),
                82.,
                move |s: &State, i| format!("entry-{}", s.history[keys[i]].id).into(),
                move |s: &State, n| {
                    let entry = &s.history[rows[n]];
                    let id = entry.id.clone();
                    let active = rows[n] == active_index;
                    let path = if entry.is_group() {
                        format!("Claude Code and Codex  ·  {} locations", 1 + entry.additional.len())
                    } else {
                        s.paths.pretty(&entry.primary.target)
                    };
                    let action = entry.availability.map_or_else(
                        || "Removed".into(),
                        |mode| format!("Set to {}", mode.label().to_lowercase()),
                    );
                    control(t, format!("entry-{id}"), &entry.primary.title)
                        .role("option")
                        .checked(active)
                        .w_full()
                        .h(82.)
                        .px(12.)
                        .gap(12.)
                        .fill(if active { t.selected } else { Color::TRANSPARENT })
                        .border(1., if active { t.accent.alpha(0.52) } else { Color::TRANSPARENT })
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.selected_history = Some(id.clone());
                            tx.scroll_to_instant("history-detail", 0., 0.);
                        })
                        .child(if entry.is_group() {
                            both_providers(t, 22., if active { t.selected } else { t.bg })
                        } else {
                            provider_tile(entry.primary.harness, 32., t)
                        })
                        .child(
                            col()
                                .grow(1.)
                                .min_w(0.)
                                .gap(5.)
                                .child(label(&entry.primary.title, 13.5, 570., t.text).truncate())
                                .child(
                                    label(format!("{action}  ·  {}", when(entry)), 12., 450., t.sub)
                                        .truncate(),
                                )
                                .child(mono(&path, 11., t.muted).truncate_middle().help(path)),
                        )
                        .child(label(
                            if entry.is_group() { "Both" } else { entry.primary.scope.label() },
                            12.,
                            450.,
                            t.muted,
                        ))
                },
            )
            .virtual_overscan(0.65, 0.2);
        list = list.child(col().key("results").grow(1.).w_full().min_h(0.).scroll(SCROLL).child(entries));
        let id = selected.id.clone();
        detail = detail
            .child(heading("Recovery", t))
            .child(if selected.kind == Kind::Skill {
                art::Gear::skill(&selected.primary.title).draw(48.)
            } else {
                provider_tile(selected.primary.harness, 42., t)
            })
            .child(label(&selected.primary.title, 19., 610., t.text).w_full().wrap());
        if selected.is_group() {
            let mut locations = col().key("history-locations").w_full().gap(12.);
            for original in selected.originals() {
                locations = locations.child(detail::skill_location(
                    t,
                    original.harness,
                    original.scope,
                    &s.paths.pretty(&original.target),
                    original.link,
                ));
            }
            detail = detail.child(line(t)).child(heading("Original locations", t)).child(locations);
        } else {
            detail = detail
                .child(
                    label(
                        format!(
                            "{} · {} · {}",
                            selected.primary.harness.label(),
                            selected.primary.scope.label(),
                            singular(selected.kind)
                        ),
                        12.,
                        480.,
                        t.sub,
                    )
                    .w_full()
                    .wrap(),
                )
                .child(line(t))
                .child(heading("Original location", t))
                .child(detail::path_line(t, &s.paths.pretty(&selected.primary.target), &FOLDER));
        }
        if let Some(k) = &selected.property {
            detail = detail.child(mono(k, 12., t.accent).w_full().wrap());
        }
        let explanation = if selected.is_group() {
            "Restore all locations together. If any path is occupied, nothing will be overwritten."
        } else if selected.created {
            "This change created the settings file. Undo removes it only if its contents are still unchanged."
        } else if selected.property.is_some() {
            "Restore the previous file exactly. Undo any newer changes to this file first."
        } else {
            "Return this item to its original location. If the path is occupied, the current item stays untouched."
        };
        let action = if selected.is_group() {
            "Restore for both harnesses"
        } else if selected.availability.is_some() {
            "Undo change"
        } else {
            "Restore item"
        };
        detail = detail.child(paragraph(explanation, t)).child(
            dialogs::primary(t, "restore", action)
                .on_press(move |s: &mut State, tx: &mut Tx| s.undo(&id, tx)),
        );
    }
    if !s.history.is_empty() || s.inventory.warnings.iter().any(|w| w.contains("recovery")) {
        let journal = s.journal();
        let recovery_folder =
            recovery_entry.map_or_else(|| journal.location(), |e| journal.location_for(&e.id)).to_owned();
        let note = if s.demo.is_some() {
            "Demo history lasts until you quit."
        } else {
            "Local backups are unencrypted and can include masked values."
        };
        detail = detail
            .child(line(t))
            .child(detail::path_line(t, &s.paths.pretty(&recovery_folder), &HISTORY))
            .child(paragraph(note, t))
            .child(
                button(t, "reveal-history", "Show recovery folder", &FOLDER)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.reveal(&recovery_folder, tx)),
            );
    }
    row().grow(1.).h_full().min_w(0.).child(list).child(vline(t)).child(detail.scroll(SCROLL))
}

#[derive(Clone, Copy)]
enum PathRow {
    Provider(Harness, usize),
    Location(usize),
    Missing(Harness, usize),
}

impl PathRow {
    fn key(self) -> String {
        match self {
            Self::Provider(h, _) => format!("paths-{h:?}"),
            Self::Location(i) => format!("path-{i}"),
            Self::Missing(h, _) => format!("missing-{h:?}"),
        }
    }
}

pub fn sources(s: &State, t: Theme) -> El {
    let head = row()
        .w_full()
        .px(24.)
        .h(74.)
        .center_y()
        .gap(12.)
        .child(art::Gear::Map.draw(32.))
        .child(label("Load paths", 23., 610., t.text))
        .child(spacer())
        .child(
            button(t, "explain", "How loading works", &INFO)
                .on_press(|s: &mut State| s.dialog = Some(Dialog::Learn)),
        );
    let mut context = col().w_full().px(24.).py(14.).gap(9.);
    if let Some(dir) = &s.inventory.folder {
        context = context.child(detail::path_line(t, &s.paths.pretty(dir), &FOLDER));
        if let Some(root) = s.inventory.git_root.as_ref().filter(|root| *root != dir) {
            context = context.child(detail::path_line(
                t,
                &format!("Repository  ·  {}", s.paths.pretty(root)),
                &PATHS,
            ));
        }
        if let Some(root) = s.inventory.codex_root.as_ref().filter(|p| {
            *p != dir && s.inventory.git_root.as_ref() != Some(*p) && s.matches_harness(Harness::Codex)
        }) {
            context = context.child(detail::path_line(
                t,
                &format!("Codex root  ·  {}", s.paths.pretty(root)),
                &PATHS,
            ));
        }
    } else {
        context = context
            .child(paragraph("Global configuration only. Open a folder to include workspace files.", t));
    }
    let query = s.query.text.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut sticky = Vec::new();
    for &h in Harness::ALL {
        if !s.matches_harness(h) {
            continue;
        }
        let (found, absent): (Vec<_>, Vec<_>) = s
            .inventory
            .locations
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                l.harness == h
                    && (query.is_empty()
                        || l.path.to_string_lossy().to_lowercase().contains(&query)
                        || s.paths.pretty(&l.path).to_lowercase().contains(&query)
                        || l.scope.label().to_lowercase().contains(&query)
                        || l.note.to_lowercase().contains(&query))
            })
            .partition(|(_, l)| l.exists);
        if found.is_empty() && absent.is_empty() {
            continue;
        }
        sticky.push(rows.len());
        rows.push(PathRow::Provider(h, found.len()));
        rows.extend(found.into_iter().map(|(i, _)| PathRow::Location(i)));
        if !absent.is_empty() {
            rows.push(PathRow::Missing(h, absent.len()));
            if s.show_missing.contains(&h) || !query.is_empty() {
                rows.extend(absent.into_iter().map(|(i, _)| PathRow::Location(i)));
            }
        }
    }
    let mut content = col().key("path-rows").w_full().px(21.).pb(24.);
    if rows.is_empty() {
        content = content.child(label("No matching paths", 16., 580., t.sub).mt(60.).w_full());
    } else {
        let keys = rows.clone();
        content = content
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                55.,
                move |_: &State, i| keys[i].key().into(),
                move |s: &State, n| {
                    let key = rows[n].key();
                    match rows[n] {
                        PathRow::Provider(h, count) => {
                            let mut title = row()
                                .key(key)
                                .w_full()
                                .h(55.)
                                .gap(10.)
                                .px(4.)
                                .center_y()
                                .fill(t.bg)
                                .child(provider(h, 22., t))
                                .child(label(h.label(), 17., 590., t.text))
                                .child(label(format!("{count} found"), 12., 450., t.muted))
                                .child(spacer());
                            if h == Harness::Codex && s.inventory.folder.is_some() {
                                let trust = s.inventory.codex_trust.as_deref().unwrap_or("not recorded");
                                title =
                                    title.child(label(format!("Project trust · {trust}"), 12., 450., t.sub));
                            }
                            title
                        }
                        PathRow::Location(i) => path_row(s, t, i, key),
                        PathRow::Missing(h, count) => {
                            let expanded = s.show_missing.contains(&h) || !s.query.text.trim().is_empty();
                            let name = format!("Checked but absent  ·  {count}");
                            let mut button = control(t, key, &name)
                                .gap(8.)
                                .px(8.)
                                .h(43.)
                                .w_full()
                                .child(glyph(if expanded { &DOWN } else { &CHEV }, 14., t.muted))
                                .child(heading(&name, t));
                            if s.query.text.trim().is_empty() {
                                button = button.on_press(move |s: &mut State, tx: &mut Tx| {
                                    tx.instant();
                                    if !s.show_missing.remove(&h) {
                                        s.show_missing.insert(h);
                                    }
                                });
                            } else {
                                button = button.cursor(Cursor::Default).focusable(false);
                            }
                            button
                        }
                    }
                },
            )
            .virtual_sticky_headers(sticky)
            .virtual_overscan(0.65, 0.2);
    }
    col()
        .grow(1.)
        .h_full()
        .min_h(0.)
        .min_w(0.)
        .child(head)
        .child(line(t))
        .child(context)
        .child(line(t))
        .child(col().key("results").w_full().grow(1.).min_h(0.).scroll(SCROLL).child(content))
}

fn path_row(s: &State, t: Theme, i: usize, key: String) -> El {
    let loc = &s.inventory.locations[i];
    let path = loc.path.clone();
    let shown = s.paths.pretty(&path);
    let mut r = row()
        .w_full()
        .h(54.)
        .center_y()
        .px(8.)
        .gap(10.)
        .child(dot(if loc.exists { t.green } else { t.muted.alpha(0.5) }, 6.))
        .child(label(loc.scope.label(), 11.5, 500., t.muted).w(79.))
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(4.)
                .child(
                    mono(&shown, 12., if loc.exists { t.text } else { t.sub }).truncate_middle().help(shown),
                )
                .child(label(&loc.note, 11.5, 420., t.muted).truncate().help_when_truncated(&loc.note)),
        );
    let copy = path.clone();
    r = r.child(
        tool(t, &format!("copy-location-{i}"), "Copy path", &COPY)
            .on_press(move |s: &mut State, tx: &mut Tx| s.copy(&copy.to_string_lossy(), "Path", tx)),
    );
    if loc.exists {
        let collection = Collection::Location(loc.harness, path.clone());
        let count = s.inventory.items.iter().filter(|item| collection.contains(item)).count();
        r = r.child(
            tool(t, &format!("show-location-{i}"), "Show in folder", &FOLDER)
                .on_press(move |s: &mut State, tx: &mut Tx| s.reveal(&path, tx)),
        );
        if count > 0 {
            let description = format!("Browse {count} {}", if count == 1 { "entry" } else { "entries" });
            r = r.child(
                control(t, format!("go-location-{i}"), &description)
                    .help(description)
                    .h(30.)
                    .w(62.)
                    .center()
                    .gap(6.)
                    .fill(t.accent.alpha(0.08))
                    .on_press(move |s: &mut State, tx: &mut Tx| s.browse(collection.clone(), tx))
                    .child(label(count.to_string(), 12., 540., t.accent))
                    .child(glyph(&ARROW, 15., t.accent)),
            );
        } else {
            r = r.child(el().w(62.));
        }
    }
    col().key(key).w_full().h(55.).child(r).child(line(t))
}
