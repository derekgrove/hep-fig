//! The blocks of the sidebar: legends, keys of styles, and notes.

use crate::plots::{UnifiedLegend, UnifiedLegendEntry};
use crate::render::pad::PadRect;
use crate::render::Canvas;
use crate::scene::layout::Lettering;
use crate::scene::spec::SidebarBlock;

use super::text::rounded_box;

/// Space between two blocks, and between the text of a block and its edges.
const GAP: f64 = 12.0;
const PADDING: (f64, f64) = (11.0, 9.0);

/// Draw `blocks` below each other in `rect`. `legends` holds the entries of each panel's layers.
pub(super) fn draw_sidebar(
    c: &mut Canvas,
    blocks: &[SidebarBlock],
    rect: PadRect,
    letters: Lettering,
    legends: &[Vec<UnifiedLegendEntry>],
) {
    let mut free = rect;
    for block in blocks {
        let height = draw_legend(c, block, free, letters, legends);
        if let Some(height) = height.or_else(|| draw_note(c, block, free, letters)) {
            free.y += height + GAP;
        }
    }
}

/// Draw a legend as wide as the sidebar, with smaller text if needed. Returns its height, if it is one and has
/// something to show.
fn draw_legend(
    c: &mut Canvas,
    block: &SidebarBlock,
    free: PadRect,
    letters: Lettering,
    legends: &[Vec<UnifiedLegendEntry>],
) -> Option<f64> {
    let (entries, default_size) = match block {
        SidebarBlock::Legend { panel, entries, .. } => {
            (entries.as_ref().or(legends.get(*panel)), 0.025)
        }
        SidebarBlock::StyleKey { entries, .. } => (Some(entries), 0.024),
        SidebarBlock::Note { .. } => (None, 0.0),
    };
    let (SidebarBlock::Legend {
        title,
        ncol,
        frame,
        bg,
        alpha,
        border,
        size,
        ..
    }
    | SidebarBlock::StyleKey {
        title,
        ncol,
        frame,
        bg,
        alpha,
        border,
        size,
        ..
    }) = block
    else {
        return None;
    };
    let entries = entries.cloned().unwrap_or_default();
    if entries.is_empty() && title.is_none() {
        return None;
    }
    let mut legend = UnifiedLegend::new(entries)
        .ncol(*ncol)
        .font_size(size.unwrap_or(default_size))
        .font(letters.font)
        .frame(false)
        .bg_alpha(0.0)
        .swatch_w(26.0)
        .swatch_h(12.0)
        .swatch_gap(8.0)
        .pad_x(PADDING.0)
        .pad_y(PADDING.1);
    legend.title = title.clone();
    let (mut w, mut h) = legend.measure(letters.pad);
    if w > free.w && w > 1.0 {
        let scale = ((free.w - 4.0) / w).clamp(0.62, 1.0);
        legend.font_size = (legend.font_size * scale).max(0.016);
        (w, h) = legend.measure(letters.pad);
    }
    let rect = PadRect {
        w: free.w.max(w),
        h,
        ..free
    };
    let ground = (*alpha > 0.0).then_some((*bg, *alpha));
    rounded_box(c, rect, 5.0, ground, frame.then_some(*border));
    legend.draw_at(c, letters.pad, free.x, free.y);
    Some(h)
}

/// Draw a note with its lines wrapped to the width of the sidebar. Returns its height, if it is one.
fn draw_note(
    c: &mut Canvas,
    block: &SidebarBlock,
    free: PadRect,
    letters: Lettering,
) -> Option<f64> {
    let SidebarBlock::Note {
        text,
        title,
        bg,
        alpha,
        border,
        rx,
        size,
        color,
    } = block
    else {
        return None;
    };
    let em = size * letters.pad.height;
    let lines: Vec<(String, f64)> =
        wrapped(text, (free.w - 2.0 * PADDING.0).max(60.0), *size, letters)
            .into_iter()
            .map(|line| {
                let height = if line.is_empty() {
                    (em * 0.55).max(7.0)
                } else {
                    letters.measure(&line, *size).height().max(em * 1.05)
                };
                (line, height)
            })
            .collect();
    let gap = (em * 0.30).max(4.0);
    let title_size = size * 1.08;
    let title_height =
        |letters: Lettering, title: &str| letters.measure(title, title_size).height().max(15.0);
    let height = 2.0 * PADDING.1
        + (title.as_ref()).map_or(0.0, |title| title_height(letters, title) + 6.0)
        + (lines.iter().map(|line| line.1).sum::<f64>() + gap * (lines.len() - 1) as f64);
    let rect = PadRect { h: height, ..free };
    rounded_box(c, rect, *rx, Some((*bg, *alpha)), *border);

    let (x, mut y) = (free.x + PADDING.0, free.y + PADDING.1);
    if let Some(title) = title {
        let bold = Lettering {
            font: if letters.font == 42 { 62 } else { letters.font },
            ..letters
        };
        let height = title_height(bold, title);
        let label = bold.label(title, x, y + 0.5 * height, title_size, 12);
        label.color(*color).draw(c, &letters.pad);
        y += height + 6.0;
    }
    for (line, height) in &lines {
        let label = letters.label(line, x, y + 0.5 * height, *size, 12);
        label.color(*color).draw(c, &letters.pad);
        y += height + gap;
    }
    Some(height)
}

/// Break `text` at spaces into lines at most `width` pixels wide, unless a single word is wider.
fn wrapped(text: &str, width: f64, size: f64, letters: Lettering) -> Vec<String> {
    let fits = |line: &str| letters.measure(line, size).width <= width;
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        if fits(paragraph) {
            lines.push(paragraph.to_string());
            continue;
        }
        let mut words = paragraph.split_whitespace();
        let mut line = words.next().unwrap_or_default().to_string();
        for word in words {
            let longer = format!("{line} {word}");
            if fits(&longer) {
                line = longer;
            } else {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            }
        }
        lines.push(line);
    }
    lines
}
