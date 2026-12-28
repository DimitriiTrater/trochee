//! Live command names above the `:` prompt. The command bar owns all editing.
use modalkit::actions::CommandBarAction;
use ratatui::Frame;
use ratatui::widgets::{Block, Borders, Clear};

use crate::completions::command_names;
use crate::prelude::*;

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
        if area.width < 3 || area.height < 3 {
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

        let theme = &store.application.settings.theme;
        let width = usize::from(area.width);
        let mut lines = vec![Line::default()];
        let mut used = 0;
        let mut selected_row = 0;
        for name in &names {
            let size = name.width() + 2;
            if used > 0 && used + size > width {
                lines.push(Line::default());
                used = 0;
            }
            let style = if name == &input {
                selected_row = lines.len() - 1;
                theme.completion.selected.add_modifier(StyleModifier::BOLD)
            } else {
                theme.cmdbar.completions
            };
            lines
                .last_mut()
                .unwrap()
                .push_span(Span::styled(format!(" {name} "), style));
            used += size;
        }

        // Leave the command line and any call banner untouched. A short terminal
        // follows the current Tab selection instead of truncating the last page.
        let rows = lines.len().min(usize::from(area.height - 2));
        let first = (selected_row / rows * rows).min(lines.len() - rows);
        let height = rows as u16 + 1;
        let rect = Rect::new(area.x, area.bottom() - 1 - height, area.width, height);
        let title = match store.application.cmds.get(&input) {
            Ok(cmd) if cmd.name != input => {
                format!(" Commands · {} · {input} → {} ", names.len(), cmd.name)
            },
            _ => format!(" Commands · {} ", names.len()),
        };
        let show_keys = title.width() + 20 <= width;
        let mut block = Block::default()
            .borders(Borders::TOP)
            .border_style(theme.windows.border_focused)
            .title(title);
        if show_keys {
            block = block.title(Line::from(" Tab / Shift-Tab ").right_aligned());
        }
        frame.render_widget(Clear, rect);
        frame.render_widget(
            Paragraph::new(lines)
                .style(theme.cmdbar.default)
                .block(block)
                .scroll((first as u16, 0)),
            rect,
        );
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
            let text: String =
                terminal.backend().buffer().content().iter().map(|c| c.symbol()).collect();
            (text, original.trim_end_matches('\n').to_owned())
        };

        let (all, input) = type_keys(":", 80, 24);
        assert!(input.is_empty());
        for name in ["buffers", "chats", "mychats", "vsplit", "welcome"] {
            assert!(all.contains(name), "{name} missing from {all}");
        }
        let (filtered, _) = type_keys("inv", 80, 24);
        assert!(filtered.contains("invite") && filtered.contains("invites"));
        assert!(!filtered.contains("chats"));
        let (cycling, input) = type_keys("<Tab>", 80, 24);
        assert_eq!(input, "invite");
        assert!(cycling.contains("invites"));
        assert_eq!(type_keys("<Tab>", 80, 24).1, "invites");
        assert_eq!(type_keys("<S-Tab>", 80, 24).1, "invite");
        assert!(!type_keys(" ", 80, 24).0.contains("Commands"));
        assert!(type_keys("<BS>", 80, 24).0.contains("invites"));
        assert!(!type_keys("<Esc>", 80, 24).0.contains("Commands"));
        assert!(!type_keys("/", 80, 24).0.contains("Commands"));
        let (alias, _) = type_keys("<Esc>:mychats", 80, 24);
        assert!(alias.contains("mychats → chats"));
        let (last_page, input) = type_keys("<Esc>:<S-Tab>", 24, 5);
        assert!(!input.is_empty());
        assert!(last_page[..last_page.len() - 24].contains(&input));
    }
}
