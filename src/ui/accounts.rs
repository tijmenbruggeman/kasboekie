use std::collections::HashMap;

use egui::{RichText, Ui};

use crate::app::{Action, App, CategoryFilter};
use crate::model::{Account, Id, Period};
use crate::ui::{EXPENSE, amount_text, section_heading};

#[derive(Default)]
pub struct State {
    new_name: String,
    new_iban: String,
    editor: Option<Editor>,
}

struct Editor {
    account: Account,
    confirm_delete: bool,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    ui.set_max_width(900.0);
    section_heading(ui, "Accounts");
    ui.label("Where money is paid from: bank accounts, savings, credit card, PayPal. Bank imports are matched to an account by its IBAN.");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.accounts_ui.new_name)
                .hint_text("Name, e.g. Betaalrekening")
                .desired_width(200.0),
        );
        ui.add(
            egui::TextEdit::singleline(&mut app.accounts_ui.new_iban)
                .hint_text("IBAN (optional)")
                .desired_width(200.0),
        );
        if ui
            .add_enabled(
                !app.accounts_ui.new_name.trim().is_empty(),
                egui::Button::new("Add account"),
            )
            .clicked()
        {
            let name = std::mem::take(&mut app.accounts_ui.new_name);
            let iban = std::mem::take(&mut app.accounts_ui.new_iban);
            app.push(Action::AddAccount { name, iban });
        }
    });
    ui.add_space(8.0);

    let mut stats: HashMap<Id, (usize, i64, Option<chrono::NaiveDate>)> = HashMap::new();
    for tx in &app.txs {
        if let Some(a) = tx.account_id {
            let e = stats.entry(a).or_default();
            e.0 += 1;
            e.1 += tx.amount;
            e.2 = e.2.max(Some(tx.date));
        }
    }
    if app.accounts.is_empty() {
        ui.label(
            RichText::new("No accounts yet. Importing a bank export creates one for you.").weak(),
        );
    } else {
        egui::Grid::new("acc_grid")
            .num_columns(6)
            .striped(true)
            .spacing([14.0, 6.0])
            .show(ui, |ui| {
                for h in [
                    "Name",
                    "IBAN",
                    "Transactions",
                    "Net of recorded",
                    "Last transaction",
                    "",
                ] {
                    ui.strong(h);
                }
                ui.end_row();
                for a in app.accounts.clone() {
                    let (n, net, last) = stats.get(&a.id).copied().unwrap_or_default();
                    ui.label(&a.name);
                    ui.label(RichText::new(&a.iban).monospace());
                    if ui.link(n.to_string()).clicked() {
                        app.push(Action::ShowTransactions {
                            period: Period::All,
                            category: CategoryFilter::All,
                            search: String::new(),
                        });
                        app.transactions.account = Some(a.id);
                    }
                    ui.label(amount_text(net));
                    ui.label(
                        last.map(|d| d.format("%d-%m-%Y").to_string())
                            .unwrap_or_default(),
                    );
                    if ui.small_button("✏ Edit").clicked() {
                        app.accounts_ui.editor = Some(Editor {
                            account: a.clone(),
                            confirm_delete: false,
                        });
                    }
                    ui.end_row();
                }
            });
    }
    let unassigned = app.txs.iter().filter(|t| t.account_id.is_none()).count();
    if unassigned > 0 {
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{unassigned} transactions have no account.")).weak());
    }
    editor(app, ui.ctx());
}

fn editor(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.accounts_ui.editor.take() else {
        return;
    };
    let mut keep = true;
    let modal = egui::Modal::new(egui::Id::unique("acc_editor")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.heading("Edit account");
        egui::Grid::new("acc_form")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut ed.account.name).desired_width(240.0));
                ui.end_row();
                ui.label("IBAN");
                ui.add(egui::TextEdit::singleline(&mut ed.account.iban).desired_width(240.0));
                ui.end_row();
            });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !ed.account.name.trim().is_empty(),
                    egui::Button::new(RichText::new("Save").strong()),
                )
                .clicked()
            {
                app.push(Action::UpdateAccount(ed.account.clone()));
                keep = false;
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
        ui.separator();
        if !ed.confirm_delete {
            if ui
                .button(RichText::new("Delete account…").color(EXPENSE))
                .clicked()
            {
                ed.confirm_delete = true;
            }
        } else {
            ui.label("Its transactions are kept, without an account.");
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Delete").color(EXPENSE)).clicked() {
                    app.push(Action::DeleteAccount(ed.account.id));
                    keep = false;
                }
                if ui.button("Keep it").clicked() {
                    ed.confirm_delete = false;
                }
            });
        }
    });
    if modal.should_close() {
        keep = false;
    }
    if keep {
        app.accounts_ui.editor = Some(ed);
    }
}
