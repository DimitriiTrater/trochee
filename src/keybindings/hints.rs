//! Track the literal prefixes matched by modalkit, including macro playback.
use std::cell::RefCell;
use std::rc::Rc;

use ratatui::Frame;
use ratatui::widgets::{Block, Clear};

use crate::keybindings::{Edge, EdgeEvent, HelixMode, HelixStep, Keybindings, keys};
use crate::prelude::*;

type Menu = BTreeMap<String, String>;

#[derive(Default)]
pub struct Hints {
    menus: HashMap<HelixMode, HashMap<Vec<TerminalKey>, Menu>>,
    prefix: Vec<TerminalKey>,
    pending: Option<(HelixMode, Instant)>,
    delay: Duration,
    enabled: bool,
}

pub type SharedHints = Rc<RefCell<Hints>>;

fn name(key: &TerminalKey) -> String {
    match key.to_string().as_str() {
        " " => "Space".into(),
        "<lt>" => "<".into(),
        s => {
            s.strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .unwrap_or(s)
                .to_owned()
        },
    }
}

/// Register hints at the same time and in the same order as the actual mappings.
/// An explicit binding ending in Esc can override the default cancellation.
pub(super) fn register(machine: &mut Keybindings, mode: HelixMode, path: &[Edge], label: &str) {
    if path.len() < 2 {
        return;
    }
    let hints = machine.state().hints.clone();
    let mut hints = hints.borrow_mut();
    let menus = hints.menus.entry(mode).or_default();
    let mut prefix = Vec::new();
    for i in 1..path.len() {
        let EdgeEvent::Key(key) = path[i - 1].1 else {
            break;
        };
        prefix.push(key);
        let menu = menus.entry(prefix.clone()).or_insert_with(|| {
            let mut cancel = path[..i].to_vec();
            cancel.extend(keys("<Esc>"));
            machine.add_mapping(mode, &cancel, &HelixStep::action(Action::NoOp));
            Menu::new()
        });
        let key = match &path[i].1 {
            EdgeEvent::Key(key) => name(key),
            EdgeEvent::Any => "char".into(),
            EdgeEvent::Class(_) => "register".into(),
            _ => continue,
        };
        if i + 1 == path.len() {
            menu.insert(key, label.to_owned());
        } else {
            let group = match key.as_str() {
                "w" if name(&prefix[0]) == "Space" => "Window…",
                "i" if name(&prefix[0]) == "m" => "Inside…",
                "a" if name(&prefix[0]) == "m" => "Around…",
                _ => "More…",
            };
            menu.entry(key).or_insert_with(|| group.into());
        }
    }
}

impl Hints {
    pub fn configure(&mut self, settings: &TunableValues) {
        self.enabled = settings.key_hints;
        self.delay = Duration::from_millis(settings.key_hint_delay_ms);
    }

    pub(super) fn clear(&mut self) {
        self.prefix.clear();
        self.pending = None;
    }

    pub(super) fn key(&mut self, mode: HelixMode, key: TerminalKey) {
        if !self.enabled {
            return;
        }
        self.prefix.push(key);
        if self.menus.get(&mode).is_some_and(|m| m.contains_key(&self.prefix)) {
            // Once visible, update in place rather than delaying each submenu.
            self.pending.get_or_insert_with(|| (mode, Instant::now()));
        } else {
            self.clear();
        }
    }

    pub fn timeout(&self) -> Duration {
        let tick = Duration::from_secs(1);
        match self.pending {
            Some((_, start)) if start.elapsed() < self.delay => {
                self.delay.saturating_sub(start.elapsed()).min(tick)
            },
            _ => tick,
        }
    }

    fn visible(&self) -> Option<&Menu> {
        let (mode, start) = self.pending?;
        if start.elapsed() < self.delay {
            return None;
        }
        self.menus.get(&mode)?.get(&self.prefix)
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect, theme: &ThemeValues) {
        let Some(menu) = self.visible() else { return };
        if area.width < 12 || area.height < 4 {
            return;
        }
        let title = self.prefix.iter().map(name).collect::<Vec<_>>().join(" ");
        let max_rows = usize::from(area.height - 3);
        let cols = menu
            .len()
            .div_ceil(max_rows.min(10))
            .min(usize::from(area.width / 24).max(1));
        let rows = menu.len().div_ceil(cols).min(max_rows);
        let key_width = menu.keys().map(|s| s.width()).max().unwrap_or(1);
        let label_width = menu.values().map(|s| s.width()).max().unwrap_or(1);
        let cell = (key_width + label_width + 4).max(20).min((area.width as usize - 2) / cols);
        let width = (cell * cols + 2) as u16;
        let height = rows as u16 + 2;
        let rect = Rect::new(area.right() - width, area.bottom() - height - 1, width, height);
        let overflow = menu.len().saturating_sub(rows * cols);
        let mut block = Block::bordered()
            .title(format!(" {title} "))
            .style(theme.default)
            .border_style(theme.windows.border_focused)
            .border_type(theme.windows.border_focused_line);
        if overflow > 0 {
            block = block.title_bottom(format!(" +{overflow} more "));
        }
        frame.render_widget(Clear, rect);
        frame.render_widget(block, rect);
        for (i, (key, label)) in menu.iter().take(rows * cols).enumerate() {
            let line = Line::from(vec![
                Span::styled(format!(" {key:>key_width$}  "), theme.cmdbar.prompt),
                Span::styled(label, theme.default),
            ]);
            let x = rect.x + 1 + (i / rows * cell) as u16;
            let y = rect.y + 1 + (i % rows) as u16;
            frame.render_widget(line, Rect::new(x, y, cell as u16, 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use modalkit::actions::MacroAction;
    use modalkit::keybindings::{InputBindings, InputKey};

    use super::*;
    use crate::config::{Keys, MacroModes};
    use crate::keybindings::setup_keybindings;
    use crate::tests::mock_settings;

    fn feed(machine: &mut Keybindings, seq: &str) -> Vec<ProgramAction> {
        machine.execute_macro(seq, 1).unwrap().map(|(a, _)| a).collect()
    }

    #[test]
    fn menus_follow_actual_mode_overrides_and_prefixes() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let mut settings = mock_settings();
        settings.tunables.key_hint_delay_ms = 0;
        let binding = |s: &str| Keys(TerminalKey::from_macro_str(s).unwrap(), s.into());
        settings.macros.insert(
            MacroModes(vec![HelixMode::Normal]),
            HashMap::from([
                (binding("<Space>wa"), binding(":chats<Enter>")),
                (binding("<Space>wv"), binding(":rooms<Enter>")),
            ]),
        );
        let mut machine = setup_keybindings(&settings.tunables);
        settings.setup(&mut machine);
        let hints = machine.state().hints.clone();
        feed(&mut machine, "<Space>");
        assert_eq!(hints.borrow().visible().unwrap()["b"], "Open buffers");
        feed(&mut machine, "w");
        {
            let h = hints.borrow();
            for (width, height) in [(80, 24), (26, 8), (5, 2)] {
                let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
                term.draw(|f| h.draw(f, f.area(), &settings.theme)).unwrap();
                let text: String =
                    term.backend().buffer().content().iter().map(|c| c.symbol()).collect();
                match width {
                    80 => {
                        assert!(text.contains("Space w"));
                        assert!(text.contains(":chats"));
                        assert!(text.contains("Focus left"));
                    },
                    26 => assert!(text.contains("more")),
                    _ => assert!(text.trim().is_empty()),
                }
            }
            let menu = h.visible().unwrap();
            assert_eq!(menu["a"], ":chats");
            assert_eq!(menu["v"], ":rooms");
            assert_eq!(menu["h"], "Focus left");
            assert!(
                h.menus
                    .values()
                    .flat_map(|m| m.values())
                    .flatten()
                    .all(|(_, v)| !v.is_empty())
            );
        }
        assert!(
            feed(&mut machine, "v").contains(&Action::Macro(MacroAction::Run(
                ":rooms<Enter>".into(),
                Count::Contextual
            )))
        );
        assert!(hints.borrow().visible().is_none());
        feed(&mut machine, "v<Space>w");
        assert!(!hints.borrow().visible().unwrap().contains_key("a"));
        assert_eq!(hints.borrow().visible().unwrap()["v"], "Vertical split");
        feed(&mut machine, "<Esc>");
        assert!(hints.borrow().visible().is_none());
        assert_eq!(machine.mode(), HelixMode::Select);
        feed(&mut machine, "2g");
        assert_eq!(hints.borrow().visible().unwrap()["e"], "End");
    }

    #[test]
    fn delay_and_disabled_hints_never_block_dispatch() {
        let mut settings = mock_settings();
        settings.tunables.window_first = true;
        settings.tunables.key_hint_delay_ms = 5000;
        for enabled in [true, false] {
            settings.tunables.key_hints = enabled;
            let mut machine = setup_keybindings(&settings.tunables);
            let hints = machine.state().hints.clone();
            feed(&mut machine, "w");
            assert!(hints.borrow().visible().is_none());
            assert_eq!(hints.borrow().pending.is_some(), enabled);
            assert!(feed(&mut machine, "h").contains(&Action::Window(WindowAction::Focus(
                FocusChange::Direction2D(MoveDir2D::Left, Count::Contextual)
            ))));
            assert!(feed(&mut machine, "<Space>b").contains(&IambAction::Buffers.into()));
            assert!(hints.borrow().pending.is_none());
        }
    }
}
