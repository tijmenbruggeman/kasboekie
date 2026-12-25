use std::collections::HashMap;
use std::path::Path;

use egui::{RichText, Ui};
use egui_extras::{Column, TableBuilder};

use crate::app::{Action, App};
use crate::categorize::Source;
use crate::db::Link;
use crate::import::kasboek_xlsx::{self, History};
use crate::import::rabobank::{self, BankLine};
use crate::model::{Id, NewTransaction};
use crate::ui::{INCOME, NEUTRAL, WARN, amount_text, category_picker_or_new, section_heading};

#[derive(Default)]
pub struct State {
    bank: Option<BankPreview>,
    history: Option<HistoryPreview>,
}

struct BankPreview {
    file: String,
    accounts: Vec<AccountMapping>,
    lines: Vec<PreviewLine>,
}

struct AccountMapping {
    iban: String,
    existing: Option<Id>,
    /// Name for the account that will be created when there is no match.
    new_name: String,
}

struct PreviewLine {
    line: BankLine,
    include: bool,
    duplicate: bool,
    category: Option<Id>,
    source: Option<Source>,
    /// An entry typed in earlier (e.g. from the old workbook) with the same
    /// amount and a date close by: linked to this bank line instead of added again.
    matched: Option<(Id, String)>,
}

struct HistoryPreview {
    file: String,
    history: History,
    new_categories: Vec<String>,
    new_accounts: Vec<String>,
    already_imported: usize,
}

/// Open a dropped or picked file by its extension.
pub fn open_file(app: &mut App, path: &Path) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "csv" | "txt" => open_bank_csv(app, path),
        "xlsx" | "xlsm" | "xls" | "ods" => open_history(app, path),
        _ => app.push(Action::Error(format!(
            "Don't know how to import {}: use a .csv bank export or a .xlsx kasboek",
            file_name(path)
        ))),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn open_bank_csv(app: &mut App, path: &Path) {
    let parsed = std::fs::read(path)
        .map_err(anyhow::Error::from)
        .and_then(|b| rabobank::parse(&b));
    let lines = match parsed {
        Ok(lines) => lines,
        Err(e) => {
            app.push(Action::Error(format!(
                "Could not read {}: {e:#}",
                file_name(path)
            )));
            return;
        }
    };
    let mut accounts: Vec<AccountMapping> = Vec::new();
    for l in &lines {
        if !accounts.iter().any(|a| a.iban == l.own_iban) {
            let existing = app
                .accounts
                .iter()
                .find(|a| a.iban == l.own_iban)
                .map(|a| a.id);
            accounts.push(AccountMapping {
                iban: l.own_iban.clone(),
                existing,
                new_name: format!("Rabobank {}", l.own_iban),
            });
        }
    }
    let mut taken = std::collections::HashSet::new();
    let lines = lines
        .into_iter()
        .map(|line| {
            let duplicate = app.db.has_import_key(&line.import_key()).unwrap_or(false);
            let matched = if duplicate {
                None
            } else {
                find_manual_entry(app, &line, &mut taken)
            };
            let (category, source) = match &matched {
                Some((id, _)) => (
                    app.txs
                        .iter()
                        .find(|t| t.id == *id)
                        .and_then(|t| t.category_id),
                    None,
                ),
                None => {
                    let s = app
                        .categorizer
                        .suggest(&line.counterparty, &line.description);
                    (s.map(|s| s.0), s.map(|s| s.1))
                }
            };
            PreviewLine {
                include: !duplicate,
                duplicate,
                category,
                source,
                matched,
                line,
            }
        })
        .collect();
    app.import.bank = Some(BankPreview {
        file: file_name(path),
        accounts,
        lines,
    });
}

/// Find a transaction that was entered by hand (not from a bank import) with
/// the same amount within a few days, preferring the closest date and a
/// similar name. Each entry is matched at most once.
fn find_manual_entry(
    app: &App,
    line: &BankLine,
    taken: &mut std::collections::HashSet<Id>,
) -> Option<(Id, String)> {
    let bank_words = crate::categorize::words(&line.counterparty);
    let best = app
        .txs
        .iter()
        .filter(|t| t.amount == line.amount && !taken.contains(&t.id))
        .filter(|t| {
            !t.import_key
                .as_deref()
                .is_some_and(|k| k.starts_with("rabo:"))
        })
        .filter(|t| (t.date - line.date).num_days().abs() <= 4)
        .min_by_key(|t| {
            let same_name = crate::categorize::words(&t.counterparty)
                .iter()
                .any(|w| bank_words.contains(w));
            (
                (t.date - line.date).num_days().abs() - if same_name { 10 } else { 0 },
                t.id,
            )
        })?;
    taken.insert(best.id);
    Some((best.id, best.counterparty.clone()))
}

fn open_history(app: &mut App, path: &Path) {
    let history = match kasboek_xlsx::read(path) {
        Ok(h) => h,
        Err(e) => {
            app.push(Action::Error(format!(
                "Could not read {}: {e:#}",
                file_name(path)
            )));
            return;
        }
    };
    let mut new_categories: Vec<String> = Vec::new();
    let mut new_accounts: Vec<String> = Vec::new();
    let mut already_imported = 0;
    for row in &history.rows {
        if let Some(c) = &row.category
            && !app.cats.iter().any(|x| x.name.eq_ignore_ascii_case(c))
            && !new_categories.iter().any(|x| x.eq_ignore_ascii_case(c))
        {
            new_categories.push(c.clone());
        }
        if let Some(a) = &row.account
            && !app.accounts.iter().any(|x| &x.name == a)
            && !new_accounts.contains(a)
        {
            new_accounts.push(a.clone());
        }
        if app.db.has_import_key(&row.import_key()).unwrap_or(false) {
            already_imported += 1;
        }
    }
    new_categories.sort();
    new_accounts.sort();
    app.import.history = Some(HistoryPreview {
        file: file_name(path),
        history,
        new_categories,
        new_accounts,
        already_imported,
    });
}

pub fn show(app: &mut App, ui: &mut Ui) {
    if app.import.bank.is_some() {
        bank_preview(app, ui);
        return;
    }
    if app.import.history.is_some() {
        history_preview(app, ui);
        return;
    }
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_max_width(720.0);
        section_heading(ui, "Bank export (Rabobank CSV)");
        ui.label("In Rabobank online banking, go to your account, choose Download transactions and pick the CSV format. Then open that file here.");
        ui.label("Transactions you imported before are recognised and skipped, so overlapping exports are fine.");
        ui.add_space(6.0);
        if ui.button(RichText::new("📂 Choose bank CSV…").size(15.0)).clicked()
            && let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv", "txt"]).pick_file() {
                open_bank_csv(app, &path);
            }
        ui.add_space(18.0);
        section_heading(ui, "Old kasboek workbook (.xlsx)");
        ui.label("Brings in the history from your Familie Kasboek spreadsheet: every month sheet (like 11-2026) with its date, amount, location, category and payment method.");
        ui.label("It also teaches the app how you categorized each shop, so new bank lines get the right category straight away.");
        ui.add_space(6.0);
        if ui.button(RichText::new("📂 Choose kasboek .xlsx…").size(15.0)).clicked()
            && let Some(path) = rfd::FileDialog::new().add_filter("Excel", &["xlsx", "xlsm", "xls", "ods"]).pick_file() {
                open_history(app, &path);
            }
        ui.add_space(18.0);
        ui.label(RichText::new("Tip: you can also drop either file anywhere on this window.").weak());
    });
}

fn bank_preview(app: &mut App, ui: &mut Ui) {
    let Some(mut p) = app.import.bank.take() else {
        return;
    };
    let mut keep = true;

    let new_count = p
        .lines
        .iter()
        .filter(|l| l.include && !l.duplicate && l.matched.is_none())
        .count();
    let link_count = p
        .lines
        .iter()
        .filter(|l| l.include && !l.duplicate && l.matched.is_some())
        .count();
    let dup_count = p.lines.iter().filter(|l| l.duplicate).count();
    let uncategorized = p
        .lines
        .iter()
        .filter(|l| l.include && l.category.is_none())
        .count();

    ui.horizontal(|ui| {
        ui.heading(format!("Import {}", p.file));
    });
    let matched_total = p.lines.iter().filter(|l| l.matched.is_some()).count();
    ui.label(format!(
        "{} lines: {} new{}{}.",
        p.lines.len(),
        p.lines.iter().filter(|l| !l.duplicate && l.matched.is_none()).count(),
        if matched_total > 0 { format!(", {matched_total} you already entered yourself (marked 🔗, they are linked instead of added twice)") } else { String::new() },
        if dup_count > 0 { format!(", {dup_count} already imported (skipped)") } else { String::new() }
    ));
    for a in &mut p.accounts {
        ui.horizontal(|ui| {
            ui.label(format!("Account {}:", a.iban));
            match a.existing {
                Some(id) => {
                    ui.label(RichText::new(app.account_name(Some(id))).strong());
                }
                None => {
                    ui.label("new account named");
                    ui.add(egui::TextEdit::singleline(&mut a.new_name).desired_width(240.0));
                    let others: Vec<_> =
                        app.accounts.iter().filter(|x| x.iban.is_empty()).collect();
                    if !others.is_empty() {
                        egui::ComboBox::from_id_salt(("map_acc", &a.iban))
                            .selected_text("or use existing…")
                            .show_ui(ui, |ui| {
                                for o in others {
                                    if ui.selectable_label(false, &o.name).clicked() {
                                        a.existing = Some(o.id);
                                    }
                                }
                            });
                    }
                }
            }
        });
    }
    ui.horizontal(|ui| {
        if ui.small_button("Select all new").clicked() {
            p.lines.iter_mut().filter(|l| !l.duplicate).for_each(|l| l.include = true);
        }
        if ui.small_button("Select none").clicked() {
            p.lines.iter_mut().for_each(|l| l.include = false);
        }
        if uncategorized > 0 {
            ui.label(RichText::new(format!("{uncategorized} without a suggested category: pick one now or later in Transactions.")).color(WARN));
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let text = if link_count > 0 {
            format!("Import {new_count} new, link {link_count}")
        } else {
            format!("Import {new_count} transactions")
        };
        let label = RichText::new(text).strong().size(15.0);
        if ui.add_enabled(new_count + link_count > 0, egui::Button::new(label)).clicked() {
            match commit_bank(app, &p) {
                Ok(()) => keep = false,
                Err(e) => app.push(Action::Error(format!("{e:#}"))),
            }
        }
        if ui.button("Cancel").clicked() {
            keep = false;
        }
        ui.label(RichText::new("Suggested categories come from your rules (R) and earlier choices for the same name (H).").small().weak());
    });
    ui.separator();

    TableBuilder::new(ui)
        .striped(true)
        .resizable(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(24.0))
        .column(Column::exact(86.0))
        .column(Column::exact(110.0))
        .column(Column::initial(220.0).clip(true))
        .column(Column::exact(196.0))
        .column(Column::remainder().clip(true))
        .header(22.0, |mut h| {
            for t in ["", "Date", "Amount", "Counterparty", "Category", "Description"] {
                h.col(|ui| {
                    ui.strong(t);
                });
            }
        })
        .body(|body| {
            body.rows(28.0, p.lines.len(), |mut row| {
                let i = row.index();
                let l = &mut p.lines[i];
                row.col(|ui| {
                    ui.add_enabled(!l.duplicate, egui::Checkbox::without_text(&mut l.include));
                });
                row.col(|ui| {
                    ui.label(l.line.date.format("%d-%m-%Y").to_string());
                });
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(amount_text(l.line.amount));
                    });
                });
                row.col(|ui| {
                    if l.duplicate {
                        ui.label(RichText::new(&l.line.counterparty).weak().strikethrough()).on_hover_text("Already imported");
                    } else if let Some((_, mine)) = &l.matched {
                        ui.label(format!("🔗 {}", l.line.counterparty)).on_hover_text(format!(
                            "You already have this one as \"{mine}\". Importing links it to the bank line and keeps your name and category."
                        ));
                    } else {
                        ui.label(&l.line.counterparty);
                    }
                });
                row.col(|ui| {
                    if l.matched.is_some() {
                        ui.label(RichText::new(crate::ui::category_name(&app.cats, l.category)).weak())
                            .on_hover_text("Kept from your own entry");
                        return;
                    }
                    if let Some(c) = category_picker_or_new(app, ui, ("imp_cat", i), l.category, 160.0) {
                        l.category = c;
                        l.source = None;
                    }
                    match l.source {
                        Some(Source::Rule) => {
                            ui.label(RichText::new("R").small().color(INCOME)).on_hover_text("From one of your rules");
                        }
                        Some(Source::History) => {
                            ui.label(RichText::new("H").small().color(NEUTRAL))
                                .on_hover_text("Same as earlier transactions with this name");
                        }
                        None => {}
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(&l.line.description).weak()).on_hover_text(&l.line.description);
                });
            });
        });

    if keep {
        app.import.bank = Some(p);
    }
}

fn commit_bank(app: &mut App, p: &BankPreview) -> anyhow::Result<()> {
    let mut account_ids: HashMap<String, Id> = HashMap::new();
    for a in &p.accounts {
        let id = match a.existing {
            Some(id) => {
                // Remember the IBAN so the next import matches automatically.
                if let Some(acc) = app.accounts.iter().find(|x| x.id == id)
                    && acc.iban.is_empty()
                {
                    let mut acc = acc.clone();
                    acc.iban = a.iban.clone();
                    app.db.update_account(&acc)?;
                }
                id
            }
            None => app.db.ensure_account(&a.new_name, &a.iban)?,
        };
        account_ids.insert(a.iban.clone(), id);
    }
    let txs: Vec<NewTransaction> = p
        .lines
        .iter()
        .filter(|l| l.include && !l.duplicate && l.matched.is_none())
        .map(|l| NewTransaction {
            date: l.line.date,
            amount: l.line.amount,
            counterparty: l.line.counterparty.clone(),
            description: l.line.description.clone(),
            category_id: l.category,
            account_id: account_ids.get(&l.line.own_iban).copied(),
            note: String::new(),
            counter_iban: l.line.counter_iban.clone(),
            import_key: Some(l.line.import_key()),
        })
        .collect();
    let links = p
        .lines
        .iter()
        .filter(|l| l.include && !l.duplicate)
        .filter_map(|l| {
            l.matched.as_ref().map(|(id, _)| Link {
                id: *id,
                import_key: l.line.import_key(),
                counter_iban: l.line.counter_iban.clone(),
                description: l.line.description.clone(),
                account_id: account_ids.get(&l.line.own_iban).copied(),
            })
        })
        .collect();
    app.push(Action::Import {
        txs,
        links,
        what: p.file.clone(),
    });
    Ok(())
}

fn history_preview(app: &mut App, ui: &mut Ui) {
    let Some(p) = app.import.history.take() else {
        return;
    };
    let mut keep = true;
    let h = &p.history;
    ui.heading(format!("Import {}", p.file));
    ui.add_space(6.0);
    let first = h
        .rows
        .first()
        .map(|r| r.date.format("%d-%m-%Y").to_string())
        .unwrap_or_default();
    let last = h
        .rows
        .last()
        .map(|r| r.date.format("%d-%m-%Y").to_string())
        .unwrap_or_default();
    let spent: i64 = h
        .rows
        .iter()
        .filter(|r| r.amount < 0)
        .map(|r| r.amount)
        .sum();
    let earned: i64 = h
        .rows
        .iter()
        .filter(|r| r.amount > 0)
        .map(|r| r.amount)
        .sum();
    egui::Grid::new("hist_summary").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        ui.label("Month sheets");
        ui.label(h.sheets.to_string());
        ui.end_row();
        ui.label("Transactions");
        ui.label(format!("{} ({first} to {last})", h.rows.len()));
        ui.end_row();
        ui.label("Money in / out");
        ui.horizontal(|ui| {
            ui.label(amount_text(earned));
            ui.label("/");
            ui.label(amount_text(spent));
        });
        ui.end_row();
        if p.already_imported > 0 {
            ui.label("Already imported");
            ui.label(format!("{} (skipped)", p.already_imported));
            ui.end_row();
        }
        if h.fixed_dates > 0 {
            ui.label("Dates corrected");
            ui.label(format!("{}: their date fell outside the month of their sheet, so the day was kept and the month set to the sheet's", h.fixed_dates));
            ui.end_row();
        }
        if h.skipped_rows > 0 {
            ui.label("Rows skipped");
            ui.label(format!("{} without a usable amount", h.skipped_rows));
            ui.end_row();
        }
        if !p.new_categories.is_empty() {
            ui.label("New categories");
            ui.label(p.new_categories.join(", "));
            ui.end_row();
        }
        if !p.new_accounts.is_empty() {
            ui.label("New accounts");
            ui.label(p.new_accounts.join(", "));
            ui.end_row();
        }
    });
    ui.add_space(6.0);
    ui.label(
        RichText::new("Sheets from before mid-2018 have no Betaling column and list only spending as positive numbers; those are imported as expenses.")
            .small()
            .weak(),
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let n = h.rows.len() - p.already_imported;
        if ui
            .add_enabled(
                n > 0,
                egui::Button::new(
                    RichText::new(format!("Import {n} transactions"))
                        .strong()
                        .size(15.0),
                ),
            )
            .clicked()
        {
            match commit_history(app, &p) {
                Ok(()) => keep = false,
                Err(e) => app.push(Action::Error(format!("{e:#}"))),
            }
        }
        if ui.button("Cancel").clicked() {
            keep = false;
        }
    });
    if keep {
        app.import.history = Some(p);
    }
}

fn commit_history(app: &mut App, p: &HistoryPreview) -> anyhow::Result<()> {
    let mut cats: HashMap<String, Id> = HashMap::new();
    let mut accounts: HashMap<String, Id> = HashMap::new();
    let mut txs = Vec::with_capacity(p.history.rows.len());
    for r in &p.history.rows {
        let category_id = match &r.category {
            Some(c) => Some(match cats.get(&c.to_lowercase()) {
                Some(id) => *id,
                None => {
                    let id = app.db.ensure_category(c)?;
                    cats.insert(c.to_lowercase(), id);
                    id
                }
            }),
            None => None,
        };
        let account_id = match &r.account {
            Some(a) => Some(match accounts.get(a) {
                Some(id) => *id,
                None => {
                    let id = app.db.ensure_account(a, "")?;
                    accounts.insert(a.clone(), id);
                    id
                }
            }),
            None => None,
        };
        txs.push(NewTransaction {
            date: r.date,
            amount: r.amount,
            counterparty: r.counterparty.clone(),
            description: String::new(),
            category_id,
            account_id,
            note: r.note.clone(),
            counter_iban: String::new(),
            import_key: Some(r.import_key()),
        });
    }
    app.push(Action::Import {
        txs,
        links: Vec::new(),
        what: p.file.clone(),
    });
    Ok(())
}
