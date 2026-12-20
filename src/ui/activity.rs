//! The usage view and the inventory share a single window and counting policy.
//! Reading a large session archive must never hold up workspace navigation.
use super::*;
use agent_workspace::usage::{Activity, Archive, Calendar, DAYS, Period, Stats, Trigger, Visit};
use chrono::{Days, NaiveDate};

#[derive(Default)]
pub(super) struct Usage {
    pub loader: Latest<Archive>,
    archive: Option<Archive>,
    repeat: bool,
    data: Activity,
    period: Period,
    has_reads: bool,
    include_reads: bool,
    triggers: bool,
    pub day: Option<usize>,
    page: usize,
}

impl Usage {
    pub fn new(paths: &Locations, background: bool) -> Self {
        Self { archive: (!background).then(|| Archive::read(paths)), ..Default::default() }
    }

    pub fn refresh(&mut self, paths: &Locations, background: bool) {
        if !background {
            self.archive = Some(Archive::read(paths));
        } else if self.loader.is_pending() {
            // Coalesce refreshes so a cold scan never starts competing with
            // itself for the on-disk cache. A folder switch can use either result.
            self.repeat = true;
        } else {
            self.loader.request(paths.clone(), |paths| Archive::read(&paths));
        }
    }

    pub fn poll(&mut self, paths: &Locations, inventory: &Inventory) -> bool {
        let Some(archive) = self.loader.take() else { return false };
        if self.archive.as_ref().is_some_and(|a| a.as_of.date_naive() != archive.as_of.date_naive()) {
            self.select_day(None);
        }
        self.archive = Some(archive);
        self.rematch(inventory);
        if std::mem::take(&mut self.repeat) {
            self.refresh(paths, true);
        }
        true
    }

    pub fn rematch(&mut self, inventory: &Inventory) {
        if let Some(archive) = &self.archive {
            self.data = archive.match_inventory(inventory);
            self.has_reads = self.data.has_inferred();
        }
    }

    pub(super) fn select_day(&mut self, day: Option<usize>) {
        self.day = day;
        self.page = 0;
    }

    fn toggle_reads(s: &mut State, tx: &mut Tx) {
        tx.instant();
        s.usage.include_reads = !s.usage.include_reads;
        s.usage.page = 0;
    }

    pub(super) fn calendar(&self, index: usize, peer: Option<usize>) -> Calendar {
        self.data.calendar(index, peer, self.period, self.include_reads)
    }

    fn date(&self, day: usize) -> NaiveDate {
        let today = self.archive.as_ref().expect("usage loaded").as_of.date_naive();
        today - Days::new((DAYS - 1 - day) as u64)
    }
}

pub(super) fn periods(s: &State, t: Theme, compact: bool) -> El {
    let mut group =
        row().key("period").center_y().gap(2.).padding(3.).radius(6.).fill(t.inset).border(1., t.line);
    for range in Period::ALL {
        let days = range.len_days();
        let active = range == s.usage.period;
        let name = format!("Show the last {days} days of skill usage");
        group = group.child(
            control(t, format!("days-{days}"), &name)
                .help(name)
                .h(23.)
                .w(if compact { 32. } else { 39. })
                .center()
                .radius(4.)
                .checked(active)
                .fill(if active { t.raised } else { Color::TRANSPARENT })
                .border(1., if active { t.border } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.instant();
                    s.usage.period = range;
                    s.usage.select_day(None);
                })
                .child(label(
                    format!("{days}d"),
                    11.5,
                    if active { 620. } else { 480. },
                    if active { t.accent } else { t.muted },
                )),
        );
    }
    group
}

const READS_HELP: &str =
    "Include inferred Codex reads of SKILL.md in all maps. A read alone does not confirm an invocation.";

pub(super) fn reads_filter(s: &State, t: Theme, width: f32) -> Option<El> {
    let active = s.usage.include_reads;
    if !active && (!s.usage.has_reads || s.harness == Some(Harness::Claude)) {
        return None;
    }
    let ink = if active { t.purple } else { t.muted };
    let button = control(t, "usage-reads", "Include inferred reads for all skills")
        .help(READS_HELP)
        .h(29.)
        .px(7.)
        .center()
        .gap(5.)
        .checked(active)
        .fill(if active { t.badge_fill(t.purple) } else { Color::TRANSPARENT })
        .border(1., if active { t.purple.alpha(0.5) } else { t.border })
        .on_press(Usage::toggle_reads)
        .child(glyph(if active { &CHECK } else { &HISTORY }, 13., ink))
        .child(label(if width < 565. { "Reads" } else { "Inferred reads" }, 11.5, 500., ink));
    Some(button)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScopeMap {
    Project,
    Global,
}

impl ScopeMap {
    fn visible(s: &State) -> impl Iterator<Item = Self> {
        [Self::Project, Self::Global]
            .into_iter()
            .filter(move |&scope| scope == Self::Global || s.inventory.folder.is_some())
    }
    fn name(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Global => "Global",
        }
    }
    fn icon(self) -> &'static rune::Icon {
        match self {
            Self::Project => &FOLDER,
            Self::Global => &GLOBE,
        }
    }
    fn ink(self, t: Theme) -> Color {
        match self {
            Self::Project => t.accent,
            Self::Global => Color::srgb(if t.dark { 0x6adecb } else { 0x07675c }),
        }
    }
    fn days(self, calendar: &Calendar, period: Period) -> &[u32] {
        let heat = match self {
            Self::Project => &calendar.project,
            Self::Global => &calendar.global,
        };
        &heat[period.start()..]
    }
    fn color(self, t: Theme, count: u32) -> Color {
        // Empty days recede into the background. Even the first active step
        // has to be legible at the five-point size used in a narrow list.
        let colors = match (self, t.dark) {
            (Self::Project, true) => [0x252f45, 0xac7129, 0xcf8e2f, 0xeeaa42, 0xffdb84],
            (Self::Global, true) => [0x252f45, 0x268b7d, 0x25a397, 0x40c5b2, 0x80eedd],
            (Self::Project, false) => [0xece7df, 0xc2710b, 0xa45605, 0x813e05, 0x592702],
            (Self::Global, false) => [0xece7df, 0x2c9281, 0x167867, 0x0f5e54, 0x07433d],
        };
        Color::srgb(colors[count.min(4) as usize])
    }
}

// Seven days across, oldest at top left. The legend and the button use the
// same geometry so the two columns stay aligned as the split view narrows.
#[derive(Clone, Copy)]
struct Mini {
    side: f32,
    gap: f32,
    digits: f32,
    gutter: f32,
}

impl Mini {
    const COUNT_GAP: f32 = 3.;

    fn new(width: f32) -> Self {
        if width < 500. {
            Self { side: 5., gap: 1., digits: 20., gutter: 16. }
        } else {
            Self { side: 6., gap: 2., digits: 22., gutter: 20. }
        }
    }
    fn width(self) -> f32 {
        self.side * 7. + self.gap * 6. + Self::COUNT_GAP + self.digits
    }
    fn strip(self) -> El {
        row().center_y().gap(self.gutter).px(4.)
    }

    // The miniatures are a single click target. Paint one shape per map so
    // the virtual list doesn't have to lay out 56 separate cells per row.
    fn grid(self, t: Theme, scope: ScopeMap, days: &[u32]) -> El {
        let pitch = self.side + self.gap;
        let mut shape = rune::Shape::with_capacity(days.len());
        for (i, &n) in days.iter().enumerate() {
            let x = (i % 7) as f32 * pitch;
            let y = (i / 7) as f32 * pitch;
            shape = shape.rounded_rect([x, y, self.side, self.side], 1., scope.color(t, n));
        }
        rune::canvas(shape)
            .size(7. * pitch - self.gap, (days.len() / 7) as f32 * pitch - self.gap)
            .a11y_hidden()
    }
}

pub(super) fn legend(s: &State, t: Theme, width: f32) -> El {
    let mini = Mini::new(width);
    let mut strip = mini.strip();
    for scope in ScopeMap::visible(s) {
        let ink = scope.ink(t);
        strip = strip.child(
            row().w(mini.width()).gap(5.).center().child(glyph(scope.icon(), 12., ink)).child(label(
                scope.name(),
                11.,
                550.,
                ink,
            )),
        );
    }
    strip.pr(if width < 450. { 3. } else { 7. }).help(if s.inventory.folder.is_some() {
        "Skill usage · Global includes this project"
    } else {
        "Skill usage across all folders"
    })
}

pub(super) fn indicator(s: &State, t: Theme, index: usize, peer: Option<usize>, width: f32) -> El {
    let u = &s.usage;
    let cal = u.calendar(index, peer);
    let mini = Mini::new(width);
    let w = if s.inventory.folder.is_some() { mini.width() * 2. + mini.gutter } else { mini.width() } + 8.;
    let inferred = cal.inferred > 0;
    let mut summary = vec![format!("Last {} days", u.period.len_days())];
    let mut strip = mini.strip();
    for scope in ScopeMap::visible(s) {
        let days = scope.days(&cal, u.period);
        let total: u32 = days.iter().sum();
        summary.push(format!("{} {total}", scope.name()));
        let grid = mini.grid(t, scope, days);
        let ink = if total > 0 { scope.ink(t) } else { t.muted };
        let number = if total >= 1000 { format!("{}k", total / 1000) } else { total.to_string() };
        let size = if number.len() > 2 { 10.5 } else { 12. };
        let estimate = u.include_reads
            && match scope {
                ScopeMap::Project => cal.project_inferred > 0,
                ScopeMap::Global => inferred,
            };
        let ink = if estimate { t.purple } else { ink };
        let count = row()
            .min_w(mini.digits)
            .center_y()
            .justify_end()
            .child(text(number).font(font(size, 600.).features("'tnum' 1")).color(ink));
        strip = strip.child(row().gap(Mini::COUNT_GAP).center_y().child(grid).child(count));
    }
    if inferred {
        let state = if u.include_reads { "included" } else { "excluded" };
        summary.push(format!("{} inferred reads {state}", cal.inferred));
    }
    let missing = if u.archive.is_none() {
        Some("Reading…".to_owned())
    } else if !cal.has_history {
        Some("No history".to_owned())
    } else if inferred && cal.global.iter().all(|n| *n == 0) {
        let unit = if cal.inferred == 1 { "read" } else { "reads" };
        Some(format!("{} {unit}", cal.inferred))
    } else {
        None
    };
    if let Some(text) = missing {
        summary.insert(0, text.clone());
        strip = row().gap(5.).center();
        if inferred {
            strip = strip.child(glyph(&HISTORY, 13., t.muted));
        }
        strip = strip.child(label(text, 11.5, 480., t.muted));
    }
    let help = summary.join("  ·  ");
    control(t, format!("usage-{index}"), format!("{} usage · {help}", s.inventory.items[index].name))
        .help(format!("{help}\nOpen usage details"))
        .w(w)
        .h(43.)
        .center()
        .hover_fill(t.border.alpha(0.35))
        .on_press(move |s: &mut State, tx: &mut Tx| {
            let i = s.selected.filter(|i| Some(*i) == peer).unwrap_or(index);
            s.select(i, tx);
            s.tab = Tab::Usage;
        })
        .child(strip)
}

pub(super) fn inspector(s: &State, t: Theme, index: usize, width: f32, pad: f32) -> El {
    let u = &s.usage;
    let item = &s.inventory.items[index];
    let peer = s.peer(index);
    let mut content = col().key(format!("usage-detail-{index}")).w_full().px(pad).py(14.).gap(12.);
    let title = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(
            label(&item.name, 20., 650., t.text)
                .role("heading")
                .level(2)
                .truncate()
                .help_when_truncated(&item.name),
        )
        .child(spacer())
        .child(provider(item.harness, 17., t).help(item.harness.label()));
    let title = if let Some(j) = peer {
        let other = s.inventory.items[j].harness;
        title.child(provider(other, 17., t).help(other.label()))
    } else {
        title
    };
    let Some(archive) = u.archive.as_ref() else {
        return content.child(title).child(paragraph("Reading local session history…", t));
    };
    let date = |day| u.date(day).format("%b %-d").to_string();
    let project = s.inventory.folder.is_some();
    let context = if project {
        "Global includes this project".to_owned()
    } else {
        format!("Last {} days", u.period.len_days())
    };
    let span = format!("{} – {}   ·   {context}", date(u.period.start()), date(DAYS - 1));
    content = content.child(col().w_full().gap(4.).child(title).child(label(span, 12., 470., t.muted)));
    let cal = u.calendar(index, peer);
    let space = width - 2. * pad;
    content = content.child(calendars(s, t, &cal, space)).child(calendar_key(s, t, &cal));
    if cal.inferred > 0 {
        content = content.child(reads_toggle(t, u, cal.inferred));
    }
    let visits: Vec<_> = u
        .data
        .visits(index, peer)
        .filter(|v| {
            v.day >= u.period.start()
                && u.day.is_none_or(|day| day == v.day)
                && (u.include_reads || v.trigger != Trigger::Inferred)
        })
        .collect();
    if visits.is_empty() {
        let reason = if u.day.is_some() {
            "No matching uses on this day."
        } else if cal.inferred > 0 {
            "Only file reads were found. Include them to see when Codex opened this skill. A read alone does not confirm an invocation."
        } else if archive.files == 0 {
            "No recent local sessions found. Refresh after using a skill in Claude Code or Codex."
        } else {
            "No matching uses in this range. Sessions that were removed or never recorded won’t appear here."
        };
        content = content.child(line(t)).child(paragraph(reason, t).key("usage-empty"));
    } else {
        let local = project.then(|| Stats::from_visits(visits.iter().copied().filter(|v| v.in_project)));
        let total = Stats::from_visits(visits.iter().copied());
        content = content
            .child(line(t))
            .child(breakdown(t, u, local.as_ref(), &total, space, peer.is_none().then_some(item.harness)))
            .child(line(t))
            .child(recent(t, u, &visits, project));
    }
    let mut notes = col().w_full().gap(5.);
    let status = if u.loader.is_pending() {
        "Refreshing local sessions…".into()
    } else {
        format!("Local sessions only  ·  Updated {}", archive.as_of.format("%H:%M"))
    };
    notes = notes.child(label(status, 11.5, 450., t.muted).w_full().wrap().help(format!(
        "Scanned {} recent files, including {} unchanged files. Use Refresh to check for new activity.",
        archive.files, archive.reused
    )));
    if archive.incomplete > 0 {
        notes = notes.child(
            label("Some session records could not be read. Counts may be incomplete.", 11.5, 500., t.yellow)
                .key("usage-warning")
                .w_full()
                .wrap(),
        );
    }
    content.child(notes)
}

fn calendar_key(s: &State, t: Theme, cal: &Calendar) -> El {
    if let Some(day) = s.usage.day {
        let date = s.usage.date(day).format("%a, %b %-d").to_string();
        let count = cal.global[day];
        let unit = if count == 1 { "event" } else { "events" };
        return row()
            .key("day-filter")
            .w_full()
            .h(28.)
            .center_y()
            .pl(9.)
            .pr(3.)
            .radius(5.)
            .fill(t.selected)
            .child(label(format!("{date}  ·  {count} {unit}"), 12., 560., t.accent))
            .child(spacer())
            .child(
                control(t, "clear-day", "Show all days")
                    .h(24.)
                    .px(6.)
                    .gap(5.)
                    .on_press(|s: &mut State| s.usage.select_day(None))
                    .child(label("All days", 11.5, 550., t.accent))
                    .child(glyph(&CLOSE, 11., t.accent)),
            );
    }
    let project = s.inventory.folder.is_some();
    let mut legend = row().w_full().h(28.).center_y().gap(5.).child(label("Fewer", 11., 450., t.muted));
    for count in 0..=4 {
        let mut sample = col().gap(1.);
        for scope in ScopeMap::visible(s) {
            sample = sample
                .child(el().size(11., if project { 5. } else { 10. }).radius(1.).fill(scope.color(t, count)));
        }
        legend = legend.child(sample);
    }
    legend
        .child(label("More", 11., 450., t.muted))
        .child(spacer())
        .child(label("Click a day to filter", 11.5, 500., t.sub))
        .help("Each square is one day · 0, 1, 2, 3 or 4+ uses")
}

#[derive(Clone, Copy)]
struct Grid {
    width: f32,
    gap: f32,
    cell: f32,
    height: f32,
}

fn calendars(s: &State, t: Theme, cal: &Calendar, space: f32) -> El {
    let u = &s.usage;
    let project = s.inventory.folder.is_some();
    let show_weeks = u.period != Period::Week;
    let gutter = if space < 330. { 12. } else { 18. };
    let axis = if show_weeks { 43. } else { 0. };
    let width = if project { (space - axis - gutter) / 2. } else { space - axis };
    let gap = if width < 130. {
        2.
    } else if width < 165. {
        3.
    } else {
        4.
    };
    let cell = (width - 6. * gap) / 7.;
    let grid = Grid { width, gap, cell, height: cell.clamp(18., 26.) };
    let mut maps = row().w_full().items_end();
    if show_weeks {
        let mut weeks = col().key("week-labels").w(axis).gap(gap).a11y_hidden();
        for day in (u.period.start()..DAYS).step_by(7) {
            weeks = weeks.child(row().h(grid.height).center_y().child(label(
                u.date(day).format("%b %-d").to_string(),
                10.5,
                490.,
                t.muted,
            )));
        }
        maps = maps.child(weeks);
    }
    if project {
        maps = maps.child(heatmap(s, t, ScopeMap::Project, cal, grid)).child(el().w(gutter));
    }
    maps.child(heatmap(s, t, ScopeMap::Global, cal, grid))
}

fn heatmap(s: &State, t: Theme, scope: ScopeMap, cal: &Calendar, grid: Grid) -> El {
    let u = &s.usage;
    let days = scope.days(cal, u.period);
    let total: u32 = days.iter().sum();
    let active = days.iter().filter(|n| **n > 0).count();
    let color = scope.ink(t);
    let name = scope.name();
    let summary = format!("{name} · {total} uses in {active} active days");
    let header = row()
        .w_full()
        .center_y()
        .gap(5.)
        .child(glyph(scope.icon(), 14., color))
        .child(label(name, 13., 590., color).truncate())
        .child(spacer())
        .child(label(total.to_string(), 19., 660., color));
    let label_days = format!("{active} active day{}", if active == 1 { "" } else { "s" });
    let help = match scope {
        ScopeMap::Project => s.inventory.folder.as_ref().map(|p| s.paths.pretty(p)).unwrap_or_default(),
        ScopeMap::Global => "All local sessions, including those without a recorded folder".into(),
    };
    let head = col().w_full().gap(1.).child(header).child(label(label_days, 11.5, 460., t.muted)).help(help);
    let Grid { width, gap, cell, height } = grid;
    let mut calendar =
        col().key(format!("map-{name}")).role("group").label(summary).w(width).gap(gap).child(head);
    let mut weekdays = row().pt(3.).gap(gap);
    for day in u.period.start()..u.period.start() + 7 {
        let weekday = u.date(day).format("%a").to_string();
        weekdays = weekdays.child(row().w(cell).center().a11y_hidden().child(label(
            &weekday[..1],
            10.,
            520.,
            t.muted,
        )));
    }
    calendar = calendar.child(weekdays);
    for (week, chunk) in days.as_chunks::<7>().0.iter().enumerate() {
        let mut cells = row().gap(gap);
        for (offset, &count) in chunk.iter().enumerate() {
            let day = u.period.start() + 7 * week + offset;
            let selected = u.day == Some(day);
            let ink = scope.color(t, count);
            let help = format!(
                "{} · {name} · {count} use{}",
                u.date(day).format("%a, %b %-d"),
                if count == 1 { "" } else { "s" }
            );
            let mut square = control(t, format!("day-{name}-{day}"), &help)
                .help(help)
                .size(cell, height)
                .center()
                .radius(3.)
                .checked(selected)
                .fill(ink)
                .hover_fill(if selected { ink } else { ink.mix(t.text, 0.25) })
                .border(
                    if selected { 2. } else { 1. },
                    if selected {
                        t.text
                    } else if day == DAYS - 1 && u.day.is_none() {
                        color
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.instant();
                    s.usage.select_day((!selected).then_some(day));
                });
            if selected {
                let text = count_ink(ink);
                let number = if count > 99 && cell < 23. { "…".into() } else { count.to_string() };
                square =
                    square.child(label(number, if cell < 21. { 10. } else { 11.5 }, 650., text).truncate());
            }
            cells = cells.child(square);
        }
        calendar = calendar.child(cells);
    }
    calendar
}

fn count_ink(square: Color) -> Color {
    if square.luminance() > 0.18 { Color::srgb(0x000000) } else { Color::srgb(0xffffff) }
}

fn reads_toggle(t: Theme, u: &Usage, count: u32) -> El {
    let active = u.include_reads;
    let mut check = el()
        .size(15., 15.)
        .radius(4.)
        .center()
        .fill(if active { t.gold } else { Color::TRANSPARENT })
        .border(1., if active { t.gold } else { t.muted });
    if active {
        check = check.child(glyph(&CHECK, 12., t.on_gold));
    }
    control(t, "include-reads", "Include inferred reads for all skills")
        .role("checkbox")
        .checked(active)
        .gap(8.)
        .w_full()
        .h(28.)
        .help(READS_HELP)
        .on_press(Usage::toggle_reads)
        .child(check)
        .child(label("Include inferred reads", 12., 500., t.sub))
        .child(label(format!("({count})"), 12., 550., t.purple))
}

fn breakdown(
    t: Theme,
    u: &Usage,
    local: Option<&Stats>,
    total: &Stats,
    width: f32,
    only: Option<Harness>,
) -> El {
    let compact = local.is_some() && width < 360.;
    let mut tabs = row().gap(2.).padding(3.).radius(6.).fill(t.inset).border(1., t.line);
    for (triggers, name, short, key) in
        [(false, "By harness", "Harness", "by-harness"), (true, "By trigger", "Trigger", "by-trigger")]
    {
        let active = triggers == u.triggers;
        tabs = tabs.child(
            control(t, key, name)
                .h(23.)
                .px(if compact { 6. } else { 10. })
                .center()
                .radius(4.)
                .checked(active)
                .fill(if active { t.raised } else { Color::TRANSPARENT })
                .border(1., if active { t.border } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State| s.usage.triggers = triggers)
                .child(label(
                    if compact { short } else { name },
                    11.5,
                    550.,
                    if active { t.text } else { t.muted },
                )),
        );
    }
    let mut table = col().key("usage-stats").gap(8.).w_full();
    let col_w = (width * 0.235).clamp(69., 94.);
    let value = |text, ink| row().w(col_w).center_y().child(spacer()).child(label(text, 12., 550., ink));
    let metric = |name: El, get: fn(&Stats) -> String| {
        let mut r = row().w_full().center_y().h(17.).gap(5.).child(name).child(spacer());
        if let Some(here) = local {
            r = r.child(value(get(here), t.text));
        }
        r.child(value(get(total), t.text))
    };
    let mut header = row().w_full().center_y().gap(5.).child(tabs).child(spacer());
    if local.is_some() {
        header = header.child(value("Project".into(), ScopeMap::Project.ink(t)));
    }
    table = table.child(header.child(value("Global".into(), ScopeMap::Global.ink(t))));
    let label_row = |name: &str| label(name, 12., 470., t.sub);
    if u.triggers {
        table = table
            .child(metric(label_row("User request"), |x| x.explicit.to_string()))
            .child(metric(label_row("Agent call"), |x| x.automatic.to_string()));
        if total.unknown > 0 {
            table = table.child(metric(label_row("Unspecified"), |x| x.unknown.to_string()));
        }
    } else {
        let harness =
            |h: Harness| row().gap(7.).center_y().child(provider(h, 14., t)).child(label_row(h.label()));
        if only != Some(Harness::Codex) {
            table = table.child(metric(harness(Harness::Claude), |x| x.claude.to_string()));
        }
        if only != Some(Harness::Claude) {
            table = table.child(metric(harness(Harness::Codex), |x| x.codex.to_string()));
        }
    }
    if total.inferred > 0 {
        let name = if u.triggers { "Inferred reads" } else { "Of which inferred" };
        table = table.child(metric(label(name, 11.5, 480., t.purple), |x| x.inferred.to_string()));
    }
    let last = if total.inferred > 0 { "Last seen" } else { "Last used" };
    table = table.child(metric(label_row("Sessions"), |x| x.sessions.to_string()));
    if u.day.is_some() {
        table.child(metric(label_row(last), |x| {
            x.last.map(|at| at.format("%H:%M").to_string()).unwrap_or_else(|| "—".into())
        }))
    } else {
        table.child(metric(label_row(last), |x| {
            x.last.map(|at| at.format("%b %-d").to_string()).unwrap_or_else(|| "—".into())
        }))
    }
}

fn recent(t: Theme, u: &Usage, visits: &[&Visit], project: bool) -> El {
    const SIZE: usize = 5;
    let pages = visits.len().div_ceil(SIZE);
    let page = u.page.min(pages.saturating_sub(1));
    let mut head = row()
        .w_full()
        .center_y()
        .gap(4.)
        .child(heading(if u.day.is_some() { "Selected day" } else { "Recent activity" }, t))
        .child(spacer());
    if pages > 1 {
        let nav = |key, name, icon, to: Option<usize>| {
            let mut b = tool(t, key, name, icon).size(23., 23.);
            if let Some(next) = to {
                b = b.on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.instant();
                    s.usage.page = next;
                });
            } else {
                b = b.opacity(0.35).focusable(false).cursor(Cursor::Default);
            }
            b
        };
        head = head
            .child(nav("events-newer", "Newer activity", &BACK, page.checked_sub(1)))
            .child(mono(format!("{} / {pages}", page + 1), 11., t.muted).key(format!("events-page-{page}")))
            .child(nav("events-older", "Older activity", &ARROW, (page + 1 < pages).then_some(page + 1)));
    }
    let mut list = col().key("usage-recent").w_full().gap(9.).child(head);
    for v in visits.iter().skip(page * SIZE).take(SIZE) {
        let trigger = match v.trigger {
            Trigger::Automatic => "Agent call",
            Trigger::Explicit => "User request",
            Trigger::Inferred => "Inferred read",
            Trigger::Unknown => "Unspecified",
        };
        let trigger_color = if v.trigger == Trigger::Inferred { t.purple } else { t.sub };
        let mut event = row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(provider(v.harness, 14., t).help(v.harness.label()))
            .child(row().w(84.).child(label(trigger, 12., 480., trigger_color)));
        if project {
            event = if v.in_project {
                event.child(label("Project", 11.5, 490., t.accent).help("This project"))
            } else {
                event.child(
                    label("Other", 11.5, 490., t.muted).help("Outside this project or no recorded folder"),
                )
            };
        }
        list = list.child(event.child(spacer()).child(mono(
            v.at.format("%b %-d   %H:%M").to_string(),
            11.5,
            t.muted,
        )));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_days_stand_out_and_selected_counts_remain_readable() {
        let contrast = |a: Color, b: Color| {
            let a = a.luminance() + 0.05;
            let b = b.luminance() + 0.05;
            a.max(b) / a.min(b)
        };
        for dark in [false, true] {
            let t = Theme::new(dark);
            for scope in [ScopeMap::Project, ScopeMap::Global] {
                let empty = scope.color(t, 0);
                let mut previous = empty;
                for n in 0..=4 {
                    let color = scope.color(t, n);
                    assert!(contrast(count_ink(color), color) >= 4.5);
                    if n > 0 {
                        assert!(contrast(color, empty) >= 3.);
                        assert!(contrast(color, previous) >= 1.3);
                        assert_eq!(color.luminance() > previous.luminance(), dark);
                    }
                    previous = color;
                }
            }
        }
    }
}
