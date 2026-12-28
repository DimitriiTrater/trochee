//! Live command and mention suggestions above the active input.
use modalkit::actions::CommandBarAction;
use modalkit_ratatui::textbox::TextBoxState;
use ratatui::Frame;
use ratatui::widgets::{Block, Borders, Clear};

use crate::completions::{command_names, mention_prefix, slash_prefix};
use crate::message::slash_commands;
use crate::prelude::*;

const MAX_ROWS: usize = 10;
const COLUMN_GAP: usize = 3;
const MAX_STRIDE: usize = 34;

#[derive(Default)]
pub struct CommandMenu {
    // Tab replaces the text in the bar. Keep the original matches while cycling.
    cycling: Option<String>,
}

impl CommandMenu {
    pub fn for_action(action: &CommandBarAction<IambInfo>) -> Option<Self> {
        match action {
            CommandBarAction::Focus(_, CommandType::Command, _) => Some(Self::default()),
            _ => None,
        }
    }

    fn input(store: &mut ProgramStore) -> Option<String> {
        let buffer = store.load_buffer(IambBufferId::Command(CommandType::Command));
        let text = buffer.read().unwrap().get().to_string();
        let name = text.trim_end_matches('\n').trim_start();
        // Arguments (including paths) are completed only on explicit Tab.
        (!name.contains(char::is_whitespace)).then(|| name.to_owned())
    }

    pub fn before_edit(&mut self, action: &EditorAction, store: &mut ProgramStore) {
        if matches!(action, EditorAction::Complete(..)) {
            if self.cycling.is_none() {
                self.cycling = Self::input(store);
            }
        } else {
            self.reset_selection();
        }
    }

    pub fn reset_selection(&mut self) {
        self.cycling = None;
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, store: &mut ProgramStore) {
        if area.width == 0 || area.height < 2 {
            return;
        }
        let Some(input) = Self::input(store) else {
            return;
        };
        let prefix = self.cycling.as_deref().unwrap_or(&input);
        let names = command_names(prefix, &store.application);
        if names.is_empty() {
            return;
        }

        let selected = names.iter().position(|name| name == &input);
        // Show alias targets when filtering, without changing column widths on Tab.
        let names = names
            .into_iter()
            .map(|mut name| {
                if !prefix.is_empty() &&
                    let Ok(cmd) = store.application.cmds.get(&name) &&
                    cmd.name != name
                {
                    name.push_str(" → ");
                    name.push_str(&cmd.name);
                }
                Line::from(name)
            })
            .collect::<Vec<_>>();

        let area = Rect::new(area.x, area.y, area.width, area.height - 1);
        draw_grid(
            frame.buffer_mut(),
            area,
            &store.application.settings.theme,
            "Commands",
            &names,
            selected,
        );
    }
}

enum ComposerMenu {
    Slash(String),
    Mentions(Arc<Vec<String>>),
}

fn composer_menu(
    editor: &mut TextBoxState<IambInfo>,
    store: &mut ChatStore,
) -> Option<ComposerMenu> {
    // Keep the editor's snapshot while cycling, even if membership changes.
    if let Some(list) = editor.get_completions() {
        if list.prefix.starts_with('/') {
            return Some(ComposerMenu::Slash(list.prefix));
        }
        return (list.prefix.starts_with('@') || list.prefix.starts_with("[@"))
            .then_some(ComposerMenu::Mentions(list.candidates));
    }
    let text = editor.get();
    let cursor = editor.get_cursor();
    if let Some(prefix) = slash_prefix(&text, &cursor) {
        return Some(ComposerMenu::Slash(prefix));
    }
    let (_, prefix) = mention_prefix(&text, &cursor)?;
    let IambBufferId::Room(room, _, _) = editor.buffer().read().unwrap().id() else {
        return None;
    };
    let names = store.rooms.get_mut(&room)?.display_names.complete_mention(&prefix);
    (!names.is_empty()).then_some(ComposerMenu::Mentions(names))
}

pub fn composer_menu_active(editor: &mut TextBoxState<IambInfo>, store: &mut ChatStore) -> bool {
    composer_menu(editor, store).is_some()
}

fn mention_label(candidate: &str, width: u16) -> Line<'_> {
    // The composer inserts [name][@id:server]; keep the markup out of the menu.
    let Some((name, id)) = candidate
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .and_then(|s| s.rsplit_once("]["))
    else {
        return Line::from(candidate);
    };
    if name == id || name.width() + id.width() + 1 > usize::from(width) {
        return Line::from(id);
    }
    let name = if name.contains('\\') {
        Cow::Owned(name.replace("\\[", "[").replace("\\]", "]").replace("\\\\", "\\"))
    } else {
        Cow::Borrowed(name)
    };
    Line::from(vec![
        Span::styled(name, Style::default().add_modifier(StyleModifier::BOLD)),
        Span::raw(" "),
        Span::raw(id),
    ])
}

pub fn draw_composer_menu(
    buf: &mut Buffer,
    area: Rect,
    store: &mut ChatStore,
    editor: &mut TextBoxState<IambInfo>,
) {
    let Some(menu) = composer_menu(editor, store) else {
        return;
    };
    let theme = &store.settings.theme;
    let selected = editor.get_completions().and_then(|list| list.selected);
    let prefix = match menu {
        ComposerMenu::Mentions(candidates) => {
            let labels =
                candidates.iter().map(|s| mention_label(s, area.width)).collect::<Vec<_>>();
            draw_grid(buf, area, theme, "Mentions", &labels, selected);
            return;
        },
        ComposerMenu::Slash(prefix) => prefix,
    };
    let names = slash_commands(&prefix)
        .map(|(name, example)| {
            let mut line =
                Line::from(Span::styled(name, Style::default().add_modifier(StyleModifier::BOLD)));
            if name.width() + example.width() < usize::from(area.width) {
                line.push_span(" ");
                line.push_span(example);
            }
            line
        })
        .collect::<Vec<_>>();
    draw_grid(buf, area, theme, "Message commands", &names, selected);
}

fn draw_grid(
    buf: &mut Buffer,
    area: Rect,
    theme: &ThemeValues,
    title: &str,
    names: &[Line<'_>],
    selected: Option<usize>,
) {
    if area.is_empty() || names.is_empty() {
        return;
    }
    // Fill down each column in Tab order.
    let header = u16::from(area.height >= 2);
    let rows = names.len().min(MAX_ROWS).min(usize::from(area.height - header));
    let columns = names.len().div_ceil(rows);
    let width = usize::from(area.width);
    let longest = names.iter().map(|s| s.width()).max().unwrap();
    let visible = columns.min((width / (longest + COLUMN_GAP)).max(1));
    let stride = (width / visible).min(MAX_STRIDE.max(longest + COLUMN_GAP));
    let page = selected.unwrap_or(0) / (rows * visible);
    let first_column = (page * visible).min(columns - visible);
    let first = first_column * rows;
    let rect = Rect::new(area.x, area.bottom() - rows as u16, area.width, rows as u16);
    if header > 0 {
        let title = format!(" {title} · {} ", names.len());
        let keys = " Tab / Shift-Tab ";
        let show_keys = title.width() + keys.width() + 2 <= width;
        let mut block = Block::default()
            .borders(Borders::TOP)
            .style(theme.cmdbar.default)
            .border_style(theme.windows.border_focused)
            .title(title);
        if show_keys {
            block = block.title(Line::from(keys).right_aligned());
        }
        let bar = Rect::new(rect.x, rect.y - 1, rect.width, 1);
        Clear.render(bar, buf);
        block.render(bar, buf);
    }
    Clear.render(rect, buf);
    buf.set_style(rect, theme.cmdbar.completions);
    for (i, name) in names.iter().skip(first).take(visible * rows).enumerate() {
        let x = rect.x + (i / rows * stride) as u16;
        let y = rect.y + (i % rows) as u16;
        buf.set_line(x, y, name, stride as u16);
        if selected == Some(first + i) {
            let cell = Rect::new(x, y, stride as u16, 1);
            buf.set_style(cell, theme.completion.selected.add_modifier(StyleModifier::BOLD));
        }
    }
}

#[cfg(test)]
mod tests {
    use modalkit_ratatui::cmdbar::{CommandBar, CommandBarState};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::completions::IambCompleter;
    use crate::keybindings::setup_keybindings;
    use crate::tests::mock_store;

    #[tokio::test]
    async fn menu_aligns_columns_above_the_prompt() {
        let mut store = mock_store().await;
        let names = command_names("", &store.application);
        let mut terminal = Terminal::new(TestBackend::new(209, 24)).unwrap();
        terminal
            .draw(|f| {
                f.render_widget(Paragraph::new("chat"), Rect::new(0, 11, 209, 1));
                f.render_widget(Paragraph::new(":"), Rect::new(0, 23, 209, 1));
                CommandMenu::default().draw(f, f.area(), &mut store);
            })
            .unwrap();
        let buf = terminal.backend().buffer();
        let row = |y| -> String { (0..209).map(|x| buf[(x, y)].symbol()).collect() };
        assert_eq!(row(11).trim(), "chat");
        assert!(row(12).contains(&format!("Commands · {}", names.len())));
        assert!(row(12).contains("Tab / Shift-Tab"));
        assert_eq!(row(23).trim(), ":");
        assert_eq!(buf[(0, 13)].bg, buf[(208, 23)].bg);
        assert_eq!(buf[(0, 13)].fg, buf[(208, 23)].fg);
        let top = row(13);
        let stride = top.len() - top[names[0].len()..].trim_start().len();
        for y in 0..10 {
            let line = row(13 + y);
            for (col, name) in names.iter().skip(y as usize).step_by(10).enumerate() {
                assert!(line[col * stride..].starts_with(name), "{name} missing from {line}");
            }
            assert_eq!(buf[(208, 13 + y)].bg, buf[(0, 13)].bg);
        }
    }

    #[tokio::test]
    async fn command_bar_filters_and_cycles_without_editing_on_draw() {
        let mut store = mock_store().await;
        store.completer = Box::new(IambCompleter);
        store.application.cmds.add_alias("mychats", "chats").unwrap();
        let mut bar = CommandBarState::new(&mut store);
        let mut keys = setup_keybindings(&store.application.settings.tunables);
        let mut menu = None;
        let mut type_keys = |input: &str, width, height| {
            for (action, ctx) in keys.execute_macro(input, 1).unwrap() {
                match action {
                    Action::CommandBar(act @ CommandBarAction::Focus(..)) => {
                        menu = CommandMenu::for_action(&act);
                        if let CommandBarAction::Focus(prompt, kind, next) = act {
                            bar.set_type(&prompt, kind, &next, &ctx);
                        }
                    },
                    Action::Editor(act) => {
                        if let Some(menu) = &mut menu {
                            menu.before_edit(&act, &mut store);
                        }
                        bar.editor_command(&act, &ctx, &mut store).unwrap();
                    },
                    Action::Prompt(act) => {
                        for (action, _) in bar.prompt(&act, &ctx, &mut store).unwrap() {
                            if let Action::CommandBar(act) = action {
                                menu = CommandMenu::for_action(&act);
                            }
                        }
                    },
                    _ => {},
                }
            }
            let original = bar.get_text();
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|f| {
                    let area = f.area();
                    let prompt = Rect::new(0, height - 1, width, 1);
                    f.render_stateful_widget(CommandBar::new().focus(true), prompt, &mut bar);
                    if let Some(menu) = &menu {
                        menu.draw(f, area, &mut store);
                    }
                    crate::draw_cursor(f, &*bar, Default::default(), crate::CursorShape::Block);
                })
                .unwrap();
            assert!(terminal.backend().cursor_visible());
            assert_eq!(bar.get_text(), original);
            let cells = terminal.backend().buffer().content();
            let text = cells
                .chunks(width as usize)
                .take(usize::from(height - 1))
                .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            (text, original.trim_end_matches('\n').to_owned())
        };

        let (all, input) = type_keys(":", 209, 24);
        assert!(input.is_empty());
        for name in ["buffers", "chats", "mychats", "vsplit", "welcome"] {
            assert!(all.contains(name), "{name} missing from {all}");
        }
        let (filtered, _) = type_keys("inv", 80, 24);
        assert!(filtered.contains("Commands · 2"));
        assert!(filtered.contains("invite") && filtered.contains("invites"));
        assert!(!filtered.contains("chats"));
        let (cycling, input) = type_keys("<Tab>", 80, 24);
        assert_eq!(input, "invite");
        assert!(cycling.contains("invites"));
        assert_eq!(type_keys("<Tab>", 80, 24).1, "invites");
        assert_eq!(type_keys("<S-Tab>", 80, 24).1, "invite");
        assert!(type_keys(" ", 80, 24).0.trim().is_empty());
        assert!(type_keys("<BS>", 80, 24).0.contains("invites"));
        assert!(type_keys("<Esc>", 80, 24).0.trim().is_empty());
        assert!(type_keys("/", 80, 24).0.trim().is_empty());
        let (alias, _) = type_keys("<Esc>:mychats", 80, 24);
        assert!(alias.contains("mychats → chats"));
        let (last_page, input) = type_keys("<Esc>:<S-Tab>", 24, 5);
        assert!(!input.is_empty());
        assert!(last_page.split_whitespace().any(|name| name == input));
    }
}
