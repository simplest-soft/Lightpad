//! Selecting and copying the text of the Markdown preview.

use super::{PItem, PreviewState};
use crate::app::{App, Focus};
use crate::platform;
use crate::ui::gfx::{self, RectF};
use std::ops::Range;

impl PreviewState {
    /// The selected characters of `text`.
    pub fn selected_range(&self) -> Range<usize> {
        let (a, b) = self.selection;
        a.min(b)..a.max(b)
    }

    pub fn selected_text(&self) -> String {
        let r = self.selected_range();
        self.text.chars().skip(r.start).take(r.len()).collect()
    }

    /// The character of `text` nearest to a point of the laid-out preview (pane coordinates,
    /// scrolled). Lines win over columns, so a point beside a paragraph lands on its line.
    pub fn pos_at(&self, x: f32, y: f32) -> usize {
        let mut best: Option<(f32, usize)> = None;
        for &(start, chars, i) in &self.text_items {
            let Some(PItem::Text { x: ix, y: iy, layout, .. }) = self.items.get(i) else { continue };
            let m = gfx::layout_metrics(layout);
            let dy = distance(y, *iy, iy + m.height);
            let dx = distance(x, ix + m.left, ix + m.left + m.width);
            let score = dy * 10_000.0 + dx;
            if best.is_some_and(|(s, _)| s <= score) {
                continue;
            }
            let (unit, _) = gfx::hit_point(layout, x - ix, y - iy);
            let item_text = self.text.chars().skip(start).take(chars);
            best = Some((score, start + chars_before_unit(item_text, unit)));
        }
        best.map_or(0, |(_, pos)| pos)
    }

    /// The (first character, characters) of text item `item` (an index in `items`).
    fn text_of_item(&self, item: usize) -> Option<(usize, usize)> {
        let k = self.text_items.partition_point(|&(_, _, i)| i < item);
        self.text_items.get(k).filter(|t| t.2 == item).map(|&(start, chars, _)| (start, chars))
    }

    /// The selection's rectangles in item `item` (relative to the item), if it has any.
    pub fn selection_rects(&self, item: usize) -> Vec<RectF> {
        let sel = self.selected_range();
        let Some((start, chars)) = self.text_of_item(item).filter(|_| !sel.is_empty()) else { return Vec::new() };
        let (lo, hi) = (sel.start.max(start), sel.end.min(start + chars));
        let Some(PItem::Text { layout, .. }) = self.items.get(item).filter(|_| lo < hi) else { return Vec::new() };
        let units = |n: usize| self.text.chars().skip(start).take(n).map(char::len_utf16).sum::<usize>() as u32;
        let (a, b) = (units(lo - start), units(hi - start));
        gfx::range_rects(layout, a, b - a)
    }
}

/// How far `v` is outside `lo..hi` (0 inside).
fn distance(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo - v
    } else if v > hi {
        v - hi
    } else {
        0.0
    }
}

/// The number of characters before UTF-16 unit `unit`.
fn chars_before_unit(text: impl Iterator<Item = char>, unit: u32) -> usize {
    let mut units = 0;
    text.take_while(|c| {
        units += c.len_utf16() as u32;
        units <= unit
    })
    .count()
}

impl App {
    /// A press in the preview text: places (or, with Shift, extends) the selection and starts
    /// dragging it. A double click selects a word, a triple click a block.
    pub fn press_preview(&mut self, x: f32, y: f32, count: u32, shift: bool) {
        let Some(pane) = self.geom.preview else { return };
        let pos = self.preview.pos_at(x - pane.l, y - pane.t + self.preview.scroll);
        self.focus = Focus::Preview;
        self.preview.focus_link = None;
        self.preview.selection = match count {
            2 => self.preview_word_at(pos),
            3 => self.preview_block_at(pos),
            _ if shift => (self.preview.selection.0, pos),
            _ => (pos, pos),
        };
        self.preview.dragging = true;
        self.capture();
        self.invalidate();
    }

    /// Extends the dragged selection to the pointer, scrolling when it leaves the pane.
    pub fn drag_preview_selection(&mut self, x: f32, y: f32) {
        let Some(pane) = self.geom.preview else { return };
        if y < pane.t || y > pane.b {
            let step = if y < pane.t { y - pane.t } else { y - pane.b };
            let max = (self.preview.height - pane.h()).max(0.0);
            self.preview.scroll = (self.preview.scroll + step).clamp(0.0, max);
        }
        let y = y.clamp(pane.t, pane.b);
        self.preview.selection.1 = self.preview.pos_at(x - pane.l, y - pane.t + self.preview.scroll);
        self.invalidate();
    }

    /// The word (letters, digits and `_`) around character `pos`.
    fn preview_word_at(&self, pos: usize) -> (usize, usize) {
        let chars: Vec<char> = self.preview.text.chars().collect();
        let word = |c: &char| c.is_alphanumeric() || *c == '_';
        let start = pos - chars[..pos.min(chars.len())].iter().rev().take_while(|c| word(c)).count();
        let end = pos + chars.get(pos..).unwrap_or_default().iter().take_while(|c| word(c)).count();
        (start, end)
    }

    /// The text item (paragraph, heading, cell, code block) holding character `pos`.
    fn preview_block_at(&self, pos: usize) -> (usize, usize) {
        let items = &self.preview.text_items;
        let k = items.partition_point(|&(start, _, _)| start <= pos).saturating_sub(1);
        items.get(k).map_or((pos, pos), |&(start, chars, _)| (start, start + chars))
    }

    /// Copies the preview's selection, with Windows line breaks.
    pub fn copy_preview_selection(&mut self) {
        let text = self.preview.selected_text();
        if text.is_empty() {
            return;
        }
        if !platform::clipboard_set(self.hwnd, &text.replace('\n', "\r\n")) {
            self.set_status(platform::CLIPBOARD_BUSY);
        }
    }

    pub fn select_all_preview(&mut self) {
        self.preview.selection = (0, self.preview.text.chars().count());
        self.invalidate();
    }
}
