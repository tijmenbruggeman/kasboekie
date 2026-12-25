use std::collections::HashMap;

use egui::{RichText, Ui};

use crate::app::{Action, App, CategoryFilter};
use crate::model::{Category, Id, Period};
use crate::money;
use crate::ui::{
    EXPENSE, NEUTRAL, category_color, category_name, category_picker, category_picker_or_new,
    section_heading,
};

#[derive(Default)]
pub struct State {
    new_category: String,
    editor: Option<Editor>,
    new_rule: String,
    new_rule_category: Option<Id>,
    rule_filter: String,
}

struct Editor {
    category: Category,
    budget: String,
    merge_into: Option<Id>,
    confirm_delete: bool,
    error: Option<String>,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let wide = ui.available_width() > 1000.0;
    if wide {
        ui.columns(2, |cols| {
            categories(app, &mut cols[0]);
            rules(app, &mut cols[1]);
        });
    } else {
        egui::ScrollArea::vertical()
            .id_salt("cat_page")
            .show(ui, |ui| {
                categories(app, ui);
                ui.add_space(16.0);
                rules(app, ui);
            });
    }
    editor(app, ui.ctx());
}

fn categories(app: &mut App, ui: &mut Ui) {
    section_heading(ui, "Categories");
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut app.categories.new_category)
                .hint_text("New category")
                .desired_width(200.0),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.button("Add").clicked() || enter) && !app.categories.new_category.trim().is_empty() {
            let name = std::mem::take(&mut app.categories.new_category);
            app.push(Action::AddCategory(name));
        }
    });
    ui.label(
        RichText::new("Transfer categories (savings, investments, moving money between your own accounts) are left out of income and spending.")
            .small()
            .weak(),
    );
    ui.add_space(4.0);

    let mut counts: HashMap<Id, (usize, i64)> = HashMap::new();
    let this_year = app.latest_month().map(|m| m.year);
    for tx in &app.txs {
        if let Some(c) = tx.category_id {
            let e = counts.entry(c).or_default();
            e.0 += 1;
            if Some(chrono::Datelike::year(&tx.date)) == this_year {
                e.1 += tx.amount;
            }
        }
    }
    let year_label = this_year.map(|y| y.to_string()).unwrap_or_default();
    egui::ScrollArea::vertical()
        .id_salt("cats")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("cat_grid")
                .num_columns(5)
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.strong("Name");
                    ui.strong("Budget / month");
                    ui.strong("Transactions");
                    ui.strong(format!("Total {year_label}"));
                    ui.strong("");
                    ui.end_row();
                    for c in app.cats.clone() {
                        let (n, year_total) = counts.get(&c.id).copied().unwrap_or_default();
                        ui.horizontal(|ui| {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                rect.center(),
                                5.0,
                                category_color(Some(c.id)),
                            );
                            ui.label(&c.name);
                            if c.is_transfer {
                                ui.label(RichText::new("transfer").small().color(NEUTRAL));
                            }
                        });
                        ui.label(c.budget.map(money::format).unwrap_or_else(|| "–".into()));
                        if n > 0 {
                            if ui
                                .link(n.to_string())
                                .on_hover_text("Show these transactions")
                                .clicked()
                            {
                                app.push(Action::ShowTransactions {
                                    period: Period::All,
                                    category: CategoryFilter::Only(c.id),
                                    search: String::new(),
                                });
                            }
                        } else {
                            ui.label(RichText::new("0").weak());
                        }
                        ui.label(crate::ui::amount_text(year_total));
                        if ui.small_button("✏ Edit").clicked() {
                            app.categories.editor = Some(Editor {
                                budget: c.budget.map(money::format_edit).unwrap_or_default(),
                                category: c.clone(),
                                merge_into: None,
                                confirm_delete: false,
                                error: None,
                            });
                        }
                        ui.end_row();
                    }
                });
        });
}

fn rules(app: &mut App, ui: &mut Ui) {
    section_heading(ui, "Rules");
    ui.label("A rule gives a category to every new transaction whose name or description contains its text. Without a rule, the app uses the category you picked last time for the same name.");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.categories.new_rule)
                .hint_text("Text, e.g. albert heijn")
                .desired_width(180.0),
        );
        ui.label("→");
        if let Some(c) = category_picker_or_new(
            app,
            ui,
            "new_rule_cat",
            app.categories.new_rule_category,
            160.0,
        ) {
            app.categories.new_rule_category = c;
        }
        let ok = !app.categories.new_rule.trim().is_empty()
            && app.categories.new_rule_category.is_some();
        if ui.add_enabled(ok, egui::Button::new("Add rule")).clicked() {
            let pattern = std::mem::take(&mut app.categories.new_rule);
            let category = app.categories.new_rule_category.unwrap_or_default();
            app.push(Action::AddRule { pattern, category });
        }
    });
    ui.horizontal(|ui| {
        if ui
            .button("Apply rules to uncategorized transactions")
            .on_hover_text("Also uses earlier choices for the same name")
            .clicked()
        {
            app.push(Action::AutoCategorize);
        }
        ui.add(
            egui::TextEdit::singleline(&mut app.categories.rule_filter)
                .hint_text("🔍 Filter rules")
                .desired_width(140.0),
        );
    });
    ui.add_space(4.0);
    if app.rules.is_empty() {
        ui.label(
            RichText::new("No rules yet. You can also make one while editing a transaction.")
                .weak(),
        );
        return;
    }
    let filter = app.categories.rule_filter.to_lowercase();
    egui::ScrollArea::vertical()
        .id_salt("rules")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            egui::Grid::new("rule_grid")
                .num_columns(4)
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.strong("Contains");
                    ui.strong("Category");
                    ui.strong("Matches");
                    ui.strong("");
                    ui.end_row();
                    for rule in app.rules.clone() {
                        let cat = category_name(&app.cats, Some(rule.category_id));
                        if !filter.is_empty()
                            && !rule.pattern.to_lowercase().contains(&filter)
                            && !cat.to_lowercase().contains(&filter)
                        {
                            continue;
                        }
                        let mut pattern = rule.pattern.clone();
                        let r =
                            ui.add(egui::TextEdit::singleline(&mut pattern).desired_width(160.0));
                        if r.changed() && !pattern.trim().is_empty() {
                            app.push(Action::UpdateRule(crate::model::Rule {
                                pattern,
                                ..rule.clone()
                            }));
                        }
                        if let Some(Some(c)) = category_picker_or_new(
                            app,
                            ui,
                            ("rule_cat", rule.id),
                            Some(rule.category_id),
                            160.0,
                        ) {
                            app.push(Action::UpdateRule(crate::model::Rule {
                                category_id: c,
                                ..rule.clone()
                            }));
                        }
                        let p = rule.pattern.to_lowercase();
                        let n = app
                            .txs
                            .iter()
                            .filter(|t| {
                                t.counterparty.to_lowercase().contains(&p)
                                    || t.description.to_lowercase().contains(&p)
                            })
                            .count();
                        ui.label(n.to_string());
                        if ui.small_button("🗑").on_hover_text("Delete rule").clicked() {
                            app.push(Action::DeleteRule(rule.id));
                        }
                        ui.end_row();
                    }
                });
        });
}

fn editor(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.categories.editor.take() else {
        return;
    };
    let mut keep = true;
    let used = app
        .txs
        .iter()
        .filter(|t| t.category_id == Some(ed.category.id))
        .count();
    let modal = egui::Modal::new(egui::Id::unique("cat_editor")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading("Edit category");
        ui.add_space(6.0);
        egui::Grid::new("cat_form").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut ed.category.name).desired_width(240.0));
            ui.end_row();
            ui.label("Monthly budget");
            ui.add(egui::TextEdit::singleline(&mut ed.budget).hint_text("none").desired_width(120.0));
            ui.end_row();
            ui.label("");
            ui.checkbox(&mut ed.category.is_transfer, "Transfer: leave out of income and spending");
            ui.end_row();
        });
        if let Some(e) = &ed.error {
            ui.colored_label(EXPENSE, e);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(RichText::new("Save").strong()).clicked() {
                let budget = ed.budget.trim();
                let parsed = if budget.is_empty() { Some(None) } else { money::parse_amount(budget).map(|b| Some(b.abs())) };
                match parsed {
                    _ if ed.category.name.trim().is_empty() => ed.error = Some("The name can't be empty".into()),
                    None => ed.error = Some("Enter the budget like 450 or 450,00, or leave it empty".into()),
                    Some(b) => {
                        let mut c = ed.category.clone();
                        c.budget = b.filter(|b| *b > 0);
                        app.push(Action::UpdateCategory(c));
                        keep = false;
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                keep = false;
            }
        });
        ui.separator();
        ui.label(RichText::new("Merge").strong());
        ui.label(RichText::new(format!("Move its {used} transactions and its rules to another category, then remove this one.")).small());
        ui.horizontal(|ui| {
            let others: Vec<Category> = app.cats.iter().filter(|c| c.id != ed.category.id).cloned().collect();
            if let Some(c) = category_picker(ui, "merge_into", ed.merge_into, &others, 180.0) {
                ed.merge_into = c;
            }
            if ui.add_enabled(ed.merge_into.is_some(), egui::Button::new("Merge")).clicked()
                && let Some(into) = ed.merge_into {
                    app.push(Action::MergeCategory { from: ed.category.id, into });
                    keep = false;
                }
        });
        ui.separator();
        if !ed.confirm_delete {
            if ui.button(RichText::new("Delete category…").color(EXPENSE)).clicked() {
                ed.confirm_delete = true;
            }
        } else {
            ui.label(format!("Delete \"{}\"? Its {used} transactions become uncategorized and its rules are removed.", ed.category.name));
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Delete").color(EXPENSE)).clicked() {
                    app.push(Action::DeleteCategory(ed.category.id));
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
        app.categories.editor = Some(ed);
    }
}
