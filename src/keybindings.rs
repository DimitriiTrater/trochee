// Adapted from iamb.
//! Selection-first editing for the composer, with separate command and insert modes.

use self::HelixMode::{Command, Insert, Normal, Select};
use modalkit::actions::{
    CommandAction,
    CommandBarAction,
    CursorAction,
    EditAction,
    HistoryAction,
    MacroAction,
    SelectionAction,
    TabAction,
};
use modalkit::editing::context::EditContextBuilder;
use modalkit::editing::cursor::CursorStyle;
use modalkit::env::CommonKeyClass;
use modalkit::env::kak::{KakouneMode, KakouneState};
use modalkit::keybindings::{
    EdgeEvent,
    EdgeRepeat,
    InputBindings,
    InputKey,
    InputKeyState,
    InputState,
    ModalMachine,
    Mode,
    ModeKeys,
    ModeSequence,
    SequenceStatus,
    Step,
};
use modalkit::prelude::MoveDir1D::{Next, Previous};

use crate::base::MATRIX_ID_WORD;
use crate::config::Keys;
use crate::prelude::*;

pub mod hints;
pub mod selection;

type Keybindings = ModalMachine<TerminalKey, HelixStep>;
type Edge = (EdgeRepeat, EdgeEvent<TerminalKey, CommonKeyClass>);

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum HelixMode {
    #[default]
    Normal,
    Select,
    Insert,
    Command,
}

#[derive(Default)]
pub struct HelixState {
    // Reuse modalkit's count, literal-key and cursor handling, not its keymaps.
    input: KakouneState<IambInfo>,
    mode: HelixMode,
    register: Option<Register>,
    search: Option<MoveDir1D>,
    find: Option<(MoveDir1D, bool, Char)>,
    context: Option<ProgramContext>,
    pub hints: hints::SharedHints,
}

impl InputState for HelixState {
    type Output = ProgramContext;
    type CursorHint = CursorStyle;

    fn get_cursor_hint(&self) -> CursorStyle {
        self.input.get_cursor_hint()
    }

    fn reset(&mut self) {
        self.hints.borrow_mut().clear();
        self.input.reset();
        self.register = None;
        self.context = None;
    }

    fn take(&mut self) -> ProgramContext {
        self.context.take().unwrap_or_else(|| {
            EditContextBuilder::from(self.input.take())
                .register(self.register.take())
                .search_regex_dir(self.search.unwrap_or(Next))
                .search_char(self.find.clone())
                .build()
        })
    }

    fn merge(original: ProgramContext, _: &ProgramContext) -> ProgramContext {
        original
    }
}

impl InputKeyState<TerminalKey, CommonKeyClass> for HelixState {
    fn event(&mut self, event: &EdgeEvent<TerminalKey, CommonKeyClass>, key: &TerminalKey) {
        match event {
            EdgeEvent::Key(k) => self.hints.borrow_mut().key(self.mode, *k),
            _ => self.hints.borrow_mut().clear(),
        }
        if matches!(event, EdgeEvent::Class(CommonKeyClass::Register)) {
            self.register = match key.get_char() {
                Some(c) if c.is_ascii_alphabetic() => Some(Register::Named(c)),
                Some('+') => Some(Register::SelectionClipboard),
                Some('*') => Some(Register::SelectionPrimary),
                Some('_') => Some(Register::Blackhole),
                Some('/') => Some(Register::LastCommand(CommandType::Search)),
                Some('"') => Some(Register::Unnamed),
                _ => None,
            };
        } else {
            self.input.event(event, key);
        }
    }
}

impl Mode<ProgramAction, HelixState> for HelixMode {
    fn enter(&self, prev: Self, state: &mut HelixState) -> Vec<ProgramAction> {
        state.hints.borrow_mut().clear();
        state.mode = *self;
        let input_mode = match self {
            Insert | Command => KakouneMode::Insert,
            Normal | Select => KakouneMode::Normal,
        };
        // Keep the cursor hint and the editing context in sync, including after a send.
        if matches!(self, Insert | Command) != matches!(prev, Insert | Command) {
            input_mode.enter(KakouneMode::Normal, &mut state.input);
        }
        if matches!(self, Normal | Select) {
            vec![HistoryAction::Checkpoint.into()]
        } else {
            vec![]
        }
    }

    fn show(&self, state: &HelixState) -> Option<String> {
        let prefix = KakouneMode::Normal.show(&state.input).unwrap_or_default();
        let mode = match self {
            // The status line also carries command results and errors.
            Normal if prefix.is_empty() && state.register.is_none() => return None,
            Normal => "NOR",
            Select => "SEL",
            Insert => "INS",
            Command => return None,
        };
        let register = state.register.as_ref().map(|r| format!(" {r:?}")).unwrap_or_default();
        Some(format!("{mode}{register} {prefix}").trim_end().to_owned())
    }
}

impl ModeKeys<TerminalKey, ProgramAction, HelixState> for HelixMode {
    fn unmapped(
        &self,
        key: &TerminalKey,
        _: &mut HelixState,
    ) -> (Vec<ProgramAction>, Option<Self>) {
        if matches!(self, Insert | Command) &&
            let Some(c) = key.get_char()
        {
            return (vec![type_char(c)], None);
        }
        (vec![], None)
    }
}

impl ModeSequence<RepeatType, ProgramAction, HelixState> for HelixMode {
    fn sequences(
        &self,
        act: &ProgramAction,
        ctx: &ProgramContext,
    ) -> Vec<(RepeatType, SequenceStatus)> {
        if *self == Command {
            return vec![];
        }
        vec![(RepeatType::EditSequence, act.is_edit_sequence(SequenceStatus::Break, ctx))]
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Effect {
    #[default]
    None,
    Extend,
    Find(MoveDir1D, bool),
    Search(MoveDir1D),
    Paste,
    KeepSelection,
    StartInsert,
}

#[derive(Clone, Default)]
pub struct HelixStep {
    actions: Vec<ProgramAction>,
    next: Option<HelixMode>,
    effect: Effect,
    hint: &'static str,
}

impl HelixStep {
    fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    fn action(act: impl Into<ProgramAction>) -> Self {
        Self { actions: vec![act.into()], ..Self::default() }
    }

    fn goto(mut self, mode: HelixMode) -> Self {
        self.next = Some(mode);
        self
    }

    fn effect(mut self, effect: Effect) -> Self {
        self.effect = effect;
        self
    }
}

impl Step<TerminalKey> for HelixStep {
    type A = ProgramAction;
    type State = HelixState;
    type M = HelixMode;
    type Class = CommonKeyClass;
    type Sequence = RepeatType;

    fn is_unmapped(&self) -> bool {
        false
    }

    fn step(&self, state: &mut HelixState) -> (Vec<ProgramAction>, Option<HelixMode>) {
        let ctx = state.take();
        let mut builder = EditContextBuilder::from(ctx.clone());
        let extending = state.mode == Select;
        match self.effect {
            Effect::Extend if extending => {
                builder = builder.target_shape(Some(TargetShape::CharWise));
            },
            Effect::Find(dir, inclusive) => {
                let Some(c) = ctx.get_replace_char() else {
                    return (vec![Action::NoOp], None);
                };
                state.find = Some((dir, inclusive, c));
                builder = builder.search_char(state.find.clone());
            },
            Effect::Search(dir) => {
                state.search = Some(dir);
                builder = builder.search_regex_dir(dir);
                if extending {
                    builder = builder.target_shape(Some(TargetShape::CharWise));
                }
            },
            Effect::Paste => builder = builder.cursor_end(CursorEnd::Selection),
            Effect::KeepSelection => builder = builder.cursor_end(CursorEnd::Keep),
            // From the timeline an insert motion must first focus the message bar.
            Effect::StartInsert => builder = builder.insert_style(Some(InsertStyle::Insert)),
            _ => {},
        }
        state.context = Some(builder.build());
        (self.actions.clone(), self.next)
    }
}

fn once(key: &TerminalKey) -> Edge {
    (EdgeRepeat::Once, EdgeEvent::Key(*key))
}

fn keys(input: &str) -> Vec<Edge> {
    TerminalKey::from_macro_str(input)
        .unwrap_or_else(|_| panic!("invalid binding: {input}"))
        .iter()
        .map(once)
        .collect()
}

fn edit(op: EditAction, target: EditTarget) -> ProgramAction {
    EditorAction::Edit(op.into(), target).into()
}

fn resize(style: SelectionResizeStyle, target: EditTarget) -> ProgramAction {
    SelectionAction::Resize(style, target).into()
}

fn type_char(c: char) -> ProgramAction {
    InsertTextAction::Type(Char::Single(c).into(), Previous, 1.into()).into()
}

fn motion(mv: MoveType, count: Count) -> HelixStep {
    HelixStep::action(edit(EditAction::Motion, EditTarget::Motion(mv, count)))
        .effect(Effect::Extend)
}

fn prompt(label: &str, ty: CommandType, action: ProgramAction) -> HelixStep {
    HelixStep::action(CommandBarAction::Focus(label.into(), ty, Box::new(action))).goto(Command)
}

fn bind(machine: &mut Keybindings, modes: &[HelixMode], seq: &str, step: HelixStep) {
    let path = keys(seq);
    for &mode in modes {
        hints::register(machine, mode, &path, step.hint);
        machine.add_mapping(mode, &path, &step);
    }
}

fn bind_char(machine: &mut Keybindings, mode: HelixMode, seq: &str, step: HelixStep) {
    let mut path = keys(seq);
    path.push((EdgeRepeat::Once, EdgeEvent::Any));
    hints::register(machine, mode, &path, step.hint);
    machine.add_mapping(mode, &path, &step);
}

pub fn setup_keybindings(tunables: &TunableValues) -> Keybindings {
    let mut machine = Keybindings::empty();
    machine.state().hints.borrow_mut().configure(tunables);
    for mode in [Normal, Select] {
        machine.add_prefix(
            mode,
            &[(EdgeRepeat::Min(1), EdgeEvent::Class(CommonKeyClass::Count))],
            &None,
        );
        let mut register = keys("\"");
        register.push((EdgeRepeat::Once, EdgeEvent::Class(CommonKeyClass::Register)));
        machine.add_prefix(mode, &register, &None);
        hints::register(&mut machine, mode, &register, "Choose register");
        selection_keys(&mut machine, mode, tunables.window_first);
    }
    editing_keys(&mut machine);
    input_keys(&mut machine, tunables.send_on_enter);
    window_keys(&mut machine, tunables.default_split.into(), tunables.window_first);
    machine
}

fn selection_keys(machine: &mut Keybindings, mode: HelixMode, window_first: bool) {
    let style = if mode == Select {
        SelectionResizeStyle::Extend
    } else {
        SelectionResizeStyle::Restart
    };
    let mut map = |seq: &str, step| bind(machine, &[mode], seq, step);
    map("v", HelixStep::default().goto(if mode == Select { Normal } else { Select }));
    map("<Esc>", HelixStep::default().goto(Normal));
    map(
        ";",
        HelixStep::action(edit(EditAction::Motion, EditTarget::CurrentPosition)).goto(Normal),
    );
    map(
        "<A-;>",
        HelixStep::action(SelectionAction::CursorSet(SelectionCursorChange::SwapAnchor)),
    );
    for (small, big, word) in [("w", "W", Next), ("b", "B", Previous)] {
        for (key, width) in [(small, WordStyle::Little), (big, WordStyle::Big)] {
            if window_first && key == "w" {
                continue;
            }
            let target = MoveType::WordBegin(width, word).into();
            map(key, HelixStep::action(resize(style, target)));
        }
    }
    for (key, width) in [("e", WordStyle::Little), ("E", WordStyle::Big)] {
        map(key, HelixStep::action(resize(style, MoveType::WordEnd(width, Next).into())));
    }
    map("x", HelixStep::action(resize(style, RangeType::Line.into())));
    map(
        "X",
        HelixStep::action(SelectionAction::Expand(SelectionBoundary::Line, TargetShapeFilter::ALL)),
    );
    map("%", HelixStep::action(resize(SelectionResizeStyle::Object, RangeType::Buffer.into())));
    map("mm", motion(MoveType::ItemMatch, 1.into()).hint("Matching bracket"));
    let find = EditTarget::Search(SearchType::Char(true), MoveDirMod::Same, Count::Contextual);
    map("<A-.>", HelixStep::action(resize(style, find.clone())));
    for (object, range, label) in [
        ("w", RangeType::Word(WordStyle::Little), "Word"),
        ("W", RangeType::Word(WordStyle::Big), "Long word"),
        ("(", RangeType::Bracketed('(', ')'), "Parentheses"),
        (")", RangeType::Bracketed('(', ')'), "Parentheses"),
        ("[", RangeType::Bracketed('[', ']'), "Brackets"),
        ("]", RangeType::Bracketed('[', ']'), "Brackets"),
        ("{", RangeType::Bracketed('{', '}'), "Braces"),
        ("}", RangeType::Bracketed('{', '}'), "Braces"),
        ("\"", RangeType::Quote('"'), "Double quotes"),
        ("'", RangeType::Quote('\''), "Single quotes"),
        ("`", RangeType::Quote('`'), "Backticks"),
    ] {
        for (prefix, around) in [("mi", false), ("ma", true)] {
            let target = EditTarget::Range(range.clone(), around, Count::Contextual);
            map(
                &format!("{prefix}{object}"),
                HelixStep::action(resize(SelectionResizeStyle::Object, target)).hint(label),
            );
        }
    }
    for (key, dir, inclusive) in [
        ("f", Next, true),
        ("F", Previous, true),
        ("t", Next, false),
        ("T", Previous, false),
    ] {
        bind_char(
            machine,
            mode,
            key,
            HelixStep::action(resize(style, find.clone()))
                .effect(Effect::Find(dir, inclusive))
                .hint(if inclusive {
                    "Find character"
                } else {
                    "Until character"
                }),
        );
    }
    bind_char(
        machine,
        mode,
        "r",
        HelixStep::action(edit(EditAction::Replace(false), EditTarget::Selection))
            .goto(Normal)
            .hint("Replace selection"),
    );
}

fn editing_keys(machine: &mut Keybindings) {
    let mut map = |seq: &str, step| bind(machine, &[Normal, Select], seq, step);
    for (key, mv) in [
        ("h", MoveType::Column(Previous, false)),
        ("l", MoveType::Column(Next, false)),
        ("j", MoveType::Line(Next)),
        ("k", MoveType::Line(Previous)),
        ("<C-Home>", MoveType::BufferPos(MovePosition::Beginning)),
        ("<C-End>", MoveType::BufferPos(MovePosition::End)),
    ] {
        map(key, motion(mv, Count::Contextual));
    }
    for (key, mv, label) in [
        ("gg", MoveType::BufferPos(MovePosition::Beginning), "Beginning"),
        ("ge", MoveType::BufferPos(MovePosition::End), "End"),
        ("gt", MoveType::ViewportPos(MovePosition::Beginning), "Top of view"),
        ("gc", MoveType::ViewportPos(MovePosition::Middle), "Middle of view"),
        ("gb", MoveType::ViewportPos(MovePosition::End), "Bottom of view"),
    ] {
        map(key, motion(mv, Count::Contextual).hint(label));
    }
    for (key, mv, label) in [
        ("gh", MoveType::LinePos(MovePosition::Beginning), "Line start"),
        ("gl", MoveType::LinePos(MovePosition::End), "Line end"),
        ("gs", MoveType::FirstWord(Next), "First non-blank"),
    ] {
        map(key, motion(mv, 0.into()).hint(label));
    }
    for (key, dir, size) in [
        ("<C-U>", MoveDir2D::Up, ScrollSize::HalfPage),
        ("<C-D>", MoveDir2D::Down, ScrollSize::HalfPage),
        ("<C-B>", MoveDir2D::Up, ScrollSize::Page),
        ("<C-F>", MoveDir2D::Down, ScrollSize::Page),
        ("<PageUp>", MoveDir2D::Up, ScrollSize::Page),
        ("<PageDown>", MoveDir2D::Down, ScrollSize::Page),
    ] {
        map(
            key,
            HelixStep::action(Action::Scroll(ScrollStyle::Direction2D(
                dir,
                size,
                Count::Contextual,
            ))),
        );
    }
    for (key, position, label) in [
        ("zt", MovePosition::Beginning, "Scroll cursor to top"),
        ("zz", MovePosition::Middle, "Center cursor"),
        ("zb", MovePosition::End, "Scroll cursor to bottom"),
    ] {
        map(
            key,
            HelixStep::action(Action::Scroll(ScrollStyle::CursorPos(position, Axis::Vertical)))
                .hint(label),
        );
    }

    for (key, side) in [
        ("i", SelectionCursorChange::Beginning),
        ("a", SelectionCursorChange::End),
    ] {
        let mut step = HelixStep::action(SelectionAction::CursorSet(side))
            .effect(Effect::StartInsert)
            .goto(Insert);
        let target = if key == "a" {
            EditTarget::Motion(MoveType::Column(Next, false), 1.into())
        } else {
            EditTarget::CurrentPosition
        };
        step.actions.push(edit(EditAction::Motion, target));
        map(key, step);
    }
    map(
        "I",
        motion(MoveType::FirstWord(Next), 0.into())
            .effect(Effect::StartInsert)
            .goto(Insert),
    );
    map(
        "A",
        motion(MoveType::LinePos(MovePosition::End), 0.into())
            .effect(Effect::StartInsert)
            .goto(Insert),
    );
    for (key, dir) in [("o", Next), ("O", Previous)] {
        map(
            key,
            HelixStep::action(InsertTextAction::OpenLine(
                TargetShape::LineWise,
                dir,
                Count::Contextual,
            ))
            .effect(Effect::StartInsert)
            .goto(Insert),
        );
    }
    for (key, mode, reg) in [
        ("d", Normal, Specifier::Contextual),
        ("c", Insert, Specifier::Contextual),
        ("<A-d>", Normal, Register::Blackhole.into()),
        ("<A-c>", Insert, Register::Blackhole.into()),
    ] {
        let op = EditAction::Delete(reg, Specifier::Contextual);
        map(key, HelixStep::action(edit(op, EditTarget::Selection)).goto(mode));
    }
    for (key, reg) in [
        ("y", Specifier::Contextual),
        ("<Space>y", Register::SelectionClipboard.into()),
    ] {
        map(
            key,
            HelixStep::action(edit(
                EditAction::Yank(reg, Specifier::Contextual),
                EditTarget::Selection,
            ))
            .effect(Effect::KeepSelection)
            .hint("Copy to clipboard")
            .goto(Normal),
        );
    }
    for (key, style, label) in [
        ("p", PasteStyle::Side(Next), "Paste clipboard after"),
        ("P", PasteStyle::Side(Previous), "Paste clipboard before"),
        ("R", PasteStyle::Replace, "Replace from clipboard"),
    ] {
        for (prefix, reg) in [
            ("", Specifier::Contextual),
            ("<Space>", Register::SelectionClipboard.into()),
        ] {
            let paste = InsertTextAction::Paste(style.clone(), reg, Count::Contextual);
            map(
                &format!("{prefix}{key}"),
                HelixStep::action(paste).effect(Effect::Paste).goto(Normal).hint(label),
            );
        }
    }
    for (key, op) in [
        ("~", EditAction::ChangeCase(Case::Toggle)),
        ("`", EditAction::ChangeCase(Case::Lower)),
        ("<A-`>", EditAction::ChangeCase(Case::Upper)),
        ("J", EditAction::Join(JoinStyle::NewSpace)),
        (">", EditAction::Indent(IndentChange::Increase(Count::Contextual))),
        ("<", EditAction::Indent(IndentChange::Decrease(Count::Contextual))),
    ] {
        map(key, HelixStep::action(edit(op, EditTarget::Selection)).goto(Normal));
    }
    map("u", HelixStep::action(HistoryAction::Undo(Count::Contextual)).goto(Normal));
    map("U", HelixStep::action(HistoryAction::Redo(Count::Contextual)).goto(Normal));
    map(".", HelixStep::action(Action::Repeat(RepeatType::EditSequence)));
    map("C", HelixStep::action(SelectionAction::Duplicate(Next, Count::Contextual)));
    map("<A-C>", HelixStep::action(SelectionAction::Duplicate(Previous, Count::Contextual)));
    map(",", HelixStep::action(CursorAction::Close(CursorCloseTarget::Followers)));
    map("<A-,>", HelixStep::action(CursorAction::Close(CursorCloseTarget::Leader)));
    map("(", HelixStep::action(CursorAction::Rotate(Previous, Count::Contextual)));
    map(")", HelixStep::action(CursorAction::Rotate(Next, Count::Contextual)));
    map(
        "<A-s>",
        HelixStep::action(SelectionAction::Split(
            SelectionSplitStyle::Lines,
            TargetShapeFilter::ALL,
        )),
    );
    map(
        "_",
        HelixStep::action(SelectionAction::Trim(
            SelectionBoundary::NonWhitespace,
            TargetShapeFilter::ALL,
        )),
    );
    map("<A-_>", HelixStep::action(SelectionAction::Join));
    for (key, label, op) in [
        (
            "s",
            "select:",
            SelectionAction::Split(
                SelectionSplitStyle::Regex(MatchAction::Keep),
                TargetShapeFilter::ALL,
            ),
        ),
        (
            "S",
            "split:",
            SelectionAction::Split(
                SelectionSplitStyle::Regex(MatchAction::Drop),
                TargetShapeFilter::ALL,
            ),
        ),
        ("K", "keep:", SelectionAction::Filter(MatchAction::Keep)),
        ("<A-K>", "remove:", SelectionAction::Filter(MatchAction::Drop)),
    ] {
        map(key, prompt(label, CommandType::Search, op.into()));
    }
    map(":", prompt(":", CommandType::Command, CommandAction::Execute(1.into()).into()));
    map(
        "*",
        HelixStep::action(Action::KeywordLookup(KeywordTarget::Selection))
            .effect(Effect::Search(Next)),
    );
    let search = |dir| {
        edit(EditAction::Motion, EditTarget::Search(SearchType::Regex, dir, Count::Contextual))
    };
    for (key, dir) in [("/", Next), ("?", Previous)] {
        map(
            key,
            prompt(key, CommandType::Search, search(MoveDirMod::Same)).effect(Effect::Search(dir)),
        );
    }
    map("n", HelixStep::action(search(MoveDirMod::Same)).effect(Effect::Extend));
    map("N", HelixStep::action(search(MoveDirMod::Flip)).effect(Effect::Extend));
    map(
        "q",
        HelixStep::action(MacroAction::ToggleRecording(
            Specifier::Contextual,
            Specifier::Contextual,
        )),
    );
    map("Q", HelixStep::action(MacroAction::Execute(Specifier::Contextual, Count::Contextual)));
    map("<C-Z>", HelixStep::action(Action::Suspend));
    map("<C-L>", HelixStep::action(Action::RedrawScreen));
    map(
        "<C-O>",
        HelixStep::action(Action::Jump(PositionList::JumpList, Previous, Count::Contextual)),
    );
    map(
        "<Tab>",
        HelixStep::action(Action::Jump(PositionList::JumpList, Next, Count::Contextual)),
    );
}

fn input_keys(machine: &mut Keybindings, send: bool) {
    let all = &[Normal, Select, Insert, Command];
    for (key, dir) in [("<Left>", Previous), ("<Right>", Next)] {
        bind(machine, all, key, motion(MoveType::Column(dir, false), Count::Contextual));
    }
    for (key, pos) in [
        ("<Home>", MovePosition::Beginning),
        ("<End>", MovePosition::End),
    ] {
        bind(machine, all, key, motion(MoveType::LinePos(pos), 0.into()));
    }
    for (key, dir) in [("<Up>", Previous), ("<Down>", Next)] {
        bind(
            machine,
            &[Normal, Select, Insert],
            key,
            motion(MoveType::Line(dir), Count::Contextual),
        );
        let recall = PromptAction::Recall(RecallFilter::PrefixMatch, dir, Count::Contextual);
        bind(machine, &[Command], key, HelixStep::action(recall));
    }
    for key in ["<Esc>", "<C-[>", "<C-C>"] {
        bind(
            machine,
            &[Insert],
            key,
            HelixStep::action(edit(EditAction::Motion, EditTarget::CurrentPosition)).goto(Normal),
        );
        bind(machine, &[Command], key, HelixStep::action(PromptAction::Abort(false)).goto(Normal));
    }
    bind(
        machine,
        &[Normal, Select, Command],
        "<Enter>",
        HelixStep::action(PromptAction::Submit).goto(Normal),
    );
    let enter = if send {
        PromptAction::Submit.into()
    } else {
        type_char('\n')
    };
    bind(machine, &[Insert], "<Enter>", HelixStep::action(enter));
    for key in ["<S-Enter>", "<C-J>", "<C-V><C-J>"] {
        bind(machine, &[Insert], key, HelixStep::action(type_char('\n')).hint("New line"));
    }
    for (key, dir) in [
        ("<BS>", Previous),
        ("<C-H>", Previous),
        ("<Del>", Next),
        ("<C-D>", Next),
    ] {
        let op = EditAction::Delete(Register::Blackhole.into(), Specifier::Contextual);
        bind(
            machine,
            &[Insert, Command],
            key,
            HelixStep::action(edit(op, MoveType::Column(dir, true).into())),
        );
    }
    for (key, target) in [
        ("<C-W>", MoveType::WordBegin(WordStyle::Little, Previous).into()),
        ("<C-U>", EditTarget::Motion(MoveType::LinePos(MovePosition::Beginning), 0.into())),
        ("<C-K>", EditTarget::Motion(MoveType::LinePos(MovePosition::End), 0.into())),
    ] {
        let op = EditAction::Delete(Register::Blackhole.into(), Specifier::Contextual);
        bind(machine, &[Insert, Command], key, HelixStep::action(edit(op, target)));
    }
    for (key, dir) in [("<C-Left>", Previous), ("<C-Right>", Next)] {
        bind(
            machine,
            &[Insert, Command],
            key,
            motion(MoveType::WordBegin(WordStyle::Little, dir), 1.into()),
        );
    }
    for (mode, key, dir) in [
        (Command, "<Tab>", Next),
        (Command, "<S-Tab>", Previous),
        (Insert, "<Tab>", Next),
        (Insert, "<S-Tab>", Previous),
        (Insert, "<C-N>", Next),
        (Insert, "<C-P>", Previous),
        (Insert, "<C-X>", Next),
    ] {
        let display = if matches!(key, "<Tab>" | "<S-Tab>") {
            CompletionDisplay::None
        } else {
            CompletionDisplay::List
        };
        let completion = EditorAction::Complete(
            CompletionStyle::List(dir, mode == Insert),
            CompletionType::Auto,
            display,
        );
        bind(machine, &[mode], key, HelixStep::action(completion));
    }
    let mut reg = keys("<C-R>");
    reg.push((EdgeRepeat::Once, EdgeEvent::Class(CommonKeyClass::Register)));
    for mode in [Command, Insert] {
        let paste = InsertTextAction::Paste(PasteStyle::Cursor, Specifier::Contextual, 1.into());
        hints::register(machine, mode, &reg, "Insert register");
        machine.add_mapping(mode, &reg, &HelixStep::action(paste));
    }
}

fn window_keys(machine: &mut Keybindings, axis: Axis, window_first: bool) {
    for mode in [Normal, Select] {
        let target = if mode == Normal {
            OpenTarget::Cursor(MATRIX_ID_WORD)
        } else {
            OpenTarget::Selection
        };
        let mut map = |seq: &str, act: ProgramAction, label| {
            bind(machine, &[mode], seq, HelixStep::action(act).goto(Normal).hint(label))
        };
        map("<Space>b", IambAction::Buffers.into(), "Open buffers");
        map("gf", WindowAction::Switch(target.clone(), OpenFlags::NONE).into(), "Open Matrix ID");
        for (key, dir) in [
            ("gn", Next),
            ("gp", Previous),
            ("<C-PageDown>", Next),
            ("<C-PageUp>", Previous),
        ] {
            map(
                key,
                TabAction::Focus(FocusChange::Direction1D(dir, Count::Contextual, true)).into(),
                if dir == Next {
                    "Next tab"
                } else {
                    "Previous tab"
                },
            );
        }
        for prefix in ["<C-W>", "<Space>w"].into_iter().chain(window_first.then_some("w")) {
            let mut window = |suffix: &str, act: WindowAction<IambInfo>, label| {
                map(&format!("{prefix}{suffix}"), act.into(), label)
            };
            for (key, dir, focus, move_pane) in [
                ("h", MoveDir2D::Left, "Focus left", "Move pane left"),
                ("j", MoveDir2D::Down, "Focus down", "Move pane down"),
                ("k", MoveDir2D::Up, "Focus up", "Move pane up"),
                ("l", MoveDir2D::Right, "Focus right", "Move pane right"),
            ] {
                window(
                    key,
                    WindowAction::Focus(FocusChange::Direction2D(dir, Count::Contextual)),
                    focus,
                );
                window(&key.to_uppercase(), WindowAction::MoveSide(dir), move_pane);
            }
            for key in ["w", "<C-W>"] {
                window(
                    key,
                    WindowAction::Focus(FocusChange::Direction1D(Next, Count::Contextual, true)),
                    "Next pane",
                );
            }
            for (key, split) in [("s", Axis::Horizontal), ("v", Axis::Vertical)] {
                window(
                    key,
                    WindowAction::Split(
                        OpenTarget::Current,
                        OpenFlags::NONE,
                        split,
                        Next,
                        1.into(),
                    ),
                    if key == "v" {
                        "Vertical split"
                    } else {
                        "Horizontal split"
                    },
                );
            }
            for key in ["f", "<C-F>"] {
                window(
                    key,
                    WindowAction::Split(target.clone(), OpenFlags::NONE, axis, Next, 1.into()),
                    "Split at Matrix ID",
                );
            }
            for key in ["q", "c"] {
                window(
                    key,
                    WindowAction::Close(
                        WindowTarget::Single(FocusChange::Current),
                        CloseFlags::QUIT,
                    ),
                    "Close pane",
                );
            }
            for key in ["z", "<C-Z>"] {
                window(key, WindowAction::ZoomToggle, "Toggle zoom");
            }
            for key in ["m", "<C-M>"] {
                map(
                    &format!("{prefix}{key}"),
                    IambAction::ToggleScrollbackFocus.into(),
                    "Draft / timeline",
                );
            }
        }
    }
}

impl InputBindings<TerminalKey, HelixStep> for ApplicationSettings {
    fn setup(&self, bindings: &mut Keybindings) {
        for (modes, keys) in &self.macros {
            for (Keys(input, _), Keys(_, run)) in keys {
                let step = HelixStep::action(MacroAction::Run(run.clone(), Count::Contextual));
                let input = input.iter().map(once).collect::<Vec<_>>();
                for mode in &modes.0 {
                    let label =
                        run.strip_suffix("<Enter>").filter(|s| s.starts_with(':')).unwrap_or(run);
                    hints::register(bindings, *mode, &input, label);
                    bindings.add_mapping(*mode, &input, &step);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use modalkit::editing::key::KeyManager;
    use modalkit::keybindings::BindingMachine;
    use modalkit_ratatui::cmdbar::CommandBarState;
    use modalkit_ratatui::textbox::TextBoxState;

    use crate::tests::{TEST_ROOM1_ID, mock_settings, mock_store};

    async fn compose(text: &str, input: &str) -> String {
        let mut store = mock_store().await;
        store.completer = Box::new(crate::completions::IambCompleter);
        let mut bindings = KeyManager::new(setup_keybindings(&store.application.settings.tunables));
        let id = IambBufferId::Room(TEST_ROOM1_ID.clone(), RoomView::Main, RoomFocus::MessageBar);
        let mut editor = TextBoxState::new(store.load_buffer(id));
        let mut bar = CommandBarState::new(&mut store);
        let mut focused = false;
        editor.set_text(text);
        for key in TerminalKey::from_macro_str(input).unwrap() {
            bindings.input_key(key);
            while let Some((action, ctx)) = bindings.pop() {
                match action {
                    Action::Macro(act) => {
                        bindings.macro_command(&act, &ctx, &mut store).unwrap();
                    },
                    Action::Repeat(seq) => bindings.repeat(seq, Some(ctx)),
                    Action::KeywordLookup(KeywordTarget::Selection) => {
                        selection::search_selection(&editor, &mut store);
                    },
                    Action::CommandBar(CommandBarAction::Focus(label, ty, next)) => {
                        bar.set_type(&label, ty, &next, &ctx);
                        focused = true;
                    },
                    Action::Editor(act) if focused => {
                        bar.editor_command(&act, &ctx, &mut store).unwrap();
                    },
                    Action::Prompt(act) if focused => {
                        for (next, ctx) in bar.prompt(&act, &ctx, &mut store).unwrap() {
                            match next {
                                Action::CommandBar(CommandBarAction::Unfocus) => focused = false,
                                Action::Editor(act) => {
                                    selection::composer_command(
                                        &mut editor,
                                        &act,
                                        &ctx,
                                        &mut store,
                                    )
                                    .unwrap();
                                },
                                _ => panic!("unexpected command: {next:?}"),
                            }
                        }
                    },
                    Action::Editor(act) => {
                        selection::composer_command(&mut editor, &act, &ctx, &mut store).unwrap();
                    },
                    Action::NoOp => {},
                    other => panic!("unexpected action: {other:?}"),
                }
            }
        }
        editor.get_text()
    }

    #[tokio::test]
    async fn mentions_respect_word_boundaries_and_existing_text() {
        assert_eq!(compose(", hi!", "i@us<Tab>").await, "[User 2][@user2:example.com], hi!\n");
        assert_eq!(compose("", "i[@us<C-N>").await, "[User 2][@user2:example.com]\n");
        for text in ["test@us", "https://example.com/@us", "@nobody", "пример@us"] {
            assert_eq!(compose(text, "A<Tab>").await, format!("{text}\t\n"));
        }
    }

    #[tokio::test]
    async fn slash_completion_preserves_body_and_literal_tabs() {
        assert_eq!(compose(" hello", "i/con<Tab>").await, "/confetti hello\n");
        assert_eq!(compose("", "i  /fir<Tab>Hi").await, "  /fireworks Hi\n");
        assert_eq!(compose("", "i/hea<C-N>Hi").await, "/hearts Hi\n");
        for text in [
            "",
            "hello /con",
            "https://",
            "/unknown",
            "/me /con",
            "/confetti ",
        ] {
            assert_eq!(compose(text, "A<Tab>").await, format!("{text}\t\n"));
        }
        assert_eq!(compose("", "iHello<C-J>/con<Tab>").await, "Hello\n/con\t\n");
    }

    #[tokio::test]
    async fn selection_first() {
        assert_eq!(compose("one two", "wd").await, "two\n");
        assert_eq!(compose("one two three", "wwd").await, "one three\n");
        assert_eq!(compose("one two three", "2wd").await, "one three\n");
        assert_eq!(compose("one two three", "v2wd").await, "three\n");
        assert_eq!(compose("one two three", "eed").await, "one three\n");
        assert_eq!(compose("one two three", "4lbd").await, "two three\n");
        assert_eq!(compose("one two three", "mawd").await, "two three\n");
        assert_eq!(compose("one two three", "wyd").await, "two three\n");
        assert_eq!(compose("one two three", "wyp").await, "one one two three\n");
        assert_eq!(compose("one two three", "wdwd").await, "three\n");
        assert_eq!(compose("one two three", "wwdd").await, "one hree\n");
        assert_eq!(compose("one two", "wwd").await, "one \n");
        assert_eq!(compose("one two", "d").await, "ne two\n");
        assert_eq!(compose("one two", "ecnew<Esc>").await, "new two\n");
        assert_eq!(compose("abc.def", "wwd").await, "abcdef\n");
        assert_eq!(compose("a.b!", "wwd").await, "a.!\n");
        assert_eq!(compose("abc.def ghi", "Wd").await, "ghi\n");
        assert_eq!(compose("one  two", "3lwd").await, "onetwo\n");
        assert_eq!(compose("one\ntwo", "eed").await, "one\n\n");
        assert_eq!(compose("one\ntwo", "jbd").await, "\ntwo\n");
        assert_eq!(compose("one", "wwd").await, "one\n");
        assert_eq!(compose("е\u{301}ж мир", "wd").await, "мир\n");
    }

    #[tokio::test]
    async fn select_mode_and_objects() {
        assert_eq!(compose("abcde", "vlld").await, "de\n");
        assert_eq!(compose("abcde", "vll<Esc>d").await, "de\n");
        assert_eq!(compose("abcde", "vll;d").await, "abde\n");
        assert_eq!(compose("привет мир", "miwchello<Esc>").await, "hello мир\n");
        assert_eq!(compose("abcde", "fcd").await, "de\n");
        assert_eq!(compose("abcde", "tcd").await, "cde\n");
        assert_eq!(compose("abcde", "vllr!").await, "!!!de\n");
        assert_eq!(compose("a(bc)d", "2lmi(d").await, "a()d\n");
        assert_eq!(compose("a(bc)d", "2lma(d").await, "ad\n");
        assert_eq!(compose("a.b acb a.b", "vll<Esc>*nd").await, "a.b acb \n");
        assert_eq!(compose("a.b.c", "f.<A-.>d").await, "ac\n");
    }

    #[tokio::test]
    async fn lines_and_cursors() {
        assert_eq!(compose("a\nb\nc", "xd").await, "b\nc\n");
        assert_eq!(compose("a\nb\nc", "xxd").await, "c\n");
        assert_eq!(compose("a\nb\nc", "2xd").await, "c\n");
        assert_eq!(compose("abc\ndef", "vgld").await, "\ndef\n");
        assert_eq!(compose("abc\n  def", "ged").await, "abc\n def\n");
        assert_eq!(compose("abc\ndef\nghi", "2ggd").await, "abc\nef\nghi\n");
        assert_eq!(compose("a\nb\nc", "%cnew<Esc>").await, "new\n");
        assert_eq!(compose("abc\ndef", "Ci!<Esc>").await, "!abc\n!def\n");
        assert_eq!(compose("abc\ndef", "C,i!<Esc>").await, "!abc\ndef\n");
        assert_eq!(compose("one two\na b", "Cwd").await, "two\nb\n");
        assert_eq!(compose("foo and foo", "%sfoo<Enter>cbar<Esc>").await, "bar and bar\n");
        assert_eq!(compose("foo and foo", "/and<Enter>d").await, "foo  foo\n");
    }

    #[tokio::test]
    async fn insert_paste_and_undo() {
        assert_eq!(compose("", "ihello<BS>o<S-Enter>world<Esc>").await, "hello\nworld\n");
        assert_eq!(compose("ab", "a!<Esc>A?<Esc>").await, "a!b?\n");
        assert_eq!(compose("ab", "ydP").await, "ab\n");
        assert_eq!(compose("ab", "du").await, "ab\n");
        assert_eq!(compose("ab", "duU").await, "b\n");
        assert_eq!(compose("abc", "\"aygl\"ap").await, "abca\n");
        assert_eq!(compose("ab", "iабв<C-W>ж<Esc>").await, "жab\n");
        assert_eq!(compose("one two three", "qwdqQ").await, "three\n");
        assert_eq!(compose("abc", "i!<Esc>gl.").await, "!ab!c\n");
    }

    #[test]
    fn commands_and_sending() {
        let mut settings = mock_settings();
        for send in [true, false] {
            settings.tunables.send_on_enter = send;
            let mut machine = setup_keybindings(&settings.tunables);
            let actions: Vec<_> = machine
                .execute_macro(":call<Enter>i<Enter>", 1)
                .unwrap()
                .map(|(a, _)| a)
                .collect();
            assert!(matches!(
                actions[0],
                Action::CommandBar(CommandBarAction::Focus(_, CommandType::Command, _))
            ));
            assert_eq!(
                actions
                    .iter()
                    .filter(|a| **a == Action::Prompt(PromptAction::Submit))
                    .count(),
                if send { 2 } else { 1 }
            );
            assert_eq!(machine.mode(), Insert);
            assert_eq!(machine.get_cursor_hint().get_insert_style(), Some(InsertStyle::Insert));
            machine.reset_mode();
            assert_eq!(machine.mode(), Normal);
            assert!(machine.get_cursor_hint().get_insert_style().is_none());
        }
    }
}
