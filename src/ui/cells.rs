//! Spreadsheet-style editing of one table cell: a text field that keeps the
//! keyboard on Tab, Enter and Escape so the table can move to the next cell,
//! with an optional list of choices (categories, accounts) that filters as
//! you type.

use chrono::{Datelike, NaiveDate};
use egui::{Key, Modifiers, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Col {
    Date,
    Amount,
    Counterparty,
    Category,
    Account,
    Note,
}

pub const COLS: [Col; 6] = [
    Col::Date,
    Col::Amount,
    Col::Counterparty,
    Col::Category,
    Col::Account,
    Col::Note,
];

impl Col {
    pub fn index(self) -> usize {
        COLS.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// Where to go after a cell is committed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// Stop editing (clicked elsewhere).
    Stay,
    Next,
    Prev,
    Down,
    Up,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Editing,
    Commit(String, Move),
    Cancel,
}

pub struct CellEdit {
    pub tx: i64,
    pub col: Col,
    pub text: String,
    /// The value when editing started, to skip saving when nothing changed.
    pub original: String,
    /// The text as the cell opened (may be a suggestion). While the text is
    /// still this, the choice list shows every option.
    untouched: String,
    /// The arrow keys moved the highlight in the choice list.
    moved: bool,
    highlight: usize,
    frames: u32,
    popup: Option<egui::Rect>,
}

impl CellEdit {
    pub fn new(tx: i64, col: Col, text: String) -> Self {
        Self {
            tx,
            col,
            original: text.clone(),
            moved: false,
            untouched: text.clone(),
            text,
            highlight: 0,
            frames: 0,
            popup: None,
        }
    }

    /// Open with `text` filled in (e.g. a suggestion) while the stored value stays as it was.
    pub fn prefill(&mut self, text: String) {
        self.untouched = text.clone();
        self.text = text;
    }
}

/// Choices that match what was typed. Everything while the text is still
/// the original value, so you can browse with the arrow keys.
pub fn filter_choices<'a>(choices: &'a [String], text: &str, original: &str) -> Vec<&'a String> {
    let needle = text.trim().to_lowercase();
    if needle.is_empty() || text == original {
        return choices.iter().collect();
    }
    let mut starts: Vec<&String> = Vec::new();
    let mut contains: Vec<&String> = Vec::new();
    for c in choices {
        let l = c.to_lowercase();
        if l.starts_with(&needle) {
            starts.push(c);
        } else if l.contains(&needle) {
            contains.push(c);
        }
    }
    starts.extend(contains);
    starts
}

/// The name to offer as a new choice: what was typed, unless it is empty or
/// already exists (ignoring case).
pub fn new_choice<'a>(existing: impl IntoIterator<Item = &'a str>, text: &str) -> Option<String> {
    let name = text.trim();
    let lower = name.to_lowercase();
    let exists = existing.into_iter().any(|e| e.to_lowercase() == lower);
    (!name.is_empty() && !exists).then(|| name.to_owned())
}

/// Label of the "create this" row under a list of choices.
pub fn new_choice_label(name: &str) -> RichText {
    RichText::new(format!("➕ Create \"{name}\"")).strong()
}

/// Draw the editor in the current cell.
pub fn show(ui: &mut Ui, edit: &mut CellEdit, choices: Option<&[String]>) -> Outcome {
    let id = ui.make_persistent_id(("cell_edit", edit.tx, edit.col));
    let focused = ui.memory(|m| m.has_focus(id));
    let filtered: Vec<String> = choices
        .map(|c| {
            filter_choices(c, &edit.text, &edit.untouched)
                .into_iter()
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if !edit.moved
        && edit.text == edit.untouched
        && let Some(p) = filtered.iter().position(|c| *c == edit.text)
    {
        edit.highlight = p;
    }
    // Offered as the last row, after the choices that match.
    let new = choices
        .filter(|_| edit.text != edit.untouched)
        .and_then(|c| new_choice(c.iter().map(String::as_str), &edit.text));
    let options = filtered.len() + usize::from(new.is_some());
    edit.highlight = edit.highlight.min(options.saturating_sub(1));

    // Keys are taken before the text field sees them.
    let mut outcome = Outcome::Editing;
    if focused {
        let take = |ui: &mut Ui, m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        let pick = |edit: &CellEdit| -> String {
            if choices.is_some()
                && !filtered.is_empty()
                && (edit.moved || edit.text != edit.untouched)
            {
                if !edit.moved
                    && filtered
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(edit.text.trim()))
                {
                    return edit.text.trim().to_owned();
                }
                // Past the matches is the "create" row: keep what was typed.
                if let Some(c) = filtered.get(edit.highlight) {
                    return c.clone();
                }
            }
            edit.text.clone()
        };
        if take(ui, Modifiers::NONE, Key::Escape) {
            outcome = Outcome::Cancel;
        } else if take(ui, Modifiers::SHIFT, Key::Tab) {
            outcome = Outcome::Commit(pick(edit), Move::Prev);
        } else if take(ui, Modifiers::NONE, Key::Tab) {
            outcome = Outcome::Commit(pick(edit), Move::Next);
        } else if take(ui, Modifiers::SHIFT, Key::Enter) {
            outcome = Outcome::Commit(pick(edit), Move::Up);
        } else if take(ui, Modifiers::NONE, Key::Enter) {
            outcome = Outcome::Commit(pick(edit), Move::Down);
        } else if choices.is_some() && take(ui, Modifiers::NONE, Key::ArrowDown) {
            edit.highlight = (edit.highlight + 1).min(options.saturating_sub(1));
            edit.moved = true;
        } else if choices.is_some() && take(ui, Modifiers::NONE, Key::ArrowUp) {
            edit.highlight = edit.highlight.saturating_sub(1);
            edit.moved = true;
        }
    }
    if outcome != Outcome::Editing {
        return outcome;
    }

    let before = edit.text.clone();
    let response = ui.add(
        egui::TextEdit::singleline(&mut edit.text)
            .id(id)
            .desired_width(ui.available_width())
            .return_key(None)
            .event_filter(egui::EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            }),
    );
    if edit.text != before {
        edit.highlight = 0;
        edit.moved = false;
    }
    if edit.frames == 0 {
        response.request_focus();
        // Select everything so typing replaces the value, like a spreadsheet.
        if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), id) {
            let n = edit.text.chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(n),
                )));
            state.store(ui.ctx(), id);
        }
    }
    if edit.frames == 0 {
        // Draw again right away so focus and the list settle without waiting for the mouse.
        ui.ctx().request_repaint();
    }
    edit.frames += 1;

    // Choice list under the cell.
    let mut clicked_choice = None;
    if options > 0 {
        let area = egui::Area::new(id.with("choices"))
            .order(egui::Order::Foreground)
            .fixed_pos(response.rect.left_bottom() + egui::vec2(0.0, 2.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(response.rect.width().max(160.0));
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (i, c) in filtered.iter().enumerate() {
                                let selected = i == edit.highlight;
                                let r = ui.selectable_label(selected, RichText::new(c));
                                if selected {
                                    r.scroll_to_me(None);
                                }
                                if r.clicked() {
                                    clicked_choice = Some(c.clone());
                                }
                            }
                            if let Some(name) = &new {
                                if !filtered.is_empty() {
                                    ui.separator();
                                }
                                let selected = edit.highlight == filtered.len();
                                let r = ui.selectable_label(selected, new_choice_label(name));
                                if selected {
                                    r.scroll_to_me(None);
                                }
                                if r.clicked() {
                                    clicked_choice = Some(name.clone());
                                }
                            }
                        });
                });
            });
        edit.popup = Some(area.response.rect);
    } else {
        edit.popup = None;
    }
    if let Some(c) = clicked_choice {
        return Outcome::Commit(c, Move::Stay);
    }

    if edit.frames > 1 && !response.has_focus() {
        // Clicking in the choice list takes focus first; wait for its click.
        let over_popup = edit
            .popup
            .zip(ui.ctx().pointer_latest_pos())
            .is_some_and(|(r, p)| r.contains(p));
        if over_popup && ui.input(|i| i.pointer.any_down()) {
            response.request_focus();
            return Outcome::Editing;
        }
        return Outcome::Commit(edit.text.clone(), Move::Stay);
    }
    Outcome::Editing
}

/// Parse a typed date: `5-11-2026`, `05-11`, `5/11/26`, `2026-11-05`.
/// A missing year is taken from `reference`.
pub fn parse_date(text: &str, reference: NaiveDate) -> Option<NaiveDate> {
    let t = text.trim();
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return Some(d);
    }
    let parts: Vec<&str> = t
        .split(['-', '/', '.', ' '])
        .filter(|p| !p.is_empty())
        .collect();
    let num = |s: &str| s.parse::<u32>().ok();
    let (day, month, year) = match parts.as_slice() {
        [d] => (num(d)?, reference.month(), reference.year()),
        [d, m] => (num(d)?, num(m)?, reference.year()),
        [d, m, y] => {
            let y: i32 = y.parse().ok()?;
            (num(d)?, num(m)?, if y < 100 { 2000 + y } else { y })
        }
        _ => return None,
    };
    NaiveDate::from_ymd_opt(year, month, day)
}

/// Apply a typed amount. Without an explicit `+` or `-` the sign of the
/// existing amount is kept, so typing `12,50` over an expense stays an expense.
pub fn parse_amount_keep_sign(text: &str, previous: i64) -> Option<i64> {
    let t = text.trim();
    let explicit = t.starts_with('+') || t.starts_with('-');
    let value = crate::money::parse_amount(t)?;
    Some(if explicit || previous >= 0 {
        value
    } else {
        -value.abs()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn dates() {
        let r = d(2026, 11, 20);
        assert_eq!(parse_date("5-11-2026", r), Some(d(2026, 11, 5)));
        assert_eq!(parse_date("05-10", r), Some(d(2026, 10, 5)));
        assert_eq!(parse_date("3", r), Some(d(2026, 11, 3)));
        assert_eq!(parse_date("1/2/25", r), Some(d(2025, 2, 1)));
        assert_eq!(parse_date("2026-12-01", r), Some(d(2026, 12, 1)));
        assert_eq!(parse_date("31-02-2026", r), None);
        assert_eq!(parse_date("x", r), None);
    }

    #[test]
    fn amounts_keep_sign() {
        assert_eq!(parse_amount_keep_sign("12,50", -100), Some(-1250));
        assert_eq!(parse_amount_keep_sign("+12,50", -100), Some(1250));
        assert_eq!(parse_amount_keep_sign("12,50", 100), Some(1250));
        assert_eq!(parse_amount_keep_sign("-3", 100), Some(-300));
        assert_eq!(parse_amount_keep_sign("abc", 100), None);
    }

    #[test]
    fn new_choice_only_for_unknown_names() {
        let c = ["Huis & Tuin", "Café"];
        assert_eq!(new_choice(c, " Huis "), Some("Huis".to_owned()));
        assert_eq!(new_choice(c, "huis & tuin"), None);
        assert_eq!(new_choice(c, "CAFÉ"), None);
        assert_eq!(new_choice(c, "  "), None);
    }

    #[test]
    fn choices_filter_by_prefix_first() {
        let c: Vec<String> = ["Boodschappen", "Huis & Tuin", "Huishouden", "Kids"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(filter_choices(&c, "hu", "").len(), 2);
        assert_eq!(filter_choices(&c, "tuin", "")[0], "Huis & Tuin");
        assert_eq!(
            filter_choices(&c, "Kids", "Kids").len(),
            4,
            "untouched value shows everything"
        );
        assert_eq!(
            filter_choices(&c, "s", "")[0],
            "Boodschappen",
            "contains after prefix"
        );
    }
}
