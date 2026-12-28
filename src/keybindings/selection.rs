//! Helix motions whose ranges differ from the inclusive ranges in modalkit.

use modalkit::actions::{CursorAction, SelectionAction};
use modalkit::editing::cursor::{Cursor, CursorGroup, CursorState};
use modalkit_ratatui::textbox::TextBoxState;

use crate::prelude::*;

pub fn search_selection(window: &impl WindowOps<IambInfo>, store: &mut ProgramStore) {
    if let Some(text) = window.get_selected_word() {
        store.registers.set_last_search(regex::escape(&text));
    }
}

/// Only the composer interprets searches as text selections. In lists and in the
/// timeline the same action still moves to the matching item.
pub fn composer_command(
    editor: &mut TextBoxState<IambInfo>,
    act: &EditorAction,
    ctx: &ProgramContext,
    store: &mut ProgramStore,
) -> EditResult<EditInfo, IambInfo> {
    match act {
        EditorAction::Complete(CompletionStyle::List(dir, _), CompletionType::Auto, display) => {
            if crate::completions::composer_menu_active(editor, &mut store.application) {
                // The live grid renders this list instead of modalkit's generic popup.
                let complete = EditorAction::Complete(
                    CompletionStyle::List(*dir, false),
                    CompletionType::Auto,
                    CompletionDisplay::None,
                );
                editor.editor_command(&complete, ctx, store)
            } else if matches!(display, CompletionDisplay::None) {
                // Tab remains literal outside live menus; Shift-Tab does nothing.
                if *dir == MoveDir1D::Previous {
                    return Ok(None);
                }
                let tab = InsertTextAction::Type(
                    Char::Single('\t').into(),
                    MoveDir1D::Previous,
                    1.into(),
                );
                editor.editor_command(&tab.into(), ctx, store)
            } else {
                editor.editor_command(act, ctx, store)
            }
        },
        EditorAction::Edit(op, EditTarget::Motion(MoveType::LinePos(MovePosition::End), _))
            if ctx.resolve(op).is_motion() && ctx.get_insert_style().is_none() =>
        {
            // `gl` stops on the last character; `A` and Insert-mode End
            // still use the insertion point after it.
            map_selections(editor, ctx, store, |state, text| {
                let line = state.cursor().y;
                let end = Cursor::new(line, text.get_columns(line).saturating_sub(1));
                *state = if ctx.get_target_shape().is_some() {
                    CursorState::Selection(end, state.anchor().clone(), TargetShape::CharWise)
                } else {
                    CursorState::Location(end)
                };
            })
        },
        EditorAction::Edit(op, EditTarget::Motion(MoveType::BufferPos(pos), _))
            if ctx.resolve(op).is_motion() =>
        {
            // Preserve the jump list, but land at column zero even on indented lines.
            if *pos == MovePosition::Beginning && ctx.get_count().is_some() {
                let line = EditTarget::Motion(MoveType::BufferLineOffset, Count::Contextual);
                editor.editor_command(&EditorAction::Edit(op.clone(), line), ctx, store)?;
            } else {
                editor.editor_command(act, ctx, store)?;
            }
            let start = EditTarget::Motion(MoveType::LinePos(MovePosition::Beginning), 0.into());
            editor.editor_command(&EditorAction::Edit(op.clone(), start), ctx, store)
        },
        EditorAction::Edit(op, target @ EditTarget::Search(SearchType::Regex, ..))
            if ctx.resolve(op).is_motion() && ctx.get_target_shape().is_none() =>
        {
            let select = SelectionAction::Resize(SelectionResizeStyle::Object, target.clone());
            editor.editor_command(&select.into(), ctx, store)
        },
        EditorAction::Selection(SelectionAction::Resize(style, target)) => {
            let extend = *style == SelectionResizeStyle::Extend;
            match target {
                EditTarget::Motion(
                    mv @ (MoveType::WordBegin(..) | MoveType::WordEnd(..)),
                    count,
                ) => {
                    let words = Words::new(
                        &editor.get(),
                        matches!(
                            mv,
                            MoveType::WordBegin(WordStyle::Big, _) |
                                MoveType::WordEnd(WordStyle::Big, _)
                        ),
                    );
                    let count = ctx.resolve(count);
                    map_selections(editor, ctx, store, |state, text| {
                        words.motion(state, text, mv, count, extend);
                    })
                },
                EditTarget::Range(RangeType::Word(style), around, _) => {
                    let words = Words::new(&editor.get(), *style == WordStyle::Big);
                    map_selections(editor, ctx, store, |state, text| {
                        words.object(state, text, *around);
                    })
                },
                EditTarget::Range(RangeType::Line, _, count) => {
                    let count = ctx.resolve(count);
                    map_selections(editor, ctx, store, |state, text| {
                        let first = state.start().y;
                        let last = state.end().y;
                        let extra = usize::from(state.shape() == TargetShape::LineWise);
                        let last = last
                            .saturating_add(count.saturating_sub(1))
                            .saturating_add(extra)
                            .min(text.last().y);
                        *state = CursorState::Selection(
                            Cursor::new(last, text.get_columns(last)),
                            Cursor::new(first, 0),
                            TargetShape::LineWise,
                        );
                    })
                },
                _ => editor.editor_command(act, ctx, store),
            }
        },
        _ => editor.editor_command(act, ctx, store),
    }
}

/// TextBoxState keeps its group ID private. Use the cursor save/restore API
/// with a temporary cursor store, so no user mark or register is overwritten.
fn map_selections(
    editor: &mut TextBoxState<IambInfo>,
    ctx: &ProgramContext,
    store: &mut ProgramStore,
    mut update: impl FnMut(&mut CursorState, &EditRope),
) -> EditResult<EditInfo, IambInfo> {
    let reg = Register::UnnamedCursorGroup;
    let id = editor.buffer().read().unwrap().id();
    let replace = CursorGroupCombineStyle::Replace;
    let save = CursorAction::Save(reg.clone().into(), replace.clone());
    let restore = CursorAction::Restore(reg.clone().into(), replace);
    let cursors = std::mem::take(&mut store.cursors);
    let result = (|| {
        store.cursors.set_group(id.clone(), reg.clone(), CursorGroup::default())?;
        editor.editor_command(&save.into(), ctx, store)?;
        let mut group = store.cursors.get_group(id.clone(), &reg)?;
        let text = editor.get();
        for state in group.iter_mut() {
            update(state, &text);
        }
        group.merge();
        store.cursors.set_group(id, reg, group)?;
        editor.editor_command(&restore.into(), ctx, store)
    })();
    store.cursors = cursors;
    result
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Word,
    Punctuation,
    Space,
    Newline,
}

struct Words(Vec<Kind>);

impl Words {
    fn new(text: &EditRope, big: bool) -> Self {
        // Cursor offsets count Unicode scalar values. Keep combining marks
        // and joined emoji in the same class as their grapheme's first char.
        let mut kinds = Vec::with_capacity(text.len());
        for grapheme in text.to_string().graphemes(true) {
            let kind = match grapheme.chars().next().unwrap() {
                '\n' | '\r' => Kind::Newline,
                c if c.is_whitespace() => Kind::Space,
                c if big || c.is_alphanumeric() || c == '_' => Kind::Word,
                _ => Kind::Punctuation,
            };
            kinds.extend(std::iter::repeat_n(kind, grapheme.chars().count()));
        }
        Self(kinds)
    }

    fn start(&self, mut i: usize) -> usize {
        while i > 0 && self.0[i - 1] == self.0[i] {
            i -= 1;
        }
        i
    }

    fn end(&self, mut i: usize) -> usize {
        while i + 1 < self.0.len() && self.0[i + 1] == self.0[i] {
            i += 1;
        }
        i
    }

    fn object(&self, state: &mut CursorState, text: &EditRope, around: bool) {
        let i = usize::from(text.cursor_to_offset(state.cursor())).min(self.0.len() - 1);
        let mut start = self.start(i);
        let mut end = self.end(i);
        if around && self.0.get(end + 1) == Some(&Kind::Space) {
            end = self.end(end + 1);
        } else if around && start > 0 && self.0[start - 1] == Kind::Space {
            start = self.start(start - 1);
        }
        *state = CursorState::Selection(
            text.offset_to_cursor(end.into()),
            text.offset_to_cursor(start.into()),
            TargetShape::CharWise,
        );
    }

    fn motion(
        &self,
        state: &mut CursorState,
        text: &EditRope,
        mv: &MoveType,
        count: usize,
        extend: bool,
    ) {
        let last = self.0.len().saturating_sub(1);
        let mut head = usize::from(text.cursor_to_offset(state.cursor())).min(last);
        let mut anchor = usize::from(text.cursor_to_offset(state.anchor()));
        // The head is inclusive, so compare the characters on either side
        // of the next boundary even for a one-character selection.
        for _ in 0..count {
            let (from, to) = match mv {
                MoveType::WordBegin(_, MoveDir1D::Previous) => {
                    if head == 0 {
                        break;
                    }
                    let mut from = head;
                    if self.0[head - 1] == Kind::Newline ||
                        (self.0[head] != Kind::Space && self.0[head - 1] != self.0[head])
                    {
                        from -= 1;
                    }
                    while from > 0 && self.0[from] == Kind::Newline {
                        from -= 1;
                    }
                    let mut i = from;
                    while i > 0 && self.0[i] == Kind::Space && self.0[i - 1] != Kind::Newline {
                        i -= 1;
                    }
                    (from, self.start(i))
                },
                MoveType::WordBegin(_, MoveDir1D::Next) | MoveType::WordEnd(_, MoveDir1D::Next) => {
                    if head >= last {
                        break;
                    }
                    // `w` attaches whitespace to the preceding word; `e`
                    // attaches it to the following word. Never swallow a line break.
                    let trailing = matches!(mv, MoveType::WordBegin(..));
                    let mut from = head;
                    let space_side = if trailing { head + 1 } else { head };
                    if self.0[head + 1] == Kind::Newline ||
                        (self.0[head] != self.0[head + 1] && self.0[space_side] != Kind::Space)
                    {
                        from += 1;
                    }
                    while from < last && self.0[from] == Kind::Newline {
                        from += 1;
                    }
                    let mut end = self.end(from);
                    if end < last &&
                        self.0[end + 1] != Kind::Newline &&
                        self.0[if trailing { end + 1 } else { end }] == Kind::Space
                    {
                        end = self.end(end + 1);
                    }
                    (from, end)
                },
                _ => break,
            };
            if !extend {
                anchor = from;
            }
            head = to;
        }
        *state = CursorState::Selection(
            text.offset_to_cursor(head.into()),
            text.offset_to_cursor(anchor.into()),
            TargetShape::CharWise,
        );
    }
}
