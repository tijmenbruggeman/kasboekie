use egui::{Color32, RichText, Sense, Ui, vec2};
use egui_plot::{Bar, BarChart, Line, Plot, PlotPoints};

use crate::app::{Action, App, CategoryFilter};
use crate::model::{Period, YearMonth};
use crate::money;
use crate::stats::{self, CategoryTotal, Summary};
use crate::ui::{
    EXPENSE, INCOME, NEUTRAL, WARN, amount_text, category_color, period_picker, section_heading,
    stat_card,
};

type BarFormatter = Box<dyn Fn(&Bar, &BarChart) -> String>;

pub struct State {
    pub period: Period,
    today: YearMonth,
}

impl State {
    pub fn new(today: YearMonth) -> Self {
        Self {
            period: Period::Month(today),
            today,
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let latest = app
        .latest_month()
        .unwrap_or(app.overview.today)
        .max(app.overview.today);
    ui.horizontal(|ui| {
        period_picker(ui, &mut app.overview.period, latest, true);
    });
    ui.separator();

    if app.txs.is_empty() {
        empty_state(app, ui);
        return;
    }

    let period = app.overview.period;
    let transfer = app.transfer_categories();
    let summary = stats::summarize_period(&app.txs, period, &transfer);
    let previous = match period {
        Period::All => None,
        p => Some(stats::summarize_period(&app.txs, p.prev(), &transfer)),
    };
    // Months used for "usual" amounts: the 12 months before the period.
    let baseline: Vec<YearMonth> = match period {
        Period::Month(m) => (1..=12).map(|i| m.plus_months(-i)).collect(),
        Period::Year(y) => (1..=12).map(|m| YearMonth::new(y - 1, m)).collect(),
        Period::All => Vec::new(),
    };
    let averages = stats::category_averages(&app.txs, &baseline, &transfer);

    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        kpis(ui, &summary, previous.as_ref(), period);

        if summary.uncategorized > 0 {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "⚠ {} transactions in this period have no category yet, so the split below is incomplete.",
                        summary.uncategorized
                    ))
                    .color(WARN),
                );
                if ui.button("Categorize them").clicked() {
                    app.push(Action::ShowTransactions { period, category: CategoryFilter::Uncategorized, search: String::new() });
                }
            });
        }
        ui.add_space(8.0);

        let wide = ui.available_width() > 900.0;
        if wide {
            ui.columns(2, |cols| {
                spending(app, &mut cols[0], &summary, &averages, period);
                trend(app, &mut cols[1], period, &transfer);
                income(app, &mut cols[1], &summary, period);
                top_counterparties(app, &mut cols[1], period, &transfer);
            });
        } else {
            spending(app, ui, &summary, &averages, period);
            trend(app, ui, period, &transfer);
            income(app, ui, &summary, period);
            top_counterparties(app, ui, period, &transfer);
        }
    });
}

fn empty_state(app: &mut App, ui: &mut Ui) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new("Welcome to your kasboek").size(24.0).strong());
        ui.add_space(8.0);
        ui.label(
            "Start by importing a bank export (Rabobank CSV) or your old Kasboek workbook (.xlsx).",
        );
        ui.label("You can also drop either file on this window.");
        ui.add_space(12.0);
        if ui
            .button(RichText::new("Go to Import").size(16.0))
            .clicked()
        {
            app.tab = crate::app::Tab::Import;
        }
    });
}

fn delta_text(
    now: i64,
    before: Option<i64>,
    good_when_lower: bool,
    period: Period,
) -> Option<RichText> {
    let before = before?;
    let diff = now - before;
    if before == 0 && now == 0 {
        return None;
    }
    let what = match period {
        Period::Month(_) => "vs previous month",
        Period::Year(_) => "vs previous year",
        Period::All => return None,
    };
    let better = if good_when_lower { diff < 0 } else { diff > 0 };
    let color = if diff == 0 {
        Color32::GRAY
    } else if better {
        INCOME
    } else {
        EXPENSE
    };
    Some(RichText::new(format!("{} {what}", money::format_signed(diff))).color(color))
}

fn kpis(ui: &mut Ui, s: &Summary, prev: Option<&Summary>, period: Period) {
    ui.horizontal_wrapped(|ui| {
        stat_card(
            ui,
            "Income",
            RichText::new(money::format(s.income)).color(INCOME),
            delta_text(s.income, prev.map(|p| p.income), false, period),
        );
        stat_card(
            ui,
            "Expenses",
            RichText::new(money::format(s.expenses)).color(EXPENSE),
            delta_text(s.expenses, prev.map(|p| p.expenses), true, period),
        );
        stat_card(
            ui,
            "Net",
            amount_text(s.net()),
            delta_text(s.net(), prev.map(|p| p.net()), false, period),
        );
        stat_card(
            ui,
            "Saved",
            RichText::new(
                s.savings_rate()
                    .map(|r| format!("{r:.0}%"))
                    .unwrap_or_else(|| "–".into()),
            ),
            Some(RichText::new("of income left over").weak()),
        );
        if s.transfers != 0 {
            stat_card(
                ui,
                "Savings & investments",
                RichText::new(money::format(-s.transfers)).color(NEUTRAL),
                Some(RichText::new("moved, not counted as spending").weak()),
            );
        }
        if let Period::Year(_) = period {
            stat_card(
                ui,
                "Avg. expenses / month",
                RichText::new(money::format(s.expenses / 12)).color(EXPENSE),
                None,
            );
        }
    });
}

fn spending(
    app: &mut App,
    ui: &mut Ui,
    s: &Summary,
    averages: &std::collections::HashMap<Option<i64>, i64>,
    period: Period,
) {
    section_heading(ui, "Spending by category");
    if s.expense_categories.is_empty() {
        ui.label(RichText::new("No spending in this period.").weak());
        return;
    }
    let max = s
        .expense_categories
        .iter()
        .map(|c| -c.total)
        .max()
        .unwrap_or(1)
        .max(1);
    let show_avg = !matches!(period, Period::All);
    ui.label(
        RichText::new(if show_avg {
            match period {
                Period::Month(_) => "Bars show this month; the marker shows your monthly average over the 12 months before. Click a row to see its transactions.",
                _ => "Bars show this year; the marker shows the previous year. Click a row to see its transactions.",
            }
        } else {
            "Click a row to see its transactions."
        })
        .small()
        .weak(),
    );
    ui.add_space(4.0);
    for ct in &s.expense_categories {
        let usual = averages
            .get(&ct.category)
            .map(|a| -a * period.months() as i64)
            .filter(|a| *a > 0);
        let budget = app
            .cats
            .iter()
            .find(|c| Some(c.id) == ct.category)
            .and_then(|c| c.budget)
            .map(|b| b * period.months() as i64);
        if category_row(app, ui, ct, s.expenses, max, usual, budget) {
            app.push(Action::ShowTransactions {
                period,
                category: ct
                    .category
                    .map(CategoryFilter::Only)
                    .unwrap_or(CategoryFilter::Uncategorized),
                search: String::new(),
            });
        }
    }
}

/// One clickable row: name, bar, amount, share. Returns true when clicked.
fn category_row(
    app: &App,
    ui: &mut Ui,
    ct: &CategoryTotal,
    total: i64,
    max: i64,
    usual: Option<i64>,
    budget: Option<i64>,
) -> bool {
    let spent = -ct.total;
    let height = 26.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    if response.hovered() {
        painter.rect_filled(rect, 4, visuals.widgets.hovered.weak_bg_fill);
    }
    let name_w = 150.0_f32.min(rect.width() * 0.3);
    let amount_w = 190.0;
    let bar_left = rect.left() + name_w + 8.0;
    let bar_right = (rect.right() - amount_w).max(bar_left + 20.0);
    let scale_max = max.max(usual.unwrap_or(0)).max(budget.unwrap_or(0)) as f32;
    let bar_w = (bar_right - bar_left) * (spent as f32 / scale_max);
    let color = category_color(ct.category);
    let text_color = visuals.text_color();
    let font = egui::FontId::proportional(14.0);

    painter.circle_filled(egui::pos2(rect.left() + 8.0, rect.center().y), 5.0, color);
    let name = app.category_name(ct.category);
    painter.text(
        egui::pos2(rect.left() + 18.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if name.chars().count() > 18 {
            format!("{}…", name.chars().take(17).collect::<String>())
        } else {
            name
        },
        font.clone(),
        text_color,
    );
    let bar = egui::Rect::from_min_size(
        egui::pos2(bar_left, rect.top() + 5.0),
        vec2(bar_w.max(2.0), height - 10.0),
    );
    let over_budget = budget.is_some_and(|b| spent > b);
    painter.rect_filled(bar, 3, if over_budget { EXPENSE } else { color });
    if let Some(b) = budget {
        let x = bar_left + (bar_right - bar_left) * (b as f32 / scale_max);
        painter.line_segment(
            [
                egui::pos2(x, rect.top() + 2.0),
                egui::pos2(x, rect.bottom() - 2.0),
            ],
            egui::Stroke::new(2.0, WARN),
        );
    }
    if let Some(u) = usual {
        let x = bar_left + (bar_right - bar_left) * (u as f32 / scale_max);
        painter.line_segment(
            [
                egui::pos2(x, rect.top() + 3.0),
                egui::pos2(x, rect.bottom() - 3.0),
            ],
            egui::Stroke::new(2.0, text_color.gamma_multiply(0.6)),
        );
    }
    let pct = if total > 0 {
        spent as f64 / total as f64 * 100.0
    } else {
        0.0
    };
    painter.text(
        egui::pos2(rect.right() - 60.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        money::format(spent),
        egui::FontId::monospace(13.0),
        text_color,
    );
    painter.text(
        egui::pos2(rect.right() - 4.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        format!("{pct:.0}%"),
        egui::FontId::proportional(12.0),
        visuals.weak_text_color(),
    );
    let mut tip = format!("{} transactions", ct.count);
    if let Some(u) = usual {
        let diff = spent - u;
        tip += &format!(
            "\nUsual: {} ({})",
            money::format(u),
            money::format_signed(diff)
        );
    }
    if let Some(b) = budget {
        tip += &format!(
            "\nBudget: {} ({} left)",
            money::format(b),
            money::format(b - spent)
        );
    }
    response.on_hover_text(tip).clicked()
}

fn months_for_chart(app: &App, period: Period) -> Vec<YearMonth> {
    match period {
        Period::Month(m) => (0..12).rev().map(|i| m.plus_months(-i)).collect(),
        Period::Year(y) => (1..=12).map(|m| YearMonth::new(y, m)).collect(),
        Period::All => {
            let first = app.txs.iter().map(|t| t.month()).min();
            let last = app.latest_month();
            match (first, last) {
                (Some(mut f), Some(l)) => {
                    let mut v = Vec::new();
                    while f <= l {
                        v.push(f);
                        f = f.next();
                    }
                    v
                }
                _ => Vec::new(),
            }
        }
    }
}

fn trend(app: &mut App, ui: &mut Ui, period: Period, transfer: &std::collections::HashSet<i64>) {
    let months = months_for_chart(app, period);
    section_heading(
        ui,
        match period {
            Period::Month(_) => "Last 12 months",
            Period::Year(_) => "Month by month",
            Period::All => "All months",
        },
    );
    let summaries = stats::monthly(&app.txs, &months, transfer);
    let selected = match period {
        Period::Month(m) => Some(m),
        _ => None,
    };
    let euros = |c: i64| c as f64 / 100.0;
    let income: Vec<Bar> = summaries
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let dim = selected.is_some() && selected != Some(months[i]);
            Bar::new(i as f64, euros(s.income))
                .width(0.7)
                .name(months[i].label())
                .fill(if dim {
                    INCOME.gamma_multiply(0.4)
                } else {
                    INCOME
                })
        })
        .collect();
    let expenses: Vec<Bar> = summaries
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let dim = selected.is_some() && selected != Some(months[i]);
            Bar::new(i as f64, -euros(s.expenses))
                .width(0.7)
                .name(months[i].label())
                .fill(if dim {
                    EXPENSE.gamma_multiply(0.4)
                } else {
                    EXPENSE
                })
        })
        .collect();
    let net: PlotPoints = summaries
        .iter()
        .enumerate()
        .map(|(i, s)| [i as f64, euros(s.net())])
        .collect();
    let labels: Vec<String> = months
        .iter()
        .enumerate()
        .map(|(i, m)| {
            if months.len() > 24 {
                if m.month == 1 {
                    m.year.to_string()
                } else {
                    String::new()
                }
            } else if m.month == 1 || (i == 0 && m.month < 11) {
                format!("{} '{:02}", m.short_name(), m.year % 100)
            } else {
                m.short_name().to_owned()
            }
        })
        .collect();
    let n = months.len();
    ui.horizontal(|ui| {
        for (color, label) in [(INCOME, "Income"), (EXPENSE, "Expenses"), (NEUTRAL, "Net")] {
            let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().rect_filled(rect, 2, color);
            ui.label(RichText::new(label).small());
        }
    });
    let response = Plot::new(("trend", months.len()))
        .height(240.0)
        .x_grid_spacer(move |_| {
            (0..n)
                .map(|i| egui_plot::GridMark {
                    value: i as f64,
                    step_size: 1.0,
                })
                .collect()
        })
        .allow_zoom(false)
        .allow_drag(false)
        .allow_scroll(false)
        .allow_boxed_zoom(false)
        .show_grid([false, true])
        .custom_x_axes(vec![
            egui_plot::AxisHints::new_x()
                .label_spacing(28.0..=36.0)
                .formatter(move |mark, _| {
                    let i = mark.value.round();
                    if (mark.value - i).abs() > 0.01 || i < 0.0 {
                        return String::new();
                    }
                    labels.get(i as usize).cloned().unwrap_or_default()
                }),
        ])
        .y_axis_formatter(|mark, _| money::format_short((mark.value * 100.0) as i64))
        .label_formatter(|pos| match pos {
            egui_plot::HoverPosition::NearDataPoint {
                plot_name,
                position,
                ..
            } => Some(format!(
                "{plot_name}\n{}",
                money::format((position.y * 100.0).round() as i64)
            )),
            egui_plot::HoverPosition::Elsewhere { .. } => None,
        })
        .show(ui, |plot| {
            let fmt = |what: &'static str| -> BarFormatter {
                Box::new(move |bar, _| {
                    format!(
                        "{}\n{what}: {}",
                        bar.name,
                        money::format((bar.value.abs() * 100.0).round() as i64)
                    )
                })
            };
            plot.bar_chart(
                BarChart::new("Income", income)
                    .color(INCOME)
                    .element_formatter(fmt("Income")),
            );
            plot.bar_chart(
                BarChart::new("Expenses", expenses)
                    .color(EXPENSE)
                    .element_formatter(fmt("Expenses")),
            );
            plot.line(Line::new("Net", net).color(NEUTRAL).width(2.0));
        });
    if response.response.clicked()
        && let Some(p) = response.response.hover_pos()
    {
        let x = response.transform.value_from_position(p).x.round();
        if x >= 0.0 && (x as usize) < months.len() {
            app.overview.period = Period::Month(months[x as usize]);
        }
    }
    ui.label(
        RichText::new("Click a month in the chart to open it.")
            .small()
            .weak(),
    );
}

fn income(app: &mut App, ui: &mut Ui, s: &Summary, period: Period) {
    section_heading(ui, "Income");
    if s.income_categories.is_empty() {
        ui.label(RichText::new("No income in this period.").weak());
        return;
    }
    egui::Grid::new("income")
        .num_columns(2)
        .striped(true)
        .min_col_width(120.0)
        .show(ui, |ui| {
            for ct in &s.income_categories {
                let name = app.category_name(ct.category);
                if ui
                    .link(name)
                    .on_hover_text(format!("{} transactions", ct.count))
                    .clicked()
                {
                    app.push(Action::ShowTransactions {
                        period,
                        category: ct
                            .category
                            .map(CategoryFilter::Only)
                            .unwrap_or(CategoryFilter::Uncategorized),
                        search: String::new(),
                    });
                }
                ui.label(amount_text(ct.total));
                ui.end_row();
            }
        });
}

fn top_counterparties(
    app: &mut App,
    ui: &mut Ui,
    period: Period,
    transfer: &std::collections::HashSet<i64>,
) {
    section_heading(ui, "Where the money went");
    let top = stats::top_spenders(
        app.txs.iter().filter(|t| period.contains(t.date)),
        transfer,
        10,
    );
    if top.is_empty() {
        ui.label(RichText::new("Nothing spent in this period.").weak());
        return;
    }
    egui::Grid::new("top")
        .num_columns(3)
        .striped(true)
        .min_col_width(60.0)
        .show(ui, |ui| {
            for cp in top {
                if ui
                    .link(&cp.name)
                    .on_hover_text("Show these transactions")
                    .clicked()
                {
                    let search = crate::categorize::words(&cp.name)
                        .first()
                        .cloned()
                        .unwrap_or(cp.name.clone());
                    app.push(Action::ShowTransactions {
                        period,
                        category: CategoryFilter::All,
                        search,
                    });
                }
                ui.label(RichText::new(format!("{}×", cp.count)).weak());
                ui.label(amount_text(cp.total));
                ui.end_row();
            }
        });
}
