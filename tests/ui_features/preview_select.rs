//! Selecting and copying text in the Markdown preview.

use super::*;
use lightpad::app::{App, Focus};

const DOC: &str = "# Title\n\nalpha beta gamma\n\n```\nlet x = 1;\n```\n\nlast words\n";

/// A window point on character `pos` of the preview text (on its leading edge).
fn point_at(a: &App, pos: usize) -> (f32, f32) {
    let p = a.geom.preview.unwrap();
    let &(start, _, i) = a.preview.text_items.iter().rev().find(|t| t.0 <= pos).unwrap();
    let lightpad::app::preview::PItem::Text { x, y, layout, .. } = &a.preview.items[i] else { panic!("item {i} is not text") };
    let units: u32 = a.preview.text.chars().skip(start).take(pos - start).map(|c| c.len_utf16() as u32).sum();
    let (cx, cy, h) = lightpad::ui::gfx::hit_position(layout, units, false);
    (p.l + x + cx + 0.5, p.t + y + cy + h / 2.0 - a.preview.scroll)
}

fn find(a: &App, s: &str) -> usize {
    let byte = a.preview.text.find(s).unwrap();
    a.preview.text[..byte].chars().count()
}

fn open(t: &TestApp) {
    t.set_text(DOC);
    set_lang(t, Lang::Markdown);
    t.key("Ctrl+Shift+M");
    t.render();
}

#[test]
fn dragging_selects_preview_text_and_copy_takes_it() {
    let t = TestApp::new();
    let saved = lightpad::platform::clipboard_get(t.hwnd);
    open(&t);
    t.with(|a| {
        let (from, to) = (find(a, "beta"), find(a, "beta") + 4);
        let (x0, y0) = point_at(a, from);
        let (x1, y1) = point_at(a, to);
        a.on_mouse_down(Button::Left, x0, y0, false, false, false);
        assert_eq!(a.focus, Focus::Preview);
        a.on_mouse_move(x1, y1);
        assert_eq!(a.cursor_for(x1, y1), windows::Win32::UI::WindowsAndMessaging::IDC_IBEAM);
        a.on_mouse_up(Button::Left, x1, y1);
        assert!(!a.preview.dragging);
        assert_eq!(a.preview.selected_text(), "beta");
    });
    t.key("Ctrl+C");
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("beta"));
    // The editor's text was not touched by the copy.
    assert_eq!(t.text(), DOC);
    // Shift+click extends the selection; it spans blocks with Windows line breaks.
    t.with(|a| {
        let (x, y) = point_at(a, find(a, "let"));
        a.on_mouse_down(Button::Left, x, y, false, true, false);
        a.on_mouse_up(Button::Left, x, y);
        assert_eq!(a.preview.selected_text(), "beta gamma\n");
    });
    t.exec(Command::Copy);
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("beta gamma\r\n"));
    if let Some(s) = saved {
        lightpad::platform::clipboard_set(t.hwnd, &s);
    }
}

#[test]
fn preview_double_and_triple_click_select_all_and_menu() {
    let t = TestApp::new();
    open(&t);
    t.with(|a| {
        let (x, y) = point_at(a, find(a, "gamma") + 2);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
        assert_eq!(a.preview.selected_text(), "");
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
        assert_eq!(a.preview.selected_text(), "gamma");
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
        assert_eq!(a.preview.selected_text(), "alpha beta gamma");
        // Inside the code block (its text item comes after the inserted background).
        let (x, y) = point_at(a, find(a, "x = 1"));
        a.mouse.last_click = None;
        for _ in 0..3 {
            a.on_mouse_down(Button::Left, x, y, false, false, false);
            a.on_mouse_up(Button::Left, x, y);
        }
        assert_eq!(a.preview.selected_text(), "let x = 1;");
    });
    // The selection is painted under the text.
    let fill = t.with(|a| a.look.pal.selection);
    let (sx, sy) = t.with(|a| {
        let (x, y) = point_at(a, find(a, "x = 1"));
        (x - 0.5, y)
    });
    let painted = (0..6).any(|k| t.pixel(sx + k as f32, sy - 4.0) == Some(fill));
    assert!(painted, "no selection colour under the selected code");
    // Select All from the preview's context menu takes the whole preview, not the editor.
    testkit::expect(Prompt::Popup("Select All".into()));
    t.with(|a| {
        let p = a.geom.preview.unwrap();
        a.on_mouse_down(Button::Right, p.l + 30.0, p.b - 5.0, false, false, false);
        assert_eq!(a.preview.selected_range(), 0..a.preview.text.chars().count());
        assert!(!a.doc().editor.has_selection());
    });
    // Ctrl+A too, after placing the caret in the preview.
    t.with(|a| a.preview.selection = (0, 0));
    t.key("Ctrl+A");
    t.with(|a| assert_eq!(a.preview.selected_text(), a.preview.text));
    // Re-laying out the same text (a resize) keeps the selection; an edit clears it.
    t.with(|a| {
        a.preview.invalidate();
        a.render();
        assert!(!a.preview.selected_range().is_empty());
        a.focus = Focus::Editor;
    });
    t.type_text("x");
    t.render();
    t.with(|a| assert!(a.preview.selected_range().is_empty()));
}

#[test]
fn dragging_past_the_pane_scrolls_the_preview() {
    let t = TestApp::new();
    let long: String = (0..80).map(|i| format!("paragraph {i}\n\n")).collect();
    t.set_text(&long);
    set_lang(&t, Lang::Markdown);
    t.key("Ctrl+Shift+M");
    t.render();
    t.with(|a| {
        a.preview.scroll = 200.0;
        a.render();
        let p = a.geom.preview.unwrap();
        a.on_mouse_down(Button::Left, p.l + 30.0, p.t + 40.0, false, false, false);
        // Below the pane: scrolls down and selects to the bottom edge.
        a.on_mouse_move(p.l + 30.0, p.b + 30.0);
        assert!(a.preview.scroll > 200.0);
        let below = a.preview.selected_range();
        assert!(below.len() > 10, "{below:?}");
        // Above the pane: scrolls back up.
        let s = a.preview.scroll;
        a.on_mouse_move(p.l + 30.0, p.t - 30.0);
        assert!(a.preview.scroll < s);
        // Far beside the last line: the end of the preview.
        a.on_mouse_up(Button::Left, p.l + 30.0, p.t - 30.0);
        a.preview.scroll = a.preview.height;
        a.render();
        let p = a.geom.preview.unwrap();
        a.on_mouse_down(Button::Left, p.r - 2.0, p.b - 2.0, false, false, false);
        a.on_mouse_up(Button::Left, p.r - 2.0, p.b - 2.0);
        let n = a.preview.text.chars().count();
        assert!(a.preview.selection.0 >= n - 1, "{} of {n}", a.preview.selection.0);
    });
}

/// The window point at the middle of link rectangle `i`.
fn link_point(a: &App, i: usize) -> (f32, f32) {
    let p = a.geom.preview.unwrap();
    let r = a.preview.links[i].0;
    (p.l + (r.l + r.r) / 2.0, p.t + (r.t + r.b) / 2.0 - a.preview.scroll)
}

#[test]
fn link_clicks_offer_a_menu_and_ctrl_click_opens() {
    let t = TestApp::new();
    let saved = lightpad::platform::clipboard_get(t.hwnd);
    t.set_text("[web](https://example.com/a) [file](notes.md) [here](#top)\n");
    set_lang(&t, Lang::Markdown);
    t.key("Ctrl+Shift+M");
    t.render();
    // Ctrl+click opens without asking.
    t.with(|a| {
        let (x, y) = link_point(a, 0);
        a.on_mouse_down(Button::Left, x, y, true, false, false);
        a.on_mouse_up(Button::Left, x, y);
    });
    assert_eq!(testkit::opened(), vec!["https://example.com/a"]);
    // A plain click shows the menu; dismissing it opens nothing.
    testkit::expect(Prompt::Popup(String::new()));
    t.with(|a| {
        a.mouse.last_click = None;
        let (x, y) = link_point(a, 0);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
        assert_eq!(a.focus, Focus::Preview);
        assert_eq!(a.preview.focus_link, Some(0));
    });
    assert_eq!(testkit::opened().len(), 1);
    // Copy Link Address, from a right-click.
    testkit::expect(Prompt::Popup("Copy Link Address".into()));
    t.with(|a| {
        let (x, y) = link_point(a, 0);
        a.on_mouse_down(Button::Right, x, y, false, false, false);
    });
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("https://example.com/a"));
    // A link to a file offers only Open File.
    testkit::expect(Prompt::Popup("Open File".into()));
    t.with(|a| {
        let (x, y) = link_point(a, 1);
        a.on_mouse_down(Button::Right, x, y, false, false, false);
    });
    // A link within the document has no menu: a click does what it always did, and a
    // right-click shows the preview's own menu.
    t.with(|a| {
        a.mouse.last_click = None;
        let (x, y) = link_point(a, 2);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
    });
    testkit::expect(Prompt::Popup("Select All".into()));
    t.with(|a| {
        let (x, y) = link_point(a, 2);
        a.on_mouse_down(Button::Right, x, y, false, false, false);
        assert_eq!(a.preview.selected_text(), a.preview.text);
        a.preview.selection = (0, 0);
    });
    assert_eq!(testkit::opened().len(), 1);
    // From the keyboard: the Menu key on a focused link, then in the preview without one.
    t.with(|a| a.preview_focus_link(0));
    testkit::expect(Prompt::Popup("Open in Browser".into()));
    t.key("Shift+F10");
    assert_eq!(testkit::opened().len(), 2);
    t.with(|a| a.preview.focus_link = None);
    testkit::expect(Prompt::Popup("Select All".into()));
    t.key("Shift+F10");
    t.with(|a| assert_eq!(a.preview.selected_text(), a.preview.text));
    if let Some(s) = saved {
        lightpad::platform::clipboard_set(t.hwnd, &s);
    }
}

#[test]
fn anchor_links_scroll_to_their_heading() {
    let t = TestApp::new();
    let filler = "filler paragraph\n\n".repeat(60);
    let doc = format!(
        "[jump](#second-part) [again](#Usage-1) [cafe](#caf%C3%A9) [none](#missing)\n\n## Usage\n\n{filler}## Second Part\n\n{filler}## Usage\n\n{filler}### Café\n\n{filler}"
    );
    t.set_text(&doc);
    set_lang(&t, Lang::Markdown);
    t.key("Ctrl+Shift+M");
    t.render();
    let line_of = |h: &str| doc.lines().position(|l| l == h).unwrap();
    for (link, heading) in [(0, "## Second Part"), (1, "## Usage"), (2, "### Café")] {
        t.with(|a| {
            a.preview.scroll = 0.0;
            a.doc_mut().view.scroll_line = 0.0;
            a.mouse.last_click = None;
            let (x, y) = link_point(a, link);
            a.on_mouse_down(Button::Left, x, y, false, false, false);
            a.on_mouse_up(Button::Left, x, y);
        });
        t.render();
        t.with(|a| {
            // The last "## Usage" is the second one: usage-1.
            let want = if link == 1 { doc.lines().enumerate().filter(|(_, l)| *l == heading).nth(1).unwrap().0 } else { line_of(heading) };
            assert_eq!(a.doc().view.scroll_line, want as f64, "{heading}");
            let &(_, y, _) = a.preview.headings.iter().find(|h| h.2 == want).unwrap();
            assert!((a.preview.scroll - (y - 10.0)).abs() < 1.0, "{heading}: scroll {} for y {y}", a.preview.scroll);
        });
    }
    // An anchor with no heading says so and leaves the view alone.
    t.with(|a| {
        a.preview.scroll = 0.0;
        a.doc_mut().view.scroll_line = 0.0;
        a.render();
        let s = a.preview.scroll;
        a.mouse.last_click = None;
        let (x, y) = link_point(a, 3);
        a.on_mouse_down(Button::Left, x, y, false, false, false);
        a.on_mouse_up(Button::Left, x, y);
        assert!(a.status_msg.contains("#missing"), "{}", a.status_msg);
        assert_eq!(a.preview.scroll, s);
    });
    // Enter on a focused anchor link follows it too.
    t.with(|a| {
        a.preview.scroll = 0.0;
        a.preview_focus_link(0);
    });
    t.key("Enter");
    t.with(|a| assert_eq!(a.doc().view.scroll_line, line_of("## Second Part") as f64));
}
