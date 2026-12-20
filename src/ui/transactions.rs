use chrono::{Local, NaiveDate};
use egui::{RichText, Ui};
use egui_extras::{Column, TableBuilder};

use crate::app::{Action, App, CategoryFilter};
use crate::categorize::words;
use crate::model::{Id, NewTransaction, Period, Transaction, YearMonth};
use crate::money;
use crate::ui::cells::{self, COLS, CellEdit, Col, Move, Outcome};
use crate::ui::{
    WARN, amount_text, category_color, category_name, category_picker, date_picker, period_picker,
};

pub struct State {
    pub period: Period,
    pub category: CategoryFilter,
    pub account: Option<Id>,
    pub search: String,
    /// Picking a category for one transaction also sets it on other
    /// uncategorized transactions from the same counterparty.
    pub apply_to_same: bool,
    editor: Option<Editor>,
    confirm_delete: Option<Id>,
    today: YearMonth,
    /// The cell being edited in place.
    cell: Option<CellEdit>,
    /// Row with keyboard selection.
    selected: Option<Id>,
    /// Scroll this row into view on the next frame.
    scroll_to: Option<Id>,
    /// Put the cursor in the search box on the next frame.
    pub focus_search: bool,
}

impl State {
    pub fn new(today: YearMonth) -> Self {
        Self {
            period: Period::Month(today),
            category: CategoryFilter::All,
            account: None,
            search: String::new(),
            apply_to_same: true,
            editor: None,
            confirm_delete: None,
            today,
            cell: None,
            selected: None,
            scroll_to: None,
            focus_search: false,
        }
    }

    /// A dialog is open, so global shortcuts should stay out of its way.
    pub fn modal_open(&self) -> bool {
        self.editor.is_some() || self.confirm_delete.is_some()
    }

    pub fn show(&mut self, period: Period, category: CategoryFilter, search: String) {
        self.period = period;
        self.category = category;
        self.search = search;
        self.account = None;
    }
}

struct Editor {
    id: Option<Id>,
    date: NaiveDate,
    amount: String,
    is_expense: bool,
    counterparty: String,
    description: String,
    category: Option<Id>,
    category_touched: bool,
    account: Option<Id>,
    note: String,
    counter_iban: String,
    import_key: Option<String>,
    make_rule: bool,
    rule_pattern: String,
    error: Option<String>,
    focused: bool,
}

/// Open the dialog for a new transaction.
pub fn open_new(app: &mut App) {
    // Default to the account used most recently.
    let account = app
        .transactions
        .account
        .or_else(|| app.txs.iter().find_map(|t| t.account_id));
    app.transactions.cell = None;
    app.transactions.editor = Some(Editor::new(account));
}

/// Open the dialog for a new transaction filled in like the selected one, dated today.
fn open_duplicate(app: &mut App, id: Id) {
    if let Some(tx) = app.txs.iter().find(|t| t.id == id) {
        let mut ed = Editor::edit(tx);
        ed.id = None;
        ed.import_key = None;
        ed.counter_iban.clear();
        ed.date = Local::now().date_naive();
        app.transactions.cell = None;
        app.transactions.editor = Some(ed);
    }
}

impl Editor {
    fn new(account: Option<Id>) -> Self {
        Self {
            id: None,
            date: Local::now().date_naive(),
            amount: String::new(),
            is_expense: true,
            counterparty: String::new(),
            description: String::new(),
            category: None,
            category_touched: false,
            account,
            note: String::new(),
            counter_iban: String::new(),
            import_key: None,
            make_rule: false,
            rule_pattern: String::new(),
            error: None,
            focused: false,
        }
    }

    fn edit(tx: &Transaction) -> Self {
        Self {
            id: Some(tx.id),
            date: tx.date,
            amount: money::format_edit(tx.amount.abs()),
            is_expense: tx.amount < 0,
            counterparty: tx.counterparty.clone(),
            description: tx.description.clone(),
            category: tx.category_id,
            category_touched: true,
            account: tx.account_id,
            note: tx.note.clone(),
            counter_iban: tx.counter_iban.clone(),
            import_key: tx.import_key.clone(),
            make_rule: false,
            rule_pattern: words(&tx.counterparty).first().cloned().unwrap_or_default(),
            error: None,
            focused: false,
        }
    }
}

fn matches(app: &App, tx: &Transaction, needle: &str) -> bool {
    let st = &app.transactions;
    if !st.period.contains(tx.date) {
        return false;
    }
    match st.category {
        CategoryFilter::All => {}
        CategoryFilter::Uncategorized if tx.category_id.is_some() => return false,
        CategoryFilter::Only(id) if tx.category_id != Some(id) => return false,
        _ => {}
    }
    if st.account.is_some() && tx.account_id != st.account {
        return false;
    }
    if needle.is_empty() {
        return true;
    }
    let amount = money::format_edit(tx.amount.abs());
    tx.counterparty.to_lowercase().contains(needle)
        || tx.description.to_lowercase().contains(needle)
        || tx.note.to_lowercase().contains(needle)
        || amount.contains(needle)
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let latest = app
        .latest_month()
        .unwrap_or(app.transactions.today)
        .max(app.transactions.today);
    filters(app, ui, latest);

    let needle = app.transactions.search.trim().to_lowercase();
    let rows: Vec<usize> = (0..app.txs.len())
        .filter(|&i| matches(app, &app.txs[i], &needle))
        .collect();
    let total: i64 = rows.iter().map(|&i| app.txs[i].amount).sum();
    let uncategorized = rows
        .iter()
        .filter(|&&i| app.txs[i].category_id.is_none())
        .count();

    ui.horizontal(|ui| {
        ui.label(format!("{} transactions", rows.len()));
        ui.label("·");
        ui.label("total");
        ui.label(amount_text(total));
        if uncategorized > 0 {
            ui.label("·");
            ui.label(RichText::new(format!("{uncategorized} without category")).color(WARN));
            if !matches!(app.transactions.category, CategoryFilter::Uncategorized)
                && ui.small_button("Show only those").clicked()
            {
                app.transactions.category = CategoryFilter::Uncategorized;
            }
            if ui.small_button("Fill in automatically").on_hover_text("Use your rules and earlier choices for the same counterparty").clicked() {
                app.push(Action::AutoCategorize);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.checkbox(&mut app.transactions.apply_to_same, "Apply category to same counterparty")
                .on_hover_text("When you pick a category, other uncategorized transactions from the same counterparty get it too");
        });
    });
    ui.separator();

    table(app, ui, &rows);
    editor_window(app, ui.ctx());
    delete_confirmation(app, ui.ctx());
}

fn filters(app: &mut App, ui: &mut Ui, latest: YearMonth) {
    ui.horizontal_wrapped(|ui| {
        period_picker(ui, &mut app.transactions.period, latest, true);
        ui.separator();
        let search = ui.add(
            egui::TextEdit::singleline(&mut app.transactions.search)
                .hint_text("🔍 Search name, description, note or amount")
                .desired_width(260.0),
        );
        if std::mem::take(&mut app.transactions.focus_search) {
            search.request_focus();
        }
        search.on_hover_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::F,
        )));
        if !app.transactions.search.is_empty()
            && ui.small_button("✖").on_hover_text("Clear search").clicked()
        {
            app.transactions.search.clear();
        }
        ui.separator();

        let cat_label = match app.transactions.category {
            CategoryFilter::All => "All categories".to_owned(),
            CategoryFilter::Uncategorized => "Uncategorized".to_owned(),
            CategoryFilter::Only(id) => category_name(&app.cats, Some(id)),
        };
        egui::ComboBox::from_id_salt("cat_filter")
            .selected_text(cat_label)
            .height(400.0)
            .show_ui(ui, |ui| {
                let f = &mut app.transactions.category;
                ui.selectable_value(f, CategoryFilter::All, "All categories");
                ui.selectable_value(
                    f,
                    CategoryFilter::Uncategorized,
                    RichText::new("Uncategorized").italics(),
                );
                ui.separator();
                for c in &app.cats {
                    ui.selectable_value(f, CategoryFilter::Only(c.id), &c.name);
                }
            });
        let acc_label = app
            .transactions
            .account
            .map(|a| app.account_name(Some(a)))
            .unwrap_or_else(|| "All accounts".into());
        egui::ComboBox::from_id_salt("acc_filter")
            .selected_text(acc_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.transactions.account, None, "All accounts");
                for a in &app.accounts {
                    ui.selectable_value(&mut app.transactions.account, Some(a.id), &a.name);
                }
            });
        ui.separator();
        let new_key = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);
        if ui
            .button("➕ Add transaction")
            .on_hover_text(ui.ctx().format_shortcut(&new_key))
            .clicked()
        {
            open_new(app);
        }
        if ui
            .button("Export CSV…")
            .on_hover_text("Save the transactions shown below as a CSV file")
            .clicked()
        {
            export(app);
        }
    });
}

fn cell_text(app: &App, tx: &Transaction, col: Col) -> String {
    match col {
        Col::Date => tx.date.format("%d-%m-%Y").to_string(),
        Col::Amount => money::format_edit(tx.amount),
        Col::Counterparty => tx.counterparty.clone(),
        Col::Category => match tx.category_id {
            Some(_) => app.category_name(tx.category_id),
            None => String::new(),
        },
        Col::Account => app.account_name(tx.account_id),
        Col::Note => tx.note.clone(),
    }
}

fn start_cell(app: &mut App, id: Id, col: Col) {
    let Some(tx) = app.txs.iter().find(|t| t.id == id) else {
        return;
    };
    let text = cell_text(app, tx, col);
    let mut edit = CellEdit::new(id, col, text);
    // An uncategorized line starts with the suggested category, so Enter accepts it.
    if col == Col::Category
        && tx.category_id.is_none()
        && let Some((cat, _)) = app.categorizer.suggest(&tx.counterparty, &tx.description)
    {
        edit.prefill(app.category_name(Some(cat)));
    }
    app.transactions.selected = Some(id);
    app.transactions.scroll_to = Some(id);
    app.transactions.cell = Some(edit);
}

/// Save what was typed in a cell. Returns the ids whose category changed, so
/// moving down can skip rows that leave an "uncategorized" list.
fn commit_cell(app: &mut App, id: Id, col: Col, original: &str, value: String) -> Vec<Id> {
    if value == original {
        return Vec::new();
    }
    let Some(mut tx) = app.txs.iter().find(|t| t.id == id).cloned() else {
        return Vec::new();
    };
    let v = value.trim();
    match col {
        Col::Date => match cells::parse_date(v, tx.date) {
            Some(d) => tx.date = d,
            None => {
                app.push(Action::Error(format!(
                    "\"{v}\" is not a date. Type it like 5-11-2026 or 5-11."
                )));
                return Vec::new();
            }
        },
        Col::Amount => match cells::parse_amount_keep_sign(v, tx.amount) {
            Some(a) if a != 0 => tx.amount = a,
            _ => {
                app.push(Action::Error(format!(
                    "\"{v}\" is not an amount. Type it like 12,50 (+12,50 for income)."
                )));
                return Vec::new();
            }
        },
        Col::Counterparty => {
            if v.is_empty() {
                return Vec::new();
            }
            tx.counterparty = v.to_owned();
        }
        Col::Note => tx.note = v.to_owned(),
        Col::Account => {
            tx.account_id = if v.is_empty() {
                None
            } else if let Some(a) = app.accounts.iter().find(|a| a.name.eq_ignore_ascii_case(v)) {
                Some(a.id)
            } else {
                match app.db.ensure_account(v, "") {
                    Ok(id) => Some(id),
                    Err(e) => {
                        app.push(Action::Error(format!("{e:#}")));
                        return Vec::new();
                    }
                }
            }
        }
        Col::Category => {
            let category = if v.is_empty() {
                None
            } else if let Some(c) = app.cats.iter().find(|c| c.name.eq_ignore_ascii_case(v)) {
                Some(c.id)
            } else {
                match app.db.ensure_category(v) {
                    Ok(id) => {
                        app.push(Action::Notify(format!("New category \"{v}\" created")));
                        Some(id)
                    }
                    Err(e) => {
                        app.push(Action::Error(format!("{e:#}")));
                        return Vec::new();
                    }
                }
            };
            if category == tx.category_id {
                return Vec::new();
            }
            let ids = same_counterparty(app, id, category);
            app.push(Action::SetCategory {
                ids: ids.clone(),
                category,
            });
            return ids;
        }
    }
    app.push(Action::UpdateTransaction(tx));
    Vec::new()
}

/// The transaction plus, when that option is on, other uncategorized
/// transactions from the same counterparty.
fn same_counterparty(app: &App, id: Id, category: Option<Id>) -> Vec<Id> {
    let mut ids = vec![id];
    if app.transactions.apply_to_same
        && category.is_some()
        && let Some(tx) = app.txs.iter().find(|t| t.id == id)
    {
        let key = words(&tx.counterparty).join(" ");
        if !key.is_empty() {
            ids.extend(
                app.txs
                    .iter()
                    .filter(|t| {
                        t.id != id
                            && t.category_id.is_none()
                            && words(&t.counterparty).join(" ") == key
                    })
                    .map(|t| t.id),
            );
        }
    }
    ids
}

/// The cell to go to from (row, col), skipping rows in `skip`.
fn neighbour(
    app: &App,
    rows: &[usize],
    id: Id,
    col: Col,
    mv: Move,
    skip: &[Id],
) -> Option<(Id, Col)> {
    let pos = rows.iter().position(|&i| app.txs[i].id == id)?;
    let ci = col.index();
    let row_after = |from: usize, step: isize| -> Option<Id> {
        let mut p = from as isize + step;
        while p >= 0 && (p as usize) < rows.len() {
            let tid = app.txs[rows[p as usize]].id;
            if !skip.contains(&tid) {
                return Some(tid);
            }
            p += step;
        }
        None
    };
    match mv {
        Move::Stay => None,
        Move::Down => row_after(pos, 1).map(|r| (r, col)),
        Move::Up => row_after(pos, -1).map(|r| (r, col)),
        Move::Next if ci + 1 < COLS.len() && !skip.contains(&id) => Some((id, COLS[ci + 1])),
        Move::Next => row_after(pos, 1).map(|r| (r, COLS[0])),
        Move::Prev if ci > 0 && !skip.contains(&id) => Some((id, COLS[ci - 1])),
        Move::Prev => row_after(pos, -1).map(|r| (r, COLS[COLS.len() - 1])),
    }
}

/// Keys for the list itself, when no text field has the keyboard.
fn row_keys(app: &mut App, ui: &Ui, rows: &[usize]) {
    let ctx = ui.ctx();
    if app.transactions.modal_open()
        || app.transactions.cell.is_some()
        || ctx.text_edit_focused()
        || rows.is_empty()
    {
        return;
    }
    use egui::{Key, KeyboardShortcut, Modifiers};
    let take = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
    let pos = app
        .transactions
        .selected
        .and_then(|s| rows.iter().position(|&i| app.txs[i].id == s));
    let select = |app: &mut App, p: usize| {
        let id = app.txs[rows[p]].id;
        app.transactions.selected = Some(id);
        app.transactions.scroll_to = Some(id);
    };
    if take(Modifiers::NONE, Key::ArrowDown) || take(Modifiers::NONE, Key::J) {
        select(app, pos.map(|p| (p + 1).min(rows.len() - 1)).unwrap_or(0));
    } else if take(Modifiers::NONE, Key::ArrowUp) || take(Modifiers::NONE, Key::K) {
        select(app, pos.map(|p| p.saturating_sub(1)).unwrap_or(0));
    } else if take(Modifiers::NONE, Key::Home) {
        select(app, 0);
    } else if take(Modifiers::NONE, Key::End) {
        select(app, rows.len() - 1);
    } else if take(Modifiers::NONE, Key::U) {
        app.transactions.category = if app.transactions.category == CategoryFilter::Uncategorized {
            CategoryFilter::All
        } else {
            CategoryFilter::Uncategorized
        };
    } else if let Some(p) = pos {
        let id = app.txs[rows[p]].id;
        if take(Modifiers::NONE, Key::Enter) || take(Modifiers::NONE, Key::C) {
            start_cell(app, id, Col::Category);
        } else if take(Modifiers::NONE, Key::F2) {
            start_cell(app, id, Col::Counterparty);
        } else if take(Modifiers::NONE, Key::N) {
            start_cell(app, id, Col::Note);
        } else if take(Modifiers::NONE, Key::E) {
            if let Some(tx) = app.txs.iter().find(|t| t.id == id) {
                app.transactions.editor = Some(Editor::edit(tx));
            }
        } else if ctx
            .input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::D)))
        {
            open_duplicate(app, id);
        } else if take(Modifiers::NONE, Key::Delete) || take(Modifiers::NONE, Key::Backspace) {
            app.transactions.confirm_delete = Some(id);
        } else if take(Modifiers::NONE, Key::Escape) {
            app.transactions.selected = None;
        }
    }
}

fn table(app: &mut App, ui: &mut Ui, rows: &[usize]) {
    if rows.is_empty() {
        app.transactions.cell = None;
        ui.add_space(20.0);
        ui.label(RichText::new("No transactions match these filters.").weak());
        return;
    }
    row_keys(app, ui, rows);
    // Stop editing a row that is no longer shown.
    if let Some(c) = &app.transactions.cell
        && !rows.iter().any(|&i| app.txs[i].id == c.tx)
    {
        app.transactions.cell = None;
    }

    let cat_names: Vec<String> = app.cats.iter().map(|c| c.name.clone()).collect();
    let acc_names: Vec<String> = app.accounts.iter().map(|a| a.name.clone()).collect();
    let scroll_row = app
        .transactions
        .scroll_to
        .take()
        .and_then(|id| rows.iter().position(|&i| app.txs[i].id == id));
    let selected = app.transactions.selected;
    let mut cell = app.transactions.cell.take();
    let mut outcome: Option<(Id, Col, String, Outcome)> = None;
    let mut clicked: Option<(Id, Col)> = None;
    let mut dialog = None;
    let mut delete = None;

    let mut builder = TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .sense(egui::Sense::click())
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(92.0))
        .column(Column::exact(112.0))
        .column(Column::initial(220.0).at_least(100.0).clip(true))
        .column(Column::initial(170.0).at_least(120.0).clip(true))
        .column(Column::initial(150.0).at_least(60.0).clip(true))
        .column(Column::remainder().at_least(100.0).clip(true))
        .column(Column::exact(58.0));
    if let Some(r) = scroll_row {
        builder = builder.scroll_to_row(r, None);
    }
    builder
        .header(22.0, |mut h| {
            for title in [
                "Date",
                "Amount",
                "Counterparty",
                "Category",
                "Account",
                "Note · bank description",
                "",
            ] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(28.0, rows.len(), |mut row| {
                let tx = &app.txs[rows[row.index()]];
                row.set_selected(selected == Some(tx.id));
                for col in COLS {
                    let editing = cell.as_ref().is_some_and(|c| c.tx == tx.id && c.col == col);
                    let (_, response) = row.col(|ui| {
                        if editing {
                            let edit = cell.as_mut().expect("editing");
                            let choices = match col {
                                Col::Category => Some(cat_names.as_slice()),
                                Col::Account => Some(acc_names.as_slice()),
                                _ => None,
                            };
                            let o = cells::show(ui, edit, choices);
                            if o != Outcome::Editing {
                                outcome = Some((tx.id, col, edit.original.clone(), o));
                            }
                            return;
                        }
                        display_cell(app, ui, tx, col);
                    });
                    if !editing && response.clicked() {
                        clicked = Some((tx.id, col));
                    }
                }
                row.col(|ui| {
                    if ui
                        .small_button("✏")
                        .on_hover_text("Edit in a dialog (E)")
                        .clicked()
                    {
                        dialog = Some(tx.id);
                    }
                    if ui.small_button("🗑").on_hover_text("Delete (Del)").clicked() {
                        delete = Some(tx.id);
                    }
                });
            });
        });

    app.transactions.cell = cell;
    if let Some((id, col, original, o)) = outcome {
        app.transactions.cell = None;
        if let Outcome::Commit(value, mv) = o {
            let skip = if app.transactions.category == CategoryFilter::Uncategorized {
                commit_cell(app, id, col, &original, value)
            } else {
                commit_cell(app, id, col, &original, value);
                Vec::new()
            };
            if let Some((next, next_col)) = neighbour(app, rows, id, col, mv, &skip) {
                start_cell(app, next, next_col);
            }
        }
    }
    if let Some((id, col)) = clicked {
        // Clicking another cell while editing saves the open one first
        // (its text field lost focus), then starts the new one.
        if let Some(open) = app.transactions.cell.take() {
            commit_cell(app, open.tx, open.col, &open.original, open.text.clone());
        }
        start_cell(app, id, col);
    }
    if let Some(id) = dialog
        && let Some(tx) = app.txs.iter().find(|t| t.id == id)
    {
        app.transactions.cell = None;
        app.transactions.editor = Some(Editor::edit(tx));
    }
    if delete.is_some() {
        app.transactions.confirm_delete = delete;
    }
}

fn display_cell(app: &App, ui: &mut Ui, tx: &Transaction, col: Col) {
    match col {
        Col::Date => {
            ui.label(tx.date.format("%d-%m-%Y").to_string());
        }
        Col::Amount => {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(amount_text(tx.amount));
            });
        }
        Col::Counterparty => {
            ui.label(&tx.counterparty)
                .on_hover_text(if tx.counter_iban.is_empty() {
                    tx.counterparty.clone()
                } else {
                    format!("{}\n{}", tx.counterparty, tx.counter_iban)
                });
        }
        Col::Category => {
            match tx.category_id {
                Some(_) => {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(rect.center(), 4.0, category_color(tx.category_id));
                    ui.label(app.category_name(tx.category_id));
                }
                None => {
                    let hint = app
                        .categorizer
                        .suggest(&tx.counterparty, &tx.description)
                        .map(|(c, _)| app.category_name(Some(c)));
                    match hint {
                        Some(h) => ui
                            .label(RichText::new(format!("{h}?")).italics().color(WARN))
                            .on_hover_text("Suggested. Click or press Enter to accept."),
                        None => ui.label(RichText::new("Uncategorized").italics().color(WARN)),
                    };
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("⏷").weak());
            });
        }
        Col::Account => {
            ui.label(RichText::new(app.account_name(tx.account_id)).weak());
        }
        Col::Note => {
            let text = match (tx.note.is_empty(), tx.description.is_empty()) {
                (true, _) => RichText::new(&tx.description).weak(),
                (false, true) => RichText::new(format!("📝 {}", tx.note)),
                (false, false) => RichText::new(format!("📝 {} · {}", tx.note, tx.description)),
            };
            let hover = format!("{}\n{}", tx.note, tx.description);
            ui.label(text).on_hover_text(hover.trim().to_owned());
        }
    }
}

fn editor_window(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.transactions.editor.take() else {
        return;
    };
    let mut keep_open = true;
    let mut save = false;
    let mut another = false;
    let modal = egui::Modal::new(egui::Id::unique("tx_editor")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.heading(if ed.id.is_some() {
            "Edit transaction"
        } else {
            "New transaction"
        });
        ui.add_space(6.0);
        egui::Grid::new("tx_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Date");
                date_picker(ui, "tx_date", &mut ed.date);
                ui.end_row();

                ui.label("Amount");
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut ed.is_expense,
                        true,
                        RichText::new("Expense").color(crate::ui::EXPENSE),
                    );
                    ui.selectable_value(
                        &mut ed.is_expense,
                        false,
                        RichText::new("Income").color(crate::ui::INCOME),
                    );
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut ed.amount)
                            .hint_text("12,50")
                            .desired_width(110.0),
                    );
                    if !ed.focused {
                        r.request_focus();
                        ed.focused = true;
                    }
                });
                ui.end_row();

                ui.label("Counterparty");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut ed.counterparty)
                        .hint_text("Shop or person")
                        .desired_width(300.0),
                );
                if r.changed() && !ed.category_touched {
                    ed.category = app
                        .categorizer
                        .suggest(&ed.counterparty, &ed.description)
                        .map(|(c, _)| c);
                }
                if r.changed() && !ed.make_rule {
                    ed.rule_pattern = words(&ed.counterparty).first().cloned().unwrap_or_default();
                }
                ui.end_row();

                ui.label("Category");
                if let Some(c) = category_picker(ui, "editor_cat", ed.category, &app.cats, 220.0) {
                    ed.category = c;
                    ed.category_touched = true;
                }
                ui.end_row();

                ui.label("Account");
                egui::ComboBox::from_id_salt("editor_acc")
                    .selected_text(if ed.account.is_some() {
                        app.account_name(ed.account)
                    } else {
                        "None".into()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut ed.account, None, "None");
                        for a in &app.accounts {
                            ui.selectable_value(&mut ed.account, Some(a.id), &a.name);
                        }
                    });
                ui.end_row();

                ui.label("Description");
                ui.add(egui::TextEdit::singleline(&mut ed.description).desired_width(300.0));
                ui.end_row();

                ui.label("Note");
                ui.add(
                    egui::TextEdit::multiline(&mut ed.note)
                        .desired_rows(2)
                        .desired_width(300.0),
                );
                ui.end_row();
            });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut ed.make_rule,
                "Always use this category when the name contains",
            );
            ui.add_enabled(
                ed.make_rule,
                egui::TextEdit::singleline(&mut ed.rule_pattern).desired_width(120.0),
            );
        });
        if let Some(err) = &ed.error {
            ui.colored_label(crate::ui::EXPENSE, err);
        }
        ui.add_space(8.0);
        let save_new = egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Enter,
        );
        let save_key = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);
        ui.horizontal(|ui| {
            if ui.input_mut(|i| i.consume_shortcut(&save_new)) {
                save = true;
                another = true;
            } else if ui.input_mut(|i| i.consume_shortcut(&save_key)) {
                save = true;
            }
            if ui
                .button(RichText::new("Save").strong())
                .on_hover_text(ui.ctx().format_shortcut(&save_key))
                .clicked()
            {
                save = true;
            }
            if ed.id.is_none()
                && ui
                    .button("Save and add another")
                    .on_hover_text(ui.ctx().format_shortcut(&save_new))
                    .clicked()
            {
                save = true;
                another = true;
            }
            if ui.button("Cancel").on_hover_text("Esc").clicked() {
                keep_open = false;
            }
        });
        ui.label(
            RichText::new(format!(
                "{} saves · {} saves and starts the next one",
                ui.ctx().format_shortcut(&save_key),
                ui.ctx().format_shortcut(&save_new)
            ))
            .small()
            .weak(),
        );
    });
    if modal.should_close() {
        keep_open = false;
    }
    if save {
        match finish(app, &ed) {
            Ok(()) if another && ed.id.is_none() => {
                // Same date and account: handy when typing in a pile of receipts.
                let mut next = Editor::new(ed.account);
                next.date = ed.date;
                next.is_expense = ed.is_expense;
                ed = next;
            }
            Ok(()) => keep_open = false,
            Err(e) => ed.error = Some(e),
        }
    }
    if keep_open {
        app.transactions.editor = Some(ed);
    }
}

fn finish(app: &mut App, ed: &Editor) -> Result<(), String> {
    let amount = money::parse_amount(&ed.amount).ok_or("Enter an amount like 12,50")?;
    if amount == 0 {
        return Err("The amount can't be zero".into());
    }
    let amount = if ed.is_expense {
        -amount.abs()
    } else {
        amount.abs()
    };
    if ed.counterparty.trim().is_empty() {
        return Err("Enter who you paid or who paid you".into());
    }
    if ed.make_rule {
        let Some(category) = ed.category else {
            return Err("Pick a category for the rule".into());
        };
        if ed.rule_pattern.trim().is_empty() {
            return Err("Enter the text the rule should look for".into());
        }
        app.push(Action::AddRule {
            pattern: ed.rule_pattern.trim().to_owned(),
            category,
        });
    }
    match ed.id {
        Some(id) => app.push(Action::UpdateTransaction(Transaction {
            id,
            date: ed.date,
            amount,
            counterparty: ed.counterparty.clone(),
            description: ed.description.clone(),
            category_id: ed.category,
            account_id: ed.account,
            note: ed.note.clone(),
            counter_iban: ed.counter_iban.clone(),
            import_key: ed.import_key.clone(),
        })),
        None => app.push(Action::AddTransaction(NewTransaction {
            date: ed.date,
            amount,
            counterparty: ed.counterparty.clone(),
            description: ed.description.clone(),
            category_id: ed.category,
            account_id: ed.account,
            note: ed.note.clone(),
            counter_iban: String::new(),
            import_key: None,
        })),
    }
    Ok(())
}

fn delete_confirmation(app: &mut App, ctx: &egui::Context) {
    let Some(id) = app.transactions.confirm_delete else {
        return;
    };
    let Some(tx) = app.txs.iter().find(|t| t.id == id).cloned() else {
        app.transactions.confirm_delete = None;
        return;
    };
    let modal = egui::Modal::new(egui::Id::unique("tx_delete")).show(ctx, |ui| {
        ui.heading("Delete transaction?");
        ui.label(format!(
            "{} · {} · {}",
            tx.date.format("%d-%m-%Y"),
            tx.counterparty,
            money::format(tx.amount)
        ));
        if tx.import_key.is_some() {
            ui.label(
                RichText::new(
                    "It came from an import; importing the same file again brings it back.",
                )
                .small()
                .weak(),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .button(RichText::new("Delete").color(crate::ui::EXPENSE))
                .clicked()
            {
                app.push(Action::DeleteTransaction(id));
                app.transactions.confirm_delete = None;
            }
            if ui.button("Cancel").clicked() {
                app.transactions.confirm_delete = None;
            }
        });
    });
    if modal.should_close() {
        app.transactions.confirm_delete = None;
    }
}

fn export(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name("kasboek-export.csv")
        .save_file()
    else {
        return;
    };
    let needle = app.transactions.search.trim().to_lowercase();
    let result = (|| -> anyhow::Result<usize> {
        let mut w = csv::WriterBuilder::new().delimiter(b';').from_path(&path)?;
        w.write_record([
            "Datum",
            "Bedrag",
            "Tegenpartij",
            "Categorie",
            "Rekening",
            "Omschrijving",
            "Notitie",
        ])?;
        let mut n = 0;
        for tx in app.txs.iter().filter(|t| matches(app, t, &needle)) {
            w.write_record([
                tx.date.format("%d-%m-%Y").to_string(),
                money::format_edit(tx.amount),
                tx.counterparty.clone(),
                if tx.category_id.is_some() {
                    app.category_name(tx.category_id)
                } else {
                    String::new()
                },
                app.account_name(tx.account_id),
                tx.description.clone(),
                tx.note.clone(),
            ])?;
            n += 1;
        }
        w.flush()?;
        Ok(n)
    })();
    match result {
        Ok(n) => app.push(Action::Notify(format!(
            "Exported {n} transactions to {}",
            path.display()
        ))),
        Err(e) => app.push(Action::Error(format!("Export failed: {e:#}"))),
    }
}
