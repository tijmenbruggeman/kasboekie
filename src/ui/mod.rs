//! Shared widgets and colors.

pub mod accounts;
pub mod categories;
pub mod cells;
pub mod import;
pub mod overview;
pub mod transactions;

use chrono::{Datelike, NaiveDate};
use egui::{Color32, RichText, Ui};

use crate::app::App;
use crate::model::{Category, Id, Period, YearMonth};
use crate::money;

pub const INCOME: Color32 = Color32::from_rgb(46, 160, 92);
pub const EXPENSE: Color32 = Color32::from_rgb(214, 76, 76);
pub const NEUTRAL: Color32 = Color32::from_rgb(120, 140, 170);
pub const WARN: Color32 = Color32::from_rgb(222, 150, 40);

const PALETTE: [Color32; 12] = [
    Color32::from_rgb(76, 120, 168),
    Color32::from_rgb(245, 133, 24),
    Color32::from_rgb(84, 162, 75),
    Color32::from_rgb(228, 87, 86),
    Color32::from_rgb(114, 183, 178),
    Color32::from_rgb(238, 202, 59),
    Color32::from_rgb(178, 121, 162),
    Color32::from_rgb(255, 157, 166),
    Color32::from_rgb(157, 117, 93),
    Color32::from_rgb(200, 120, 40),
    Color32::from_rgb(99, 110, 250),
    Color32::from_rgb(0, 160, 200),
];

pub fn category_color(id: Option<Id>) -> Color32 {
    match id {
        Some(id) => PALETTE[(id.unsigned_abs() as usize * 7) % PALETTE.len()],
        None => Color32::GRAY,
    }
}

pub fn amount_color(cents: i64) -> Color32 {
    if cents < 0 {
        EXPENSE
    } else if cents > 0 {
        INCOME
    } else {
        Color32::GRAY
    }
}

pub fn amount_text(cents: i64) -> RichText {
    RichText::new(money::format(cents))
        .color(amount_color(cents))
        .monospace()
}

pub fn category_name(cats: &[Category], id: Option<Id>) -> String {
    match id {
        None => "Uncategorized".to_owned(),
        Some(id) => cats
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "?".into()),
    }
}

/// What was chosen in a category dropdown.
enum Picked {
    Category(Option<Id>),
    /// Create a category with this name.
    New(String),
}

/// A category dropdown with a type-to-filter box. Returns the new value when
/// the user picks something.
pub fn category_picker(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    current: Option<Id>,
    cats: &[Category],
    width: f32,
) -> Option<Option<Id>> {
    match category_dropdown(ui, id_salt, current, cats, width, false)? {
        Picked::Category(c) => Some(c),
        Picked::New(_) => None,
    }
}

/// Like [`category_picker`], and typing a name that doesn't exist yet offers
/// to create that category.
pub fn category_picker_or_new(
    app: &mut App,
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    current: Option<Id>,
    width: f32,
) -> Option<Option<Id>> {
    match category_dropdown(ui, id_salt, current, &app.cats, width, true)? {
        Picked::Category(c) => Some(c),
        Picked::New(name) => app.create_category(&name).map(Some),
    }
}

fn category_dropdown(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    current: Option<Id>,
    cats: &[Category],
    width: f32,
    allow_new: bool,
) -> Option<Picked> {
    let id = ui.make_persistent_id(id_salt);
    let filter_id = id.with("filter");
    let mut picked = None;
    let selected = category_name(cats, current);
    let text = if current.is_none() {
        RichText::new(selected).italics().color(WARN)
    } else {
        RichText::new(selected)
    };
    let response = egui::ComboBox::from_id_salt(id)
        .selected_text(text)
        .width(width)
        .height(320.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            let mut filter: String = ui.data_mut(|d| d.get_temp(filter_id).unwrap_or_default());
            let edit = ui.add(
                egui::TextEdit::singleline(&mut filter)
                    .hint_text("Type to filter…")
                    .desired_width(width),
            );
            if !edit.has_focus() && filter.is_empty() {
                edit.request_focus();
            }
            let needle = filter.to_lowercase();
            let matches: Vec<&Category> = cats
                .iter()
                .filter(|c| needle.is_empty() || c.name.to_lowercase().contains(&needle))
                .collect();
            let new = allow_new
                .then(|| cells::new_choice(cats.iter().map(|c| c.name.as_str()), &filter))
                .flatten();
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                picked = match matches.first() {
                    Some(first) => Some(Picked::Category(Some(first.id))),
                    None => new.clone().map(Picked::New),
                };
            }
            ui.separator();
            if needle.is_empty()
                && ui
                    .selectable_label(current.is_none(), RichText::new("Uncategorized").italics())
                    .clicked()
            {
                picked = Some(Picked::Category(None));
            }
            let any_match = !matches.is_empty();
            for c in matches {
                let label = ui.selectable_label(current == Some(c.id), &c.name);
                if label.clicked() {
                    picked = Some(Picked::Category(Some(c.id)));
                }
            }
            if let Some(name) = new {
                if any_match {
                    ui.separator();
                }
                if ui
                    .selectable_label(false, cells::new_choice_label(&name))
                    .clicked()
                {
                    picked = Some(Picked::New(name));
                }
            }
            ui.data_mut(|d| d.insert_temp(filter_id, filter));
        });
    if picked.is_some() {
        ui.data_mut(|d| d.remove::<String>(filter_id));
        egui::Popup::close_all(ui.ctx());
    }
    if response.inner.is_none() {
        // Closed: forget any half-typed filter.
        ui.data_mut(|d| d.remove::<String>(filter_id));
    }
    picked.filter(|p| !matches!(p, Picked::Category(c) if *c == current))
}

/// ◀ label ▶ with Month / Year / All switch.
pub fn period_picker(ui: &mut Ui, period: &mut Period, latest: YearMonth, allow_all: bool) {
    ui.horizontal(|ui| {
        let current_month = match *period {
            Period::Month(m) => m,
            Period::Year(y) => YearMonth::new(y, if y == latest.year { latest.month } else { 12 }),
            Period::All => latest,
        };
        if ui
            .selectable_label(matches!(period, Period::Month(_)), "Month")
            .clicked()
        {
            *period = Period::Month(current_month);
        }
        if ui
            .selectable_label(matches!(period, Period::Year(_)), "Year")
            .clicked()
        {
            *period = Period::Year(current_month.year);
        }
        if allow_all
            && ui
                .selectable_label(matches!(period, Period::All), "All")
                .clicked()
        {
            *period = Period::All;
        }
        if !matches!(period, Period::All) {
            ui.separator();
            if ui.button("◀").on_hover_text("Previous").clicked() {
                *period = period.prev();
            }
            ui.label(RichText::new(period.label()).strong().size(16.0));
            if ui.button("▶").on_hover_text("Next").clicked() {
                *period = period.next();
            }
        }
    });
}

pub fn date_picker(ui: &mut Ui, id_salt: &str, date: &mut NaiveDate) {
    let mut d = to_jiff(*date);
    ui.add(
        egui_extras::DatePickerButton::new(&mut d)
            .id_salt(id_salt)
            .format("%d-%m-%Y")
            .calendar_week(false),
    );
    if let Some(nd) = from_jiff(d) {
        *date = nd;
    }
}

fn to_jiff(d: NaiveDate) -> jiff::civil::Date {
    jiff::civil::Date::new(d.year() as i16, d.month() as i8, d.day() as i8).unwrap_or_default()
}

fn from_jiff(d: jiff::civil::Date) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(d.year() as i32, d.month() as u32, d.day() as u32)
}

/// A small card with a caption above a big number.
pub fn stat_card(ui: &mut Ui, caption: &str, value: RichText, sub: Option<RichText>) {
    egui::Frame::group(ui.style())
        .inner_margin(12)
        .corner_radius(8)
        .show(ui, |ui| {
            ui.set_min_width(150.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(caption).small().weak());
                ui.label(value.size(22.0).strong());
                if let Some(sub) = sub {
                    ui.label(sub.small());
                }
            });
        });
}

pub fn section_heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(text).strong().size(16.0));
    ui.add_space(2.0);
}

pub fn setup_style(ctx: &egui::Context) {
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        // Labels must not swallow clicks: a click on a table cell starts editing it.
        style.interaction.selectable_labels = false;
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        for (text_style, size) in [
            (egui::TextStyle::Body, 14.0),
            (egui::TextStyle::Button, 14.0),
            (egui::TextStyle::Monospace, 13.5),
            (egui::TextStyle::Small, 11.5),
            (egui::TextStyle::Heading, 20.0),
        ] {
            if let Some(font) = style.text_styles.get_mut(&text_style) {
                font.size = size;
            }
        }
    });
}
