//! One-time import of the old "Familie Kasboek" workbook: one sheet per month
//! named `MM-YYYY` (or `MM-YY` in the oldest years) with the columns
//! Datum, Bedrag, Locatie, Categorie and, from 2018 on, Betaling.
//!
//! Sheets without a Betaling column are from the years in which only
//! expenses were written down, as positive numbers; those are negated.

use std::path::Path;

use anyhow::{Context, Result};
use calamine::{Data, Reader, open_workbook_auto};
use chrono::{Datelike, NaiveDate};

use crate::model::YearMonth;
use crate::money;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    Number(f64),
    Text(String),
    Date(NaiveDate),
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub sheet: String,
    /// Row number as shown in Excel (1-based).
    pub row: u32,
    pub date: NaiveDate,
    pub amount: i64,
    pub counterparty: String,
    pub category: Option<String>,
    pub account: Option<String>,
    pub note: String,
}

impl HistoryRow {
    pub fn import_key(&self) -> String {
        format!("xlsx:{}:{}", self.sheet, self.row)
    }
}

#[derive(Debug, Default)]
pub struct History {
    pub rows: Vec<HistoryRow>,
    pub sheets: usize,
    pub skipped_rows: usize,
    /// Rows whose date fell outside the sheet's month and was moved into it.
    pub fixed_dates: usize,
}

pub fn read(path: &Path) -> Result<History> {
    let mut workbook =
        open_workbook_auto(path).with_context(|| format!("opening {}", path.display()))?;
    let mut history = History::default();
    for name in workbook.sheet_names() {
        let Some(month) = sheet_month(&name) else {
            continue;
        };
        let range = workbook
            .worksheet_range(&name)
            .with_context(|| format!("reading sheet {name}"))?;
        let Some((rows, cols)) = range.end().map(|(r, c)| (r + 1, c + 1)) else {
            continue;
        };
        let grid: Vec<Vec<Cell>> = (0..rows)
            .map(|r| {
                (0..cols.min(8))
                    .map(|c| convert(range.get_value((r, c))))
                    .collect()
            })
            .collect();
        parse_sheet(&name, month, &grid, &mut history);
        history.sheets += 1;
    }
    history.rows.sort_by_key(|r| r.date);
    Ok(history)
}

fn convert(value: Option<&Data>) -> Cell {
    match value {
        None | Some(Data::Empty) | Some(Data::Error(_)) => Cell::Empty,
        Some(Data::Int(i)) => Cell::Number(*i as f64),
        Some(Data::Float(f)) => Cell::Number(*f),
        Some(Data::Bool(_)) => Cell::Empty,
        Some(Data::String(s)) => Cell::Text(s.clone()),
        Some(Data::DateTime(dt)) => dt
            .as_datetime()
            .map(|d| Cell::Date(d.date()))
            .unwrap_or(Cell::Empty),
        Some(Data::DateTimeIso(s)) => {
            NaiveDate::parse_from_str(s.get(..10).unwrap_or(s), "%Y-%m-%d")
                .map(Cell::Date)
                .unwrap_or(Cell::Empty)
        }
        Some(Data::DurationIso(_)) => Cell::Empty,
    }
}

/// `11-2026` → November 2026, `03-15` → March 2015. Yearly sheets (`2018`) are skipped.
pub fn sheet_month(name: &str) -> Option<YearMonth> {
    let (m, y) = name.trim().split_once('-')?;
    if m.len() != 2 || !(y.len() == 2 || y.len() == 4) {
        return None;
    }
    let month: u32 = m.parse().ok()?;
    let mut year: i32 = y.parse().ok()?;
    if y.len() == 2 {
        year += 2000;
    }
    (1..=12)
        .contains(&month)
        .then(|| YearMonth::new(year, month))
}

pub fn parse_sheet(name: &str, month: YearMonth, grid: &[Vec<Cell>], out: &mut History) {
    let Some(header) = grid.first() else { return };
    let find = |label: &str| {
        header
            .iter()
            .position(|c| matches!(c, Cell::Text(t) if t.trim().eq_ignore_ascii_case(label)))
    };
    let c_category = find("Categorie");
    let c_account = find("Betaling");
    let c_who = find("Wie");
    // Before the Betaling column existed, only expenses were kept, as positive numbers.
    let signed = c_account.is_some();

    let cell = |row: &Vec<Cell>, c: Option<usize>| {
        c.and_then(|c| row.get(c)).cloned().unwrap_or(Cell::Empty)
    };
    let text = |row: &Vec<Cell>, c: Option<usize>| match cell(row, c) {
        Cell::Text(t) => t.trim().to_owned(),
        Cell::Number(n) => n.to_string(),
        _ => String::new(),
    };

    for (i, row) in grid.iter().enumerate().skip(1) {
        let amount = match cell(row, Some(1)) {
            Cell::Number(n) => Some(money::from_f64(n)),
            Cell::Text(t) => money::parse_amount(&t),
            _ => None,
        };
        let counterparty = text(row, Some(2));
        let category = Some(text(row, c_category)).filter(|s| !s.is_empty());
        let Some(amount) = amount.filter(|a| *a != 0) else {
            if !counterparty.is_empty() || category.is_some() {
                out.skipped_rows += 1;
            }
            continue;
        };
        let raw_date = match cell(row, Some(0)) {
            Cell::Date(d) => Some(d),
            Cell::Text(t) => parse_text_date(&t),
            Cell::Number(n) => excel_serial_date(n),
            Cell::Empty => None,
        };
        let date = match raw_date {
            Some(d) if YearMonth::of(d) == month => d,
            Some(d) => {
                out.fixed_dates += 1;
                month.day(d.day())
            }
            None => {
                out.fixed_dates += 1;
                month.day(1)
            }
        };
        let who = text(row, c_who);
        out.rows.push(HistoryRow {
            sheet: name.to_owned(),
            row: i as u32 + 1,
            date,
            amount: if signed { amount } else { -amount },
            counterparty,
            category,
            account: Some(text(row, c_account)).filter(|s| !s.is_empty()),
            note: if who.is_empty() {
                String::new()
            } else {
                format!("Wie: {who}")
            },
        });
    }
}

fn parse_text_date(t: &str) -> Option<NaiveDate> {
    let t = t.trim();
    ["%d-%m-%Y", "%d-%m-%y", "%Y-%m-%d", "%d/%m/%Y"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(t, f).ok())
}

fn excel_serial_date(n: f64) -> Option<NaiveDate> {
    if !(20000.0..80000.0).contains(&n) {
        return None;
    }
    NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_days(chrono::Days::new(n as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Cell {
        Cell::Text(s.into())
    }
    fn d(y: i32, m: u32, day: u32) -> Cell {
        Cell::Date(NaiveDate::from_ymd_opt(y, m, day).unwrap())
    }

    #[test]
    fn sheet_names() {
        assert_eq!(sheet_month("11-2026"), Some(YearMonth::new(2026, 11)));
        assert_eq!(sheet_month("03-15"), Some(YearMonth::new(2015, 3)));
        assert_eq!(sheet_month("2018"), None);
        assert_eq!(sheet_month("Kasboek Info"), None);
        assert_eq!(sheet_month("13-2020"), None);
    }

    #[test]
    fn modern_sheet_keeps_signs_and_fixes_dates() {
        let grid = vec![
            vec![
                t("Datum"),
                Cell::Number(-1.0),
                t("Locatie"),
                t("Categorie"),
                t("Betaling"),
            ],
            vec![
                d(2026, 12, 1),
                Cell::Number(-58.08),
                t("Lidl"),
                t("Boodschappen"),
                t("Betaalrekening"),
            ],
            vec![
                d(2026, 11, 13),
                Cell::Number(2000.0),
                t("Werk"),
                t("Salaris"),
                Cell::Empty,
            ],
            vec![
                t("02-12-0206"),
                Cell::Number(-1.12),
                t("Rabobank"),
                t("Betaalrekeningen"),
                Cell::Empty,
            ],
            vec![
                Cell::Empty,
                Cell::Empty,
                Cell::Empty,
                Cell::Empty,
                Cell::Empty,
            ],
            vec![
                d(2026, 11, 14),
                t("abc"),
                t("Typo"),
                t("Overig"),
                Cell::Empty,
            ],
        ];
        let mut h = History::default();
        parse_sheet("11-2026", YearMonth::new(2026, 11), &grid, &mut h);
        assert_eq!(h.rows.len(), 3);
        assert_eq!(h.skipped_rows, 1);
        assert_eq!(h.fixed_dates, 2);
        let lidl = &h.rows[0];
        assert_eq!(lidl.date, NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
        assert_eq!(lidl.amount, -5808);
        assert_eq!(lidl.category.as_deref(), Some("Boodschappen"));
        assert_eq!(lidl.account.as_deref(), Some("Betaalrekening"));
        assert_eq!(lidl.import_key(), "xlsx:11-2026:2");
        assert_eq!(h.rows[1].amount, 200000);
        assert_eq!(h.rows[1].account, None);
        assert_eq!(
            h.rows[2].date,
            NaiveDate::from_ymd_opt(2026, 11, 2).unwrap()
        );
    }

    #[test]
    fn old_sheet_negates_expenses() {
        let grid = vec![
            vec![
                t("Datum"),
                t("Bedrag"),
                t("Locatie"),
                t("Categorie"),
                t("Wie"),
            ],
            vec![
                d(2015, 11, 3),
                Cell::Number(17.3),
                t("Lidl"),
                t("Boodschappen"),
                t("Samen"),
            ],
        ];
        let mut h = History::default();
        parse_sheet("11-15", YearMonth::new(2015, 11), &grid, &mut h);
        assert_eq!(h.rows[0].amount, -1730);
        assert_eq!(h.rows[0].note, "Wie: Samen");
    }
}
