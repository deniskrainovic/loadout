use super::*;

fn row_height(skill: bool, narrow: bool) -> f32 {
    if skill {
        54.
    } else if narrow {
        58.
    } else {
        62.
    }
}

pub fn list(s: &State, t: Theme, results: Vec<usize>, selected: Option<usize>, width: f32) -> El {
    let narrow = width < 450.;
    let (page_title, total, show_invocation) = match s.page {
        Page::Library(k) => (k.label().to_owned(), s.count(k), matches!(k, Kind::Skill | Kind::Command)),
        Page::Contents => {
            let collection = s.collection.as_ref().expect("contents always has a collection");
            let mut invocation = false;
            let total = s
                .inventory
                .items
                .iter()
                .filter(|item| collection.contains(item))
                .inspect(|item| invocation |= item.invocation.is_some())
                .count();
            (collection.label(), total, invocation)
        }
        _ => unreachable!(),
    };
    let skills = s.page == Page::Library(Kind::Skill)
        || (s.page == Page::Contents && results.iter().any(|&i| s.inventory.items[i].kind == Kind::Skill));
    let compact_header = skills && width < 500.;
    let has_filters = s.filters.visibility != Visibility::All || s.filters.origin != Origin::All;
    let mut filter = control(t, "open-filters", "Filter by scope or status")
        .h(30.)
        .px(9.)
        .gap(6.)
        .fill(if has_filters { t.selected } else { Color::TRANSPARENT })
        .border(1., if has_filters { t.accent.alpha(0.5) } else { t.border })
        .on_press(|s: &mut State| s.dialog = Some(Dialog::Filters))
        .child(glyph(&FILTER, 16., if has_filters { t.accent } else { t.sub }));
    if compact_header {
        filter = filter.help("Filter by scope or status");
    } else {
        filter = filter.child(label("Filter", 12., 500., if has_filters { t.accent } else { t.sub }));
    }
    if has_filters {
        filter = filter.child(dot(t.accent, 5.));
    }
    let count = if results.len() != total {
        format!("{} of {}", results.len(), total)
    } else {
        results.len().to_string()
    };
    let mut head = row()
        .w_full()
        .h(34.)
        .center_y()
        .gap(if compact_header { 5. } else { 9. })
        .child(
            label(&page_title, 24., 660., t.text)
                .role("heading")
                .level(1)
                .truncate_middle()
                .help_when_truncated(&page_title),
        )
        .child(
            row()
                .h(21.)
                .px(7.)
                .radius(4.)
                .fill(t.raised)
                .border(1., t.line)
                .center()
                .child(mono(count, 11., t.sub)),
        )
        .child(spacer());
    if skills {
        head = head.child(activity::periods(s, t, compact_header));
    }
    let head = head.child(filter);
    let mut header = col().w_full().pt(20.).pb(15.).px(if narrow { 14. } else { 22. }).gap(15.).child(head);
    if let Some(collection) = &s.collection {
        let detail = collection.subtitle(&s.paths);
        header = header.child(label(&detail, 12., 440., t.sub).w_full().truncate_middle().help(detail));
    }
    if show_invocation {
        let mut access = row().center_y().w_full().gap(if narrow { 2. } else { 4. });
        for (i, (choice, title)) in [
            (None, "All"),
            (Some(Invocation::Both), "User + agent"),
            (Some(Invocation::User), "User only"),
            (Some(Invocation::Agent), "Agent only"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = s.filters.access == choice;
            let mut btn = control(t, format!("access-{i}"), title)
                .checked(active)
                .gap(5.)
                .h(29.)
                .px(if narrow { 7. } else { 10. })
                .radius(4.)
                .fill(if active { t.gold } else { Color::TRANSPARENT })
                .hover_fill(if active { t.gold_hover } else { t.hover })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.filters.access = choice;
                    s.collapsed.clear();
                    s.reset_position(tx);
                });
            if let Some(inv) = choice
                && width > 500.
            {
                btn = btn.child(glyph(access_icon(inv), 12., if active { t.on_gold } else { t.access(inv) }));
            }
            access = access.child(btn.child(label(
                title,
                if narrow { 11. } else { 12. },
                if active { 600. } else { 480. },
                if active { t.on_gold } else { t.sub },
            )));
        }
        if skills && let Some(toggle) = activity::reads_filter(s, t, width) {
            access = access.child(spacer()).child(toggle);
        }
        header = header.child(access);
    }
    let mut body = col().w_full().key("results").grow(1.).min_h(0.).scroll(SCROLL);
    if results.is_empty() {
        let filtered = !s.query.text.is_empty() || s.filters != Filters::default();
        let txt = if filtered {
            "No matches".to_owned()
        } else if s.page == Page::Contents {
            "No entries here".into()
        } else {
            format!("No {} found", page_title.to_lowercase())
        };
        let primary = if filtered {
            button(t, "reset-results", "Clear search and filters", &ic::RESET)
                .on_press(|s: &mut State, tx: &mut Tx| s.reset_filter(tx))
        } else {
            button(t, "show-paths", "View load paths", &PATHS)
                .on_press(|s: &mut State, tx: &mut Tx| s.navigate(Page::Sources, tx))
        };
        body = body.child(
            col()
                .w_full()
                .center()
                .gap(12.)
                .pt(104.)
                .px(16.)
                .child(if filtered {
                    art::Gear::Lens.draw(48.)
                } else if let Page::Library(kind) = s.page {
                    art::Gear::category(kind).draw(48.)
                } else {
                    art::Gear::Chest.draw(48.)
                })
                .child(label(txt, 16., 600., t.text).truncate())
                .child(primary),
        );
    } else {
        #[derive(Clone, Copy)]
        enum Row {
            Group(Group, usize, bool),
            Definition(usize),
        }
        let mut rows = Vec::new();
        let mut groups = Vec::new();
        for section in results.chunk_by(|a, b| s.group(*a) == s.group(*b)) {
            let scope = s.group(section[0]);
            let closed = s.collapsed.contains(&scope);
            groups.push(rows.len());
            rows.push(Row::Group(scope, section.len(), closed));
            if !closed {
                rows.extend(section.iter().copied().map(Row::Definition));
            }
        }
        let keys = rows
            .iter()
            .map(|r| match r {
                Row::Group(scope, _, _) => format!("group-{scope:?}"),
                Row::Definition(i) => format!("item-{i}"),
            })
            .collect::<Vec<_>>();
        let row_height = row_height(skills, narrow);
        let selected_key = selected.map(|i| format!("item-{}", s.row_id(i)));
        let content = col()
            .key("rows")
            .role("listbox")
            .label(page_title)
            .w_full()
            .py(5.)
            .px(if narrow { 8. } else { 12. })
            .gap(2.)
            .growth(rune::GrowthSpec::default())
            .reveal_selected(true)
            .virtual_selected_row(selected_key.as_deref())
            .virtual_rows(
                rows.len(),
                row_height,
                move |_: &State, i| keys[i].clone().into(),
                move |s: &State, n| match rows[n] {
                    Row::Group(scope, count, closed) => {
                        let name = scope.label();
                        let header = control(t, format!("group-{scope:?}"), name)
                            .h(34.)
                            .px(9.)
                            .gap(7.)
                            .w_full()
                            .fill(t.bg)
                            .on_press(move |s: &mut State, tx: &mut Tx| {
                                tx.instant();
                                if !s.collapsed.remove(&scope) {
                                    s.collapsed.insert(scope);
                                }
                                s.usage.clear_selection();
                            })
                            .child(glyph(if closed { &CHEV } else { &DOWN }, 13., t.muted))
                            .child(heading(name, t))
                            .child(label(count.to_string(), 11., 500., t.muted))
                            .child(spacer());
                        // Keep the labels pinned to their own columns, below the filter bar.
                        if skills && !closed && !matches!(scope, Group::Category(k) if k != Kind::Skill) {
                            header.child(activity::legend(s, t, width))
                        } else {
                            header
                        }
                    }
                    Row::Definition(index) => {
                        let peer = s.peer(index);
                        let active = selected.is_some_and(|i| i == index || Some(i) == peer);
                        item_row(s, t, index, active, width, peer)
                    }
                },
            )
            .virtual_overscan(0.65, 0.2)
            .virtual_sticky_headers(groups);
        body = body.child(content);
    }
    col()
        .key("browser")
        .h_full()
        .w(width.max(0.))
        .min_h(0.)
        .fill(t.bg)
        .child(header)
        .child(line(t))
        .child(body)
}

fn item_row(s: &State, t: Theme, index: usize, selected: bool, width: f32, other: Option<usize>) -> El {
    let item = &s.inventory.items[index];
    let peer = other.map(|i| &s.inventory.items[i]);
    let narrow = width < 450.;
    let equipment = matches!(item.kind, Kind::Skill | Kind::Command);
    let skill = item.kind == Kind::Skill;
    // Leave room for a useful name even when a row needs both harness logos.
    let compact = skill && width < if s.inventory.folder.is_some() { 580. } else { 485. };
    let varies = peer.is_some_and(|p| p.invocation != item.invocation || p.status != item.status);
    let dim = skill
        && !selected
        && !varies
        && matches!(item.status, Status::Disabled | Status::Inactive | Status::Shadowed | Status::Duplicate);
    let mut title = row().center_y().w_full().gap(6.);
    let harnesses = || {
        let mut icons =
            row().center().gap(3.).child(provider(item.harness, 16., t).help(item.harness.label()));
        if let Some(other) = peer {
            icons = icons.child(provider(other.harness, 16., t).help(other.harness.label()));
        }
        if skill && !compact && s.harness.is_none() {
            icons = icons.w(38.);
        }
        if dim { icons.opacity(0.7) } else { icons }
    };
    if equipment && !compact {
        title = title.child(harnesses());
    }
    let ink = if selected {
        t.accent
    } else if dim {
        t.muted
    } else {
        t.text
    };
    title = title.child(
        label(&item.name, 13.5, if selected { 620. } else { 550. }, ink)
            .truncate()
            .help_when_truncated(&item.name),
    );
    if item.is_link() && peer.is_none() {
        title = title.child(glyph(&LINK, 13., t.muted));
    }
    let mut badge = if varies {
        label("Varies", 11.5, 500., t.yellow).help("Different rules for Claude Code and Codex")
    } else if item.status == Status::Active && item.invocation.is_none() {
        el()
    } else if item.status.available()
        && let Some(invocation) = item.invocation
    {
        if skill && invocation == Invocation::Both {
            row().h(22.).center_y().px(if compact { 0. } else { 8. }).child(label(
                invocation.label(),
                11.5,
                470.,
                t.muted,
            ))
        } else {
            badge(t, invocation)
        }
    } else {
        status_pill(t, item.status)
    };
    if !varies
        && (item.status == Status::Conditional && item.invocation.is_some()
            || item.status == Status::OnDemand)
    {
        badge = badge.help(item.status.label());
    }
    let mut description = format!("{} · {}", item.name, item.harness.label());
    if let Some(other) = peer {
        description.push_str(&format!(" and {}", other.harness.label()));
    }
    if varies {
        description.push_str(" · Rules vary by harness");
    } else {
        description.push_str(&format!(" · {}", item.status.label()));
        if item.status.available()
            && let Some(invocation) = item.invocation
        {
            description.push_str(&format!(" · {}", invocation.label()));
        }
    }
    let button = control(t, format!("item-{index}"), description)
        .role("option")
        .focus_selected(selected)
        .focusable(true)
        .w_full()
        .h(row_height(skill, narrow))
        .px(if narrow { 8. } else { 12. })
        .gap(if narrow { 8. } else { 12. })
        .radius(6.)
        .border(1., if selected { t.accent.alpha(0.52) } else { Color::TRANSPARENT })
        .fill(if selected { t.selected } else { Color::TRANSPARENT })
        .hover_fill(if selected { t.selected } else { t.hover })
        .on_press(move |s: &mut State, tx: &mut Tx| s.select(index, tx));
    let logo = if equipment {
        art::slot(item, t, selected, narrow)
    } else if peer.is_some() {
        let size = if narrow { 22. } else { 24. };
        let base = if selected { t.selected } else { t.bg };
        both_providers(t, size, base).help("Shared source · Claude Code and Codex")
    } else {
        provider_tile(item.harness, if narrow { 28. } else { 32. }, t)
    };
    let info = col().grow(1.).min_w(0.).gap(4.).child(title);
    let button = button.child(if dim { logo.opacity(0.6) } else { logo });
    if skill {
        let button = if compact {
            button.child(info.child(row().gap(6.).center_y().child(harnesses()).child(badge)))
        } else {
            button.child(info).child(row().w(92.).center_y().child(badge))
        };
        return button.child(activity::indicator(s, t, index, other, width));
    }

    let mut secondary = if item.summary.is_empty() {
        item.source.display().to_string()
    } else {
        item.summary.chars().take(175).collect()
    };
    if item.invocation.is_some() && matches!(item.status, Status::Conditional | Status::OnDemand) {
        secondary = format!("{}  ·  {secondary}", item.status.label());
    }
    let summary = label(secondary, 12., 400., if selected { t.sub } else { t.muted }).truncate().w_full();
    button.child(info.child(summary)).child(badge)
}
