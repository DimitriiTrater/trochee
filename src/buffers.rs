//! A modal picker over the session's open rooms and threads.
use modalkit::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::widgets::{Block, Clear};

use crate::prelude::*;
use crate::windows::room::ChatBuffer;

struct Item {
    id: IambId,
    label: String,
    search: String,
    draft: bool,
}

#[derive(Default)]
pub struct Picker {
    items: Vec<Item>,
    matches: Vec<usize>,
    query: String,
    selected: usize,
    error: Option<&'static str>,
}

pub enum Choice {
    Stay,
    Cancel,
    Switch(IambId),
}

impl Picker {
    pub fn new(store: &ChatStore, current: Option<IambId>) -> Self {
        let mut picker = Self::default();
        for (id, chat) in &store.chats {
            let title = store.get_room_title(chat.id());
            let label = match chat.thread() {
                Some(root) => format!("Thread · {title} · {root}"),
                None => format!("{title} · {}", chat.id()),
            };
            let search = if chat.thread().is_some() {
                format!("{label} {}", chat.id()).to_lowercase()
            } else {
                label.to_lowercase()
            };
            if current.as_ref() == Some(id) {
                picker.selected = picker.items.len();
            }
            picker.items.push(Item {
                id: id.clone(),
                label,
                search,
                draft: chat.has_draft(),
            });
        }
        picker.filter();
        picker
    }

    fn filter(&mut self) {
        let needle = self.query.to_lowercase();
        self.matches = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| item.search.contains(&needle).then_some(i))
            .collect();
        self.selected = self.selected.min(self.matches.len().saturating_sub(1));
    }

    pub fn append(&mut self, text: &str) {
        self.query.extend(text.chars().filter(|c| !c.is_control()));
        self.selected = 0;
        self.error = None;
        self.filter();
    }

    pub fn input(&mut self, key: KeyEvent, store: &mut ProgramStore) -> Choice {
        self.error = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.matches.len();
        match (key.code, ctrl) {
            (KeyCode::Esc, _) | (KeyCode::Char('c'), true) => return Choice::Cancel,
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) if len > 0 => {
                self.selected = (self.selected + 1) % len;
            },
            (KeyCode::Up, _) | (KeyCode::Char('p'), true) if len > 0 => {
                self.selected = (self.selected + len - 1) % len;
            },
            (KeyCode::Backspace, _) => {
                self.query.pop();
                self.selected = 0;
                self.filter();
            },
            (KeyCode::Char(c), false) if !c.is_control() => self.append(&c.to_string()),
            (KeyCode::Enter, _) if len > 0 => {
                return Choice::Switch(self.items[self.matches[self.selected]].id.clone());
            },
            (KeyCode::Char('d'), true) if len > 0 && key.kind == KeyEventKind::Press => {
                let idx = self.matches[self.selected];
                let id = &self.items[idx].id;
                if !ChatBuffer::close(id, store) {
                    self.error = Some("Unfinished draft — send or cancel it first");
                    return Choice::Stay;
                }
                self.items.remove(idx);
                self.filter();
                if self.items.is_empty() {
                    return Choice::Cancel;
                }
            },
            _ => {},
        }
        Choice::Stay
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: &ThemeValues) {
        let width = area.width.min(82);
        let height = area.height.min(4 + self.items.len().clamp(1, 12) as u16);
        let area = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let block = Block::bordered()
            .border_type(theme.windows.border_focused_line)
            .border_style(theme.windows.border_focused)
            .title(format!(" Buffers · {}/{} ", self.matches.len(), self.items.len()))
            .title_bottom(" ↑↓ select · Enter open · Ctrl-D close · Esc cancel ");
        let rows = usize::from(height.saturating_sub(3 + u16::from(self.error.is_some())));
        let first = (self.selected + 1).saturating_sub(rows);
        let mut lines = vec![Line::styled(
            format!(" / {}▏", self.query),
            theme.cmdbar.prompt,
        )];
        if let Some(error) = self.error {
            lines.push(Line::styled(error, theme.cmdbar.error));
        } else if self.matches.is_empty() {
            lines.push(Line::from(if self.items.is_empty() {
                " No open chats"
            } else {
                " No matches"
            }));
        }
        for (i, idx) in self.matches.iter().enumerate().skip(first).take(rows) {
            let item = &self.items[*idx];
            let draft = if item.draft { "[draft] " } else { "" };
            let (marker, style) = if i == self.selected {
                ("›", theme.completion.selected)
            } else {
                (" ", theme.completion.default)
            };
            lines.push(Line::styled(format!("{marker} {draft}{}", item.label), style));
        }
        frame.render_widget(Clear, area);
        frame.render_widget(Paragraph::new(lines).block(block).style(theme.default), area);
    }
}
