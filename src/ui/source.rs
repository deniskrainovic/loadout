//! Keep the inspector responsive for multi-megabyte instructions. Index once
//! per selected source and only shape text inside the scroll viewport.
use super::*;
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Ink {
    Body,
    Heading,
    Metadata,
    Divider,
}

#[derive(Debug)]
struct Chunk {
    span: Range<usize>,
    ink: Ink,
}

#[derive(Default)]
pub(super) struct Cache {
    text: Arc<str>,
    chunks: Arc<[Chunk]>,
}

impl Cache {
    fn index(&mut self, text: &Arc<str>) -> Arc<[Chunk]> {
        if !Arc::ptr_eq(text, &self.text) {
            self.chunks = split(text).into();
            self.text = Arc::clone(text);
        }
        Arc::clone(&self.chunks)
    }
}

fn split(text: &str) -> Vec<Chunk> {
    let mut chunks: Vec<Chunk> = vec![];
    let mut start = 0;
    let mut yaml = false;
    let mut lines = 0;
    for line in text.split_inclusive('\n') {
        let ink = if line.trim() == "---" && (start == 0 || yaml) {
            yaml = !yaml;
            Ink::Divider
        } else if yaml {
            Ink::Metadata
        } else if line.starts_with('#') || line.starts_with('[') {
            Ink::Heading
        } else {
            Ink::Body
        };
        let end = start + line.len();
        if let Some(last) = chunks.last_mut()
            && last.ink == ink
            && end - last.span.start <= 640
            && lines < 8
        {
            last.span.end = end;
            lines += 1;
        } else {
            // A minified JSON file can have one extremely long line.
            while start < end {
                let next = text.floor_char_boundary((start + 640).min(end));
                chunks.push(Chunk { span: start..next, ink });
                start = next;
            }
            lines = 1;
        }
        start = end;
    }
    chunks
}

pub(super) fn pane(s: &State, t: Theme, index: usize, pad: f32) -> El {
    let item = s.inspected(index);
    let title = item
        .property()
        .unwrap_or_else(|| item.source.file_name().unwrap_or_default().to_string_lossy().to_string());
    let mut content = col().w_full().grow(1.).min_h(0.).px(pad).py(16.).gap(11.).child(
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(glyph(&FILE, 17., t.muted))
            .child(label(&title, 13., 550., t.text).truncate().grow(1.).help_when_truncated(title))
            .child(tool(t, "copy-source", "Copy displayed text", &COPY).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    let value = s.inspected(index).preview.clone();
                    s.copy(&value, "Source", tx);
                },
            )),
    );
    if item.property().is_some() || item.facts.iter().any(|(name, _)| name == "Preview") {
        content = content
            .child(label("Parsed value · sensitive fields masked", 11.5, 450., t.muted).wrap().w_full());
    }
    let scroll = col()
        .key("details")
        .grow(1.)
        .min_h(0.)
        .w_full()
        .scroll(SCROLL)
        .radius(9.)
        .border(1., t.line)
        .fill(t.inset);
    let mut code = col().key("code").w_full().px(13.).py(14.);
    if item.preview.is_empty() {
        code = code.child(label("No source text", 12.5, 450., t.muted));
    } else {
        let chunks = s.source_cache.borrow_mut().index(&item.preview);
        let source = item.preview.clone();
        let key = move |n| format!("source-{index}-{n}");
        code = code
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                chunks.len(),
                72.,
                move |_: &State, n| key(n).into(),
                move |_: &State, n| {
                    let chunk = &chunks[n];
                    let line = &source[chunk.span.clone()];
                    let line = line.strip_suffix('\n').unwrap_or(line);
                    let line = line.strip_suffix('\r').unwrap_or(line);
                    let color = match chunk.ink {
                        Ink::Body => t.sub,
                        Ink::Divider => t.muted,
                        Ink::Heading => t.accent,
                        Ink::Metadata => t.blue,
                    };
                    mono(if line.is_empty() { " " } else { line }, 12., color)
                        .key(key(n))
                        .min_h(18.)
                        .w_full()
                        .wrap()
                        .selectable(true)
                },
            )
            .virtual_overscan(0.7, 0.2);
    }
    content.child(scroll.child(code))
}

#[cfg(test)]
mod tests {
    #[test]
    fn source_chunks_preserve_unicode_long_lines_and_all_line_breaks() {
        let text =
            format!("---\r\nname: paste\n---\n\n# Title\n{}\n{}", "😺".repeat(12_000), "\n".repeat(3_000));
        let chunks = super::split(&text);
        assert!(chunks.iter().all(|c| c.span.len() <= 640));
        assert_eq!(chunks.into_iter().map(|c| &text[c.span]).collect::<String>(), text);
    }
}
