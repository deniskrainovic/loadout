use super::*;
use rune::{Icon, tok::TextStyle};

pub const TOP: f32 = 54.0;
pub const SCROLL: ScrollSpec = ScrollSpec { stick_bottom: false };

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub side: Color,
    pub panel: Color,
    pub raised: Color,
    pub inset: Color,
    pub line: Color,
    pub border: Color,
    pub hover: Color,
    pub selected: Color,
    pub accent: Color,
    pub text: Color,
    pub sub: Color,
    pub muted: Color,
    pub orange: Color,
    pub blue: Color,
    pub green: Color,
    pub red: Color,
    pub yellow: Color,
}
impl Theme {
    pub fn new(dark: bool) -> Self {
        let p = |day, night| Color::srgb(if dark { night } else { day });
        Self {
            dark,
            bg: p(0xffffff, 0x191a1e),
            side: p(0xf6f7f9, 0x141519),
            panel: p(0xfcfcfd, 0x1d1e23),
            raised: p(0xffffff, 0x25262c),
            inset: p(0xf1f2f5, 0x15161a),
            line: p(0xe5e6eb, 0x2d2e35),
            border: p(0xdcdde5, 0x393b44),
            hover: p(0xebecf1, 0x25262e),
            selected: p(0xeeedff, 0x302e4d),
            accent: p(0x5b50d7, 0xaca4ff),
            text: p(0x20212b, 0xf0f0f3),
            sub: p(0x535867, 0xb7b9c5),
            muted: p(0x747987, 0x969aa9),
            orange: p(0xd26439, 0xf19368),
            blue: p(0x3369c3, 0x86b9ff),
            green: p(0x12775e, 0x76d7ac),
            red: p(0xc03c44, 0xff8588),
            yellow: p(0xa5660c, 0xedbe6b),
        }
    }
    pub fn color(self, h: Harness) -> Color {
        match h {
            Harness::Claude => self.orange,
            Harness::Codex => self.blue,
        }
    }
    pub fn status(self, status: Status) -> Color {
        match status {
            Status::Active => self.green,
            Status::Conditional | Status::OnDemand => self.blue,
            Status::Invalid => self.red,
            Status::Unknown => self.yellow,
            _ => self.muted,
        }
    }
    pub fn access(self, inv: Invocation) -> Color {
        match inv {
            Invocation::Both => self.green,
            Invocation::User => self.yellow,
            Invocation::Agent => self.accent,
            Invocation::Neither => self.muted,
        }
    }
}

pub fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).tracking(if size >= 20. {
        -0.55
    } else if size >= 13. {
        -0.12
    } else {
        0.
    })
}
pub fn label(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into()).font(font(size, weight)).color(color)
}
pub fn mono(value: impl Into<String>, size: f32, color: Color) -> El {
    text(value.into()).font(font(size, 450.).mono().lh(size * 1.52)).color(color)
}
pub fn heading(value: &str, t: Theme) -> El {
    text(value.to_uppercase()).font(font(10.5, 600.).tracking(0.85)).color(t.muted)
}
pub fn paragraph(value: impl Into<String>, t: Theme) -> El {
    text(value.into()).font(font(13., 400.).lh(20.)).color(t.sub).w_full().wrap().selectable(true)
}
pub fn line(t: Theme) -> El {
    el().w_full().h(1.).fill(t.line)
}
pub fn vline(t: Theme) -> El {
    el().h_full().w(1.).fill(t.line)
}
pub fn dot(c: Color, size: f32) -> El {
    el().size(size, size).radius(size / 2.).fill(c)
}
pub fn glyph(g: &'static Icon, size: f32, c: Color) -> El {
    icon(g, size).color(c).a11y_hidden()
}
pub fn provider(h: Harness, size: f32, t: Theme) -> El {
    let id = match h {
        Harness::Claude => "claude-agent",
        Harness::Codex => "openai",
    };
    let g = rune_theme_opencode::provider_icons::named(id).unwrap_or(&ic::TERMINAL);
    glyph(g, if h == Harness::Codex { size * 1.15 } else { size }, t.color(h))
}
pub fn provider_tile(h: Harness, side: f32, t: Theme) -> El {
    el().size(side, side)
        .radius((side * 0.26).round())
        .center()
        .fill(t.color(h).alpha(if t.dark { 0.095 } else { 0.085 }))
        .child(provider(h, side * 0.67, t))
}

pub fn both_providers(t: Theme, size: f32, base: Color) -> El {
    let tile = |h| el().size(size, size).center().radius(7.).fill(base).child(provider_tile(h, size - 2., t));
    el().size(size + 10., size + 10.)
        .child(tile(Harness::Claude).absolute(0., 0.))
        .child(tile(Harness::Codex).absolute(10., 10.))
        .help("Claude Code and Codex")
}

pub fn control(t: Theme, key: impl Into<String>, name: impl Into<String>) -> El {
    row()
        .key(key.into())
        .label(name.into())
        .role("button")
        .focusable(true)
        .center_y()
        .cursor(Cursor::Pointer)
        .radius(7.)
        .hover_fill(t.hover)
        .press_fill(t.border)
        .focus_border(t.accent)
}
pub fn tool(t: Theme, key: &str, name: &str, g: &'static Icon) -> El {
    control(t, key, name).size(30., 30.).center().help(name).child(glyph(g, 17., t.sub))
}
pub fn button(t: Theme, key: &str, name: &str, g: &'static Icon) -> El {
    control(t, key, name)
        .h(32.)
        .px(10.)
        .center()
        .gap(7.)
        .fill(t.raised)
        .border(1., t.border)
        .child(glyph(g, 15., t.sub))
        .child(label(name, 12.5, 500., t.text))
}
pub fn status_pill(t: Theme, status: Status) -> El {
    let c = t.status(status);
    row()
        .center_y()
        .gap(6.)
        .h(22.)
        .px(8.)
        .radius(11.)
        .fill(c.alpha(if t.dark { 0.10 } else { 0.08 }))
        .child(dot(c, 6.))
        .child(label(status.label(), 11., 500., c))
}
pub fn badge(t: Theme, inv: Invocation) -> El {
    let color = t.access(inv);
    row()
        .h(23.)
        .px(8.)
        .gap(5.)
        .center_y()
        .radius(6.)
        .fill(color.alpha(if t.dark { 0.09 } else { 0.075 }))
        .child(label(inv.label(), 11.5, 500., color))
}

pub fn kind_icon(k: Kind) -> &'static Icon {
    match k {
        Kind::Skill => &SPARK,
        Kind::Setting => &SLIDERS,
        Kind::Instruction => &BOOK,
        Kind::Rule => &SHIELD,
        Kind::Agent => &BOT,
        Kind::Hook => &HOOK,
        Kind::Server => &ic::MCP,
        Kind::Plugin => &PUZZLE,
        Kind::Style => &PALETTE,
        Kind::Config => &FILE,
        Kind::Command => &SQUARE_TERMINAL,
    }
}
pub fn singular(k: Kind) -> &'static str {
    match k {
        Kind::Skill => "Skill",
        Kind::Setting => "Setting",
        Kind::Instruction => "Instruction",
        Kind::Rule => "Rule",
        Kind::Agent => "Agent",
        Kind::Hook => "Hook",
        Kind::Server => "MCP server",
        Kind::Plugin => "Plugin",
        Kind::Style => "Output style",
        Kind::Config => "Config file",
        Kind::Command => "Command",
    }
}

macro_rules! stroke {
    ($id:ident, $d:literal) => {
        pub static $id: Icon = Icon {
            name: concat!("loadout-", stringify!($id)),
            view: 24.,
            body: concat!(
                r#"<path fill="none" stroke="currentColor" stroke-width="1.75" "#,
                r#"stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/>"#,
            ),
        };
    };
}
stroke!(SPARK, "M11 3L13.5 10 20.5 12.5 13.5 15 11 22 8.5 15 1.5 12.5 8.5 10ZM19 2V7M16.5 4.5H21.5");
stroke!(LAYERS, "M2 7L12 2 22 7 12 12 2 7ZM2 12L12 17 22 12M2 17L12 22 22 17");
stroke!(PERSON, "M16 7A4 4 0 1 1 8 7A4 4 0 1 1 16 7ZM4 21V19C4 15 7 14 12 14S20 15 20 19V21");
stroke!(
    BOT,
    "M12 3V7M10 3H12M6 7H18Q21 7 21 10V17Q21 20 18 20H6Q3 20 3 17V10Q3 7 6 7ZM1 12V15M23 12V15M8.5 12V15M15.5 12V15"
);
stroke!(HOOK, "M12 2A3 3 0 1 1 12 8A3 3 0 1 1 12 2ZM12 8V16A5.5 5.5 0 1 0 23 16V13L19 16M2 11H11M5 15H8");
stroke!(SHIELD, "M12 2C15 4 18 5 21 5V11Q21 18 12 22Q3 18 3 11V5Q8 4 12 2ZM8.5 12L11 14.5 16 9.5");
stroke!(BOOK, "M12 6C9 4 5 3.5 2 4.5V19C5 18 9 18.5 12 20C15 18.5 19 18 22 19V4.5C19 3.5 15 4 12 6ZM12 6V20");
stroke!(FILE, "M5 4Q5 2 7 2H14L20 8V20Q20 22 18 22H7Q5 22 5 20ZM14 2V8H20M9 13H16M9 17H14");
stroke!(
    SLIDERS,
    "M3 5H8M12 5H21M3 12H14M18 12H21M3 19H6M10 19H21M12 5A2 2 0 1 1 8 5A2 2 0 1 1 12 5M18 12A2 2 0 1 1 14 12A2 2 0 1 1 18 12M10 19A2 2 0 1 1 6 19A2 2 0 1 1 10 19"
);
stroke!(SQUARE_TERMINAL, "M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM6 9L9 12 6 15M12 15H17");
stroke!(PUZZLE, "M3 4H9C8 0 16 0 15 4H20V9C24 8 24 16 20 15V20H15C16 16 8 16 9 20H3V15C7 16 7 8 3 9Z");
stroke!(
    PALETTE,
    "M12 2A10 10 0 1 0 12 22H13C14 22 15 21 14 19S14 15 17 15H19C21 15 22 13 22 11Q21 3 12 2ZM7 9H7.2M12 6H12.2M17 9H17.2M6 14H6.2"
);
stroke!(HISTORY, "M3 5V10H8M3 10A9.2 9.2 0 1 1 4 17M12 7V12L16 14");
stroke!(
    SUN,
    "M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12M12 2V4M12 20V22M2 12H4M20 12H22M5 5L6 6M18 18L19 19M5 19L6 18M18 6L19 5"
);
stroke!(MOON, "M20.5 14A9 9 0 0 1 10 3.5A9 9 0 1 0 20.5 14Z");
stroke!(FOLDER, "M2 6Q2 4 4 4H9L12 7H20Q22 7 22 9V18Q22 20 20 20H4Q2 20 2 18ZM2 10H22");
stroke!(GLOBE, "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12ZM2 12H22M12 2C6 7 6 17 12 22C18 17 18 7 12 2Z");
stroke!(SEARCH, "M17 10.5A6.5 6.5 0 1 1 4 10.5A6.5 6.5 0 1 1 17 10.5M15.5 15.5L21 21");
stroke!(REFRESH, "M21 5V10H16M3 19V14H8M4 9A9 9 0 0 1 21 10M20 15A9 9 0 0 1 3 14");
stroke!(TRASH, "M3 6H21M9 6V3H15V6M5 6L6 20Q6 21 8 21H16Q18 21 18 20L19 6M10 10V17M14 10V17");
stroke!(UNDO, "M9 5L3 11 9 17M4 11H15Q21 11 21 17V19");
stroke!(CHECK, "M4 12L9 17 20 6");
stroke!(
    LINK,
    "M10 13.5A4.5 4.5 0 0 0 17 14L21 10A5 5 0 0 0 14 3L12 5M14 10.5A4.5 4.5 0 0 0 7 10L3 14A5 5 0 0 0 10 21L12 19"
);
stroke!(FILTER, "M3 6H21M6 12H18M9 18H15");
stroke!(SIDEBAR, "M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM9 4V20");
stroke!(
    PATHS,
    "M6 3H18Q19 3 19 4V8Q19 9 18 9H6Q5 9 5 8V4Q5 3 6 3ZM12 9V13M5 17V13H19V17M2 17H8V21H2ZM16 17H22V21H16Z"
);
stroke!(ARROW, "M5 12H19M13 6L19 12 13 18");
stroke!(CHEV, "M9 5L16 12 9 19");
stroke!(DOWN, "M5 9L12 16 19 9");
stroke!(UP, "M5 15L12 8 19 15");
stroke!(COPY, "M9 9H19Q21 9 21 11V19Q21 21 19 21H11Q9 21 9 19V9ZM15 5V4Q15 3 13 3H5Q3 3 3 5V13Q3 15 5 15H6");
stroke!(CLOSE, "M6 6L18 18M18 6L6 18");
stroke!(INFO, "M22 12A10 10 0 1 1 2 12A10 10 0 1 1 22 12M12 11V17M12 7H12.1");
stroke!(
    LOCK,
    "M5 10H19Q20 10 20 12V19Q20 21 18 21H6Q4 21 4 19V12Q4 10 5 10ZM7 10V7A5 5 0 1 1 17 7V10M12 14V17"
);
stroke!(WARN, "M10.5 4Q12 1 13.5 4L22 19Q23 21 20 21H4Q1 21 2 19ZM12 9V13M12 17H12.1");
pub static BRAND: Icon = Icon {
    name: "loadout-mark",
    view: 32.,
    body: r##"<path d="M2 21L16 14L30 21L16 28Z" fill="#6F61E9"/><path d="M2 15L16 8L30 15L16 22Z" fill="#9A8AFF"/><path d="M2 9L16 2L30 9L16 16Z" fill="#C5BCFF"/><path d="M2 9L16 16L16 19L2 12Z" fill="#7967F2"/><path d="M16 16L30 9L30 12L16 19Z" fill="#9B8BFF"/><path d="M16 5L17 8L21 9L17 10L16 13L15 10L11 9L15 8Z" fill="#6A57E0"/>"##,
};
stroke!(BACK, "M19 12H5M11 5L4 12L11 19");
