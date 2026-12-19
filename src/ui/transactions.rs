use chrono::{Local, NaiveDate};
use egui::{RichText, Ui};
use egui_extras::{Column, TableBuilder};

use crate::app::{Action, App, CategoryFilter};
use crate::categorize::words;
use crate::model::{Id, NewTransaction, Period, Transaction, YearMonth};
use crate::money;
use crate::ui::{WARN, amount_text, category_name, category_picker, date_picker, period_picker};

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
        }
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
        ui.add(
            egui::TextEdit::singleline(&mut app.transactions.search)
                .hint_text("🔍 Search name, description, note or amount")
                .desired_width(260.0),
        );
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
        if ui.button("➕ Add transaction").clicked() {
            // Default to the account used most recently.
            let account = app
                .transactions
                .account
                .or_else(|| app.txs.iter().find_map(|t| t.account_id));
            app.transactions.editor = Some(Editor::new(account));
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

fn table(app: &mut App, ui: &mut Ui, rows: &[usize]) {
    if rows.is_empty() {
        ui.add_space(20.0);
        ui.label(RichText::new("No transactions match these filters.").weak());
        return;
    }
    let mut changes: Vec<(Id, Option<Id>)> = Vec::new();
    let mut edit = None;
    let mut delete = None;
    let row_height = 28.0;
    TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(86.0))
        .column(Column::exact(110.0))
        .column(Column::initial(220.0).at_least(100.0).clip(true))
        .column(Column::exact(176.0))
        .column(Column::initial(140.0).at_least(60.0).clip(true))
        .column(Column::remainder().at_least(100.0).clip(true))
        .column(Column::exact(58.0))
        .header(22.0, |mut h| {
            for title in [
                "Date",
                "Amount",
                "Counterparty",
                "Category",
                "Account",
                "Description / note",
                "",
            ] {
                h.col(|ui| {
                    ui.strong(title);
                });
            }
        })
        .body(|body| {
            body.rows(row_height, rows.len(), |mut row| {
                let tx = &app.txs[rows[row.index()]];
                row.col(|ui| {
                    ui.label(tx.date.format("%d-%m-%Y").to_string());
                });
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(amount_text(tx.amount));
                    });
                });
                row.col(|ui| {
                    ui.label(&tx.counterparty)
                        .on_hover_text(if tx.counter_iban.is_empty() {
                            tx.counterparty.clone()
                        } else {
                            format!("{}\n{}", tx.counterparty, tx.counter_iban)
                        });
                });
                row.col(|ui| {
                    if let Some(new) =
                        category_picker(ui, ("row_cat", tx.id), tx.category_id, &app.cats, 160.0)
                    {
                        changes.push((tx.id, new));
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(app.account_name(tx.account_id)).weak());
                });
                row.col(|ui| {
                    let text = match (tx.description.is_empty(), tx.note.is_empty()) {
                        (_, true) => tx.description.clone(),
                        (true, false) => format!("📝 {}", tx.note),
                        (false, false) => format!("📝 {} · {}", tx.note, tx.description),
                    };
                    ui.label(RichText::new(&text).weak()).on_hover_text(text);
                });
                row.col(|ui| {
                    if ui.small_button("✏").on_hover_text("Edit").clicked() {
                        edit = Some(tx.id);
                    }
                    if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                        delete = Some(tx.id);
                    }
                });
            });
        });

    for (id, category) in changes {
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
        app.push(Action::SetCategory { ids, category });
    }
    if let Some(id) = edit
        && let Some(tx) = app.txs.iter().find(|t| t.id == id)
    {
        app.transactions.editor = Some(Editor::edit(tx));
    }
    if delete.is_some() {
        app.transactions.confirm_delete = delete;
    }
}

fn editor_window(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.transactions.editor.take() else {
        return;
    };
    let mut keep_open = true;
    let mut save = false;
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
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Save").strong()).clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.command)
            {
                save = true;
            }
            if ui.button("Cancel").clicked() {
                keep_open = false;
            }
            ui.label(RichText::new("Ctrl+Enter saves").small().weak());
        });
    });
    if modal.should_close() {
        keep_open = false;
    }
    if save {
        match finish(app, &ed) {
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
