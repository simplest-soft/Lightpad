//! Context menus, focus regions, menu commands, status-bar clicks and saved settings.

use crate::app::logic::StatusKind;
use crate::app::{App, Focus};
use crate::platform;
use crate::shortcuts::Command;
use crate::ui::gfx::RectF;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    pub(super) fn tab_context_menu(&mut self, i: usize) {
        self.activate(i);
        let has_path = self.doc().path.is_some();
        let mut items: Vec<Option<Command>> =
            vec![Some(Command::CloseTab), Some(Command::CloseOthers), Some(Command::CloseAll), None, Some(Command::ReopenClosed), None, Some(Command::Save), Some(Command::SaveAs)];
        if has_path {
            items.extend([None, Some(Command::CopyPath), Some(Command::OpenFolder), Some(Command::Reload)]);
        }
        items.extend([None, Some(Command::Compare)]);
        self.popup_commands(&items);
    }

    pub(super) fn text_context_menu(&mut self) {
        let mut items = vec![
            Some(Command::Undo),
            Some(Command::Redo),
            None,
            Some(Command::Cut),
            Some(Command::Copy),
            Some(Command::Paste),
            None,
            Some(Command::SelectAll),
            None,
            Some(Command::UpperCase),
            Some(Command::LowerCase),
            None,
            Some(Command::FormatDocument),
        ];
        if self.preview_visible() || self.current_lang() == crate::syntax::Lang::Markdown {
            items.push(Some(Command::MarkdownPreview));
        }
        self.popup_commands(&items);
    }

    /// Whether a find, replace or go-to field has keyboard focus.
    pub fn bar_focused(&self) -> bool {
        matches!(self.focus, Focus::Find | Focus::Replace | Focus::Goto | Focus::FindButton(_)) && self.find.bar_height() > 0.0
    }

    /// F6 (Shift+F6 backwards): moves focus between the editor, the open find or go-to bar and
    /// the Markdown preview.
    pub fn cycle_region(&mut self, back: bool) -> bool {
        let regions = self.f6_regions();
        if regions.len() < 2 {
            return false;
        }
        let i = self.region_of(self.focus);
        let n = regions.len();
        self.focus = regions[if back { (i + n - 1) % n } else { (i + 1) % n }];
        // The preview starts with the pane itself; Tab goes to its first link.
        if self.focus == Focus::Preview {
            self.preview.focus_link = None;
        }
        self.invalidate();
        true
    }

    /// Shift+F10 or the Menu key: the editor's context menu, at the caret.
    /// In the preview: the focused link's menu at the link, or the preview's menu.
    pub fn keyboard_context_menu(&mut self) {
        if self.focus == Focus::Preview
            && let Some(pane) = self.geom.preview
        {
            let link = self.preview.focus_link.and_then(|i| self.preview.links.get(i).map(|(r, _)| (i, *r)));
            match link {
                Some((i, r)) => {
                    self.popup_below(RectF::xywh(pane.l + r.l, pane.t + r.t - self.preview.scroll, 0.0, r.h()));
                    self.preview_link_menu(i);
                }
                None => {
                    self.popup_below(RectF::xywh(pane.l + 20.0, pane.t, 0.0, 20.0));
                    self.preview_context_menu();
                }
            }
            return;
        }
        if self.focus != Focus::Editor || self.keys.is_some() || self.compare.is_some() {
            return;
        }
        let r = self.caret_rects.first().copied().filter(|r| self.geom.text.contains(r.l, r.t)).unwrap_or(RectF::xywh(self.geom.text.l, self.geom.text.t, 0.0, 0.0));
        self.popup_below(r);
        self.text_context_menu();
    }

    /// Makes the next popup menu open below the left edge of `r` (window DIPs).
    fn popup_below(&mut self, r: RectF) {
        let mut pt = windows::Win32::Foundation::POINT { x: (r.l * self.scale) as i32, y: (r.b * self.scale) as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        self.popup_at = Some((pt.x, pt.y));
    }

    /// Right-click in the Markdown preview: copy its selection or select all of it.
    pub fn preview_context_menu(&mut self) {
        self.focus = Focus::Preview;
        self.invalidate();
        self.popup_commands(&[Some(Command::Copy), None, Some(Command::SelectAll)]);
    }

    /// A click on link `i` of the preview: Ctrl+click opens it, a plain click (or a right-click)
    /// shows its menu. A link within the document acts as before, without a menu.
    pub fn click_preview_link(&mut self, i: usize, ctrl: bool) {
        if ctrl || self.preview.links.get(i).is_some_and(|(_, u)| u.starts_with('#')) {
            self.open_preview_link(i);
        } else {
            self.preview_link_menu(i);
        }
    }

    /// The menu of link `i`: Open in Browser and Copy Link Address for a web or mail link, Open
    /// File for a file next to the document. A link within the document has none: the
    /// preview's own menu shows instead.
    pub fn preview_link_menu(&mut self, i: usize) {
        let Some(url) = self.preview.links.get(i).map(|(_, u)| u.clone()) else { return };
        if url.starts_with('#') {
            self.preview_context_menu();
            return;
        }
        self.focus = Focus::Preview;
        self.preview.focus_link = Some(i);
        self.invalidate();
        let web = crate::app::preview::is_web_link(&url);
        let labels: Vec<String> = if web { vec!["Open in Browser\tCtrl+Click".into(), "Copy Link Address".into()] } else { vec!["Open File\tCtrl+Click".into()] };
        let menu = crate::ui::menu::build_list_popup(&labels, 1);
        match self.track_popup_menu(menu) {
            1 => self.open_preview_link(i),
            2 if !platform::clipboard_set(self.hwnd, &url) => self.set_status(platform::CLIPBOARD_BUSY),
            _ => {}
        }
    }

    fn popup_commands(&mut self, items: &[Option<Command>]) {
        let menu = crate::ui::menu::build_popup(items, &self.keymap);
        crate::ui::menu::update_states(menu, &|id| self.menu_checked(id), &|id| self.menu_enabled(id));
        let id = self.track_popup_menu(menu);
        if id != 0 {
            self.on_menu_command(id as u16);
        }
    }

    /// Shows `menu` at the pointer (or at `popup_at`), destroys it and returns the chosen id
    /// (0 when dismissed).
    fn track_popup_menu(&mut self, menu: HMENU) -> u32 {
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        if let Some((x, y)) = self.popup_at.take() {
            pt = windows::Win32::Foundation::POINT { x, y };
        }
        let id = platform::track_popup(self.hwnd, menu, pt.x, pt.y);
        unsafe {
            let _ = DestroyMenu(menu);
        }
        id
    }

    pub fn on_menu_command(&mut self, id: u16) {
        match crate::ui::menu::action_for_id(id) {
            Some(crate::ui::menu::MenuAction::Command(c)) => self.exec(c),
            Some(crate::ui::menu::MenuAction::Language(l)) => self.set_language(l),
            None => {}
        }
    }

    /// A status bar item: a menu of its choices, or its command.
    pub(in crate::app) fn status_click(&mut self, k: StatusKind) {
        match k {
            StatusKind::Wrap => self.exec(Command::WordWrap),
            StatusKind::Position => self.exec(Command::GoToLine),
            StatusKind::Language => self.language_popup(),
            _ => {
                if let Some(items) = status_menu_items(k) {
                    self.popup_commands(&items);
                }
            }
        }
    }

    /// The language menu at the mouse pointer.
    fn language_popup(&mut self) {
        let menu = crate::ui::menu::build_language_popup(&self.keymap);
        crate::ui::menu::update_states(menu, &|id| self.menu_checked(id), &|id| self.menu_enabled(id));
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let id = platform::track_popup(self.hwnd, menu, pt.x, pt.y);
        unsafe {
            let _ = DestroyMenu(menu);
        }
        if id != 0 {
            self.on_menu_command(id as u16);
        }
    }

    /// Writes one key of settings.json, keeping the rest of the file (and comments) intact
    /// where possible.
    pub fn save_setting(&mut self, key: &str, value: serde_json::Value) {
        let path = self.settings_path.clone();
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{\n}\n".to_string());
        let new = crate::config::set_key(&text, key, &value);
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Err(e) = crate::storage::atomic_write(&path, new.as_bytes()) {
            self.set_status(format!("Cannot save settings: {e}"));
        }
    }
}

/// The choices offered by a status bar item's menu (None separates groups).
fn status_menu_items(k: StatusKind) -> Option<Vec<Option<Command>>> {
    use Command::*;
    let items = match k {
        StatusKind::Encoding => vec![
            Some(EncUtf8),
            Some(EncUtf8Bom),
            Some(EncUtf16Le),
            Some(EncUtf16Be),
            Some(EncAnsi),
            None,
            Some(ReopenUtf8),
            Some(ReopenUtf16Le),
            Some(ReopenUtf16Be),
            Some(ReopenAnsi),
        ],
        StatusKind::LineEnding => vec![Some(EolCrlf), Some(EolLf), Some(EolCr)],
        StatusKind::Indent => vec![
            Some(IndentSpaces),
            Some(IndentTabs),
            None,
            Some(IndentSize2),
            Some(IndentSize3),
            Some(IndentSize4),
            Some(IndentSize8),
            None,
            Some(IndentDetect),
            Some(IndentDefault),
            None,
            Some(FormatDocument),
            Some(Reindent),
            Some(TabsToSpaces),
            Some(SpacesToTabs),
        ],
        _ => return None,
    };
    Some(items)
}
