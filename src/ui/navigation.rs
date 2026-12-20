use super::*;

pub fn titlebar(s: &State, t: Theme, side: f32, insets: rune::ChromeInsets, width: f32) -> El {
    let leading = insets.leading.max(12.);
    let brand_width = if s.sidebar { side } else { leading + 42. };
    let mut brand = row().h_full().w(brand_width).pl(leading).pr(10.).center_y().window_drag();
    if s.sidebar {
        let room = brand_width - leading;
        let compact = room < 160.;
        if room >= 124. {
            brand = brand.child(art::Gear::Pack.draw(if compact { 24. } else { 32. }).mr(4.));
        }
        brand = brand
            .child(if room >= 100. {
                art::wordmark(t, compact)
            } else {
                label(APP_NAME, 13., 650., t.text).truncate()
            })
            .child(spacer());
    }
    brand = brand.child(
        tool(t, "sidebar-toggle", "Toggle sidebar", &SIDEBAR)
            .on_press(|s: &mut State| s.sidebar = !s.sidebar),
    );
    let folder = s.inventory.folder.as_deref();
    let name = folder
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| if folder.is_some() { "/".into() } else { "Global".into() });
    let scope = control(t, "scope", "Switch workspace")
        .h(34.)
        .px(8.)
        .max_w(if width < 1050. { 162. } else { 245. })
        .gap(8.)
        .help(
            folder
                .map(|p| s.paths.pretty(p))
                .unwrap_or_else(|| "Global configuration across all workspaces".into()),
        )
        .on_press(|s: &mut State| s.dialog = Some(Dialog::Switch))
        .child(glyph(if folder.is_some() { &FOLDER } else { &GLOBE }, 17., t.accent))
        .child(label(name, 13., 550., t.text).truncate_middle())
        .child(glyph(&DOWN, 13., t.sub));
    let mut controls =
        row().h_full().pl(12.).pr(14. + insets.trailing).gap(8.).center_y().grow(1.).min_w(0.).window_drag();
    if !s.trail.is_empty() {
        controls = controls.child(tool(t, "back", "Back   ⌘[", &BACK).on_press(State::back));
    }
    controls = controls.child(scope);
    if s.demo.is_some() {
        controls = controls.child(label("DEMO", 10., 600., t.yellow));
    }
    let mut open = control(t, "open-folder", "Open folder")
        .help("Open folder   ⌘O")
        .h(31.)
        .px(9.)
        .gap(6.)
        .border(1., t.border)
        .on_press(State::open_folder)
        .child(glyph(&FOLDER, 15., t.sub));
    if width > 1030. {
        open = open.child(label("Open folder", 12., 500., t.sub));
    }
    controls = controls.child(open);
    {
        let prompt = match s.page {
            Page::Library(k) => format!("Search {}", k.label().to_lowercase()),
            Page::Sources => "Search paths".into(),
            Page::History => "Search changes".into(),
            Page::Contents => "Search entries".into(),
        };
        let search = text_input(&s.query, font(12.5, 400.))
            .key("search")
            .label(prompt.clone())
            .single_line()
            .placeholder(prompt, t.muted)
            .color(t.text)
            .grow(1.)
            .min_w(24.)
            .h(17.)
            .on_edit(|s: &mut State| &mut s.query);
        let mut field = row()
            .h(32.)
            .w((width * 0.225).clamp(185., 340.))
            .shrink()
            .gap(7.)
            .pl(10.)
            .pr(6.)
            .center_y()
            .radius(5.)
            .border(1., t.border)
            .fill(t.inset)
            .child(glyph(&SEARCH, 16., t.muted))
            .child(search);
        field = if s.query.text.is_empty() {
            field.child(row().h(19.).px(5.).center().radius(4.).border(1., t.border).child(label(
                if cfg!(target_os = "macos") { "⌘ F" } else { "Ctrl F" },
                10.,
                500.,
                t.muted,
            )))
        } else {
            field.child(
                control(t, "clear-search", "Clear search")
                    .size(21., 21.)
                    .center()
                    .on_press(|s: &mut State| s.query.replace_text(""))
                    .child(glyph(&CLOSE, 15., t.sub)),
            )
        };
        controls = controls.child(field.ml(10.)).child(spacer());
    }
    let mut undo = tool(t, "undo", "Undo last change   ⌘Z", &UNDO);
    if let Some(e) = s.history.first() {
        let id = e.id.clone();
        let scope =
            if e.is_group() { "Claude Code and Codex".into() } else { s.paths.pretty(&e.primary.target) };
        undo = undo
            .help(format!("Undo {}  ·  {scope}   ⌘Z", e.primary.title))
            .on_press(move |s: &mut State, tx: &mut Tx| s.undo(&id, tx));
    } else {
        undo = undo.opacity(0.38).focusable(false).cursor(Cursor::Default).help("No changes to undo");
    }
    controls = controls
        .child(tool(t, "refresh", "Rescan   ⌘R", &REFRESH).on_press(State::refresh))
        .child(undo)
        .child(
            tool(
                t,
                "appearance",
                if t.dark { "Use light appearance" } else { "Use dark appearance" },
                if t.dark { &SUN } else { &MOON },
            )
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.appearance = Some(!t.dark);
                tx.set_color_scheme(if t.dark { ColorScheme::Light } else { ColorScheme::Dark });
            }),
        );
    row()
        .key("toolbar")
        .w_full()
        .h(TOP)
        .fill(t.side)
        .window_drag()
        .center_y()
        .child(brand)
        .child(vline(t))
        .child(controls)
}

fn nav_row(t: Theme, key: &str, name: &str, g: El, selected: bool, height: f32, count: Option<usize>) -> El {
    let ink = if selected { t.accent } else { t.sub };
    let mut result = control(t, key, name)
        .w_full()
        .h(height)
        .px(10.)
        .gap(10.)
        .checked(selected)
        .fill(if selected { t.selected } else { Color::TRANSPARENT })
        .border(1., if selected { t.accent.alpha(0.36) } else { Color::TRANSPARENT })
        .hover_fill(if selected { t.selected } else { t.hover })
        .child(g)
        .child(
            label(name, if height <= 32. { 12.5 } else { 13. }, if selected { 580. } else { 460. }, ink)
                .truncate(),
        )
        .child(spacer());
    if let Some(count) = count {
        result = result.child(
            text(count.to_string()).font(font(11.5, 500.).features("'tnum' 1")).color(if selected {
                t.accent
            } else {
                t.muted
            }),
        );
    }
    result
}

pub fn sidebar(s: &State, t: Theme, width: f32, height: f32) -> El {
    let short = height < 745.;
    let rh = if short { 29. } else { 33. };
    let section = |name| heading(name, t).ml(11.).mb(if short { 3. } else { 6. });
    let mut top =
        col().w_full().px(11.).pt(if short { 13. } else { 21. }).pb(10.).gap(2.).child(section("Harness"));
    for (i, (name, harness)) in
        [("All harnesses", None), ("Claude Code", Some(Harness::Claude)), ("Codex", Some(Harness::Codex))]
            .into_iter()
            .enumerate()
    {
        let selected = s.harness == harness;
        let logo = match harness {
            None => glyph(&LAYERS, 17., if selected { t.accent } else { t.sub }),
            Some(h) => el().size(17., 17.).center().child(provider(h, 17., t)),
        };
        let mut nav = nav_row(t, &format!("harness-{i}"), name, logo, selected, rh, None)
            .on_press(move |s: &mut State, tx: &mut Tx| s.choose_harness(harness, tx));
        if selected {
            nav = nav.child(glyph(&CHECK, 15., t.accent));
        }
        top = top.child(nav);
    }
    top = top.child(el().h(if short { 8. } else { 14. })).child(section("Inventory"));
    for &kind in Kind::ALL {
        let selected = s.page == Page::Library(kind);
        let g = art::Gear::category(kind).draw(16.);
        top = top.child(
            nav_row(t, &format!("nav-{kind:?}"), kind.label(), g, selected, rh, Some(s.count(kind)))
                .on_press(move |s: &mut State, tx: &mut Tx| s.navigate(Page::Library(kind), tx)),
        );
    }
    let mut bottom = col().px(11.).py(if short { 6. } else { 10. }).gap(2.).w_full();
    for (page, name, key, icon, count) in [
        (Page::Sources, "Load paths", "nav-sources", &PATHS, None),
        (
            Page::History,
            "Change history",
            "nav-history",
            &HISTORY,
            Some(s.history.iter().filter(|e| e.originals().any(|o| s.matches_harness(o.harness))).count()),
        ),
    ] {
        let active = s.page == page;
        let g = glyph(icon, 17., if active { t.accent } else { t.sub });
        bottom = bottom.child(
            nav_row(t, key, name, g, active, 32., count)
                .on_press(move |s: &mut State, tx: &mut Tx| s.navigate(page, tx)),
        );
    }
    let count = s.inventory.warnings.len();
    let status = if s.scanning() {
        "Scanning…".into()
    } else if count == 0 {
        let found = s.inventory.locations.iter().filter(|l| l.exists).count();
        format!("{found} {} found", if found == 1 { "source" } else { "sources" })
    } else {
        format!("{count} scan {}", if count == 1 { "warning" } else { "warnings" })
    };
    let mut footer = control(t, "scan-status", &status).h(28.).px(6.).gap(7.).shrink();
    footer = if count > 0 {
        footer.on_press(|s: &mut State| s.dialog = Some(Dialog::Warnings)).child(glyph(&WARN, 14., t.yellow))
    } else {
        footer
            .on_press(|s: &mut State, tx: &mut Tx| s.navigate(Page::Sources, tx))
            .child(dot(if s.scanning() { t.accent } else { t.green }, 6.))
    };
    col()
        .key("sidebar")
        .role("navigation")
        .label("Browse workspace")
        .h_full()
        .w(width)
        .fill(t.side)
        .child(col().key("navigation-scroll").w_full().min_h(0.).grow(1.).scroll(SCROLL).child(top))
        .child(line(t))
        .child(bottom)
        .child(
            row()
                .w_full()
                .h(47.)
                .px(15.)
                .center_y()
                .justify_between()
                .child(
                    footer.child(
                        label(status, 11.5, 450., if count > 0 { t.yellow } else { t.muted }).truncate(),
                    ),
                )
                .child(
                    tool(t, "guide", "How loading works", &INFO)
                        .on_press(|s: &mut State| s.dialog = Some(Dialog::Learn)),
                ),
        )
}
