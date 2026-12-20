//! Original pixel art for the inventory. Keep the low-resolution originals
//! cached and let Rune scale them to the window's current display density.
use super::*;
use rune::{ImageFilter, Pixels};
use std::sync::LazyLock;

pub fn set_window_icon() {
    // Let macOS choose from the bundle's size-specific artwork when available.
    #[cfg(target_os = "macos")]
    if std::env::current_exe().is_ok_and(|path| path.ends_with("Contents/MacOS/loadout")) {
        return;
    }
    if let Err(error) = rune::set_app_icon(&include_bytes!("../../assets/icon.png")[..]) {
        eprintln!("Could not set the Loadout icon. {error}");
    }
}

fn png(bytes: &[u8]) -> Pixels {
    let image = rune::image::png_rgba8(bytes).expect("invalid embedded Loadout artwork");
    Pixels::from_rgba(image.width(), image.height(), image.into_raw())
}

pub fn wordmark(t: Theme, compact: bool) -> El {
    static MARK: LazyLock<Pixels> = LazyLock::new(|| png(include_bytes!("../../assets/wordmark.png")));
    static SMALL: LazyLock<Pixels> = LazyLock::new(|| png(include_bytes!("../../assets/wordmark-small.png")));
    let mark = if compact { &*SMALL } else { &*MARK };
    let (w, h) = mark.size();
    el().size((2 * w) as f32, (2 * h) as f32)
        .role("img")
        .label(APP_NAME)
        .pixels(mark)
        .pixels_tint(t.text)
        .image_filter(ImageFilter::Nearest)
}

// Left to right in gear.png. These are visual mnemonics only. Permissions,
// providers, and availability always come from the scanned definition.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gear {
    Pack,
    Shield,
    Scroll,
    Book,
    Crystal,
    Sword,
    Map,
    Quill,
    Elixir,
    Tonic,
    Lens,
    Wand,
    Helm,
    Key,
    Flame,
    Hammer,
    Chest,
    Bow,
    Boots,
    Crown,
    Gem,
}

const SIZE: usize = 16;
const COUNT: usize = Gear::Gem as usize + 1;
static SPRITES: LazyLock<[Pixels; COUNT]> = LazyLock::new(|| {
    let sheet = rune::image::png_rgba8(include_bytes!("../../assets/gear.png"))
        .expect("invalid Loadout sprite sheet");
    assert_eq!(sheet.dimensions(), ((COUNT * SIZE) as u32, SIZE as u32));
    let (rows, _) = sheet.as_raw().as_chunks::<{ 4 * SIZE * COUNT }>();
    std::array::from_fn(|index| {
        let start = 4 * SIZE * index;
        let mut bytes = Vec::with_capacity(SIZE * SIZE * 4);
        for row in rows {
            bytes.extend_from_slice(&row[start..start + SIZE * 4]);
        }
        Pixels::from_rgba(SIZE as u32, SIZE as u32, bytes)
    })
});

impl Gear {
    pub fn draw(self, side: f32) -> El {
        el().size(side, side).pixels(&SPRITES[self as usize]).image_filter(ImageFilter::Nearest).a11y_hidden()
    }

    pub fn category(kind: Kind) -> Self {
        match kind {
            Kind::Skill => Self::Sword,
            Kind::Setting => Self::Hammer,
            Kind::Instruction => Self::Scroll,
            Kind::Rule => Self::Shield,
            Kind::Agent => Self::Helm,
            Kind::Command => Self::Wand,
            Kind::Hook => Self::Bow,
            Kind::Server => Self::Crystal,
            Kind::Plugin => Self::Chest,
            Kind::Style => Self::Quill,
            Kind::Config => Self::Book,
        }
    }

    pub fn skill(name: &str) -> Self {
        for word in name.split(['-', '_', '.', ':', ' ']) {
            let item = match word {
                "api" | "contracts" | "plan" | "spec" => Self::Scroll,
                "review" | "search" | "inspect" | "research" | "visual" => Self::Lens,
                "audit" | "security" | "guardrails" | "permission" => Self::Shield,
                "auth" | "login" | "access" => Self::Key,
                "changelog" | "docs" | "learn" | "read" => Self::Book,
                "context" | "map" | "explore" | "navigate" => Self::Map,
                "deploy" | "run" | "execute" | "ship" => Self::Sword,
                "database" | "data" | "sql" | "migrate" => Self::Crystal,
                "edit" | "notes" | "write" | "writing" | "summary" => Self::Quill,
                "test" | "tests" | "qa" | "verify" => Self::Elixir,
                "fix" | "triage" | "debug" | "repair" => Self::Tonic,
                "design" | "generate" | "brainstorm" | "create" => Self::Wand,
                "cache" | "save" | "install" | "package" => Self::Chest,
                "speed" | "fast" | "performance" | "optimize" => Self::Boots,
                "build" | "refactor" | "develop" => Self::Hammer,
                "agent" | "agents" => Self::Helm,
                _ => continue,
            };
            return item;
        }
        // Give unfamiliar names a stable icon independent of sort order or path.
        use Gear::*;
        const ITEMS: [Gear; 12] = [Crown, Gem, Wand, Bow, Boots, Flame, Helm, Book, Elixir, Sword, Key, Map];
        let index = name.bytes().fold(0u32, |n, b| n.wrapping_mul(31).wrapping_add(u32::from(b)));
        ITEMS[index as usize % ITEMS.len()]
    }

    pub fn for_item(item: &Item) -> Self {
        if item.kind == Kind::Skill { Self::skill(&item.name) } else { Self::category(item.kind) }
    }
}

pub fn slot(item: &Item, t: Theme, selected: bool, compact: bool) -> El {
    let side = if compact { 36. } else { 42. };
    el().size(side, side)
        .radius(6.)
        .border(1., if selected { t.accent } else { t.border })
        .fill(if selected { t.slot_active } else { t.slot })
        .center()
        .child(Gear::for_item(item).draw(if compact { 24. } else { 32. }))
        .a11y_hidden()
}

pub fn scene(item: &Item, t: Theme, width: f32, compact: bool) -> El {
    static DAY: LazyLock<Pixels> = LazyLock::new(|| png(include_bytes!("../../assets/day.png")));
    static NIGHT: LazyLock<Pixels> = LazyLock::new(|| png(include_bytes!("../../assets/night.png")));
    let height = if compact { 48. } else { (width * 56. / 248.).round() };
    let side = if compact {
        32.
    } else if height >= 108. {
        64.
    } else if height >= 83. {
        48.
    } else {
        40.
    };
    el().key("equipment")
        .w_full()
        .h(height)
        .pixels_fit(if t.dark { &NIGHT } else { &DAY }, rune::SurfaceFit::Fill)
        .image_filter(ImageFilter::Nearest)
        .center()
        .child(Gear::for_item(item).draw(side))
        .a11y_hidden()
}
