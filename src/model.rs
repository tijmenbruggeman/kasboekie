use chrono::{Datelike, NaiveDate};

pub type Id = i64;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: Id,
    pub name: String,
    /// Own IBAN, used to match bank imports to this account. May be empty.
    pub iban: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Category {
    pub id: Id,
    pub name: String,
    /// Monthly budget in cents (a positive number for an expense budget).
    pub budget: Option<i64>,
    /// Transfers between own accounts, savings and investments: shown, but
    /// left out of income and expense totals.
    pub is_transfer: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: Id,
    /// Case-insensitive text that must appear in the counterparty or description.
    pub pattern: String,
    pub category_id: Id,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transaction {
    pub id: Id,
    pub date: NaiveDate,
    /// Cents; negative is money going out.
    pub amount: i64,
    pub counterparty: String,
    pub description: String,
    pub category_id: Option<Id>,
    pub account_id: Option<Id>,
    pub note: String,
    pub counter_iban: String,
    /// Stable key from the source (bank sequence number, sheet row) that
    /// prevents importing the same line twice.
    pub import_key: Option<String>,
}

impl Transaction {
    pub fn month(&self) -> YearMonth {
        YearMonth::of(self.date)
    }
}

/// A transaction that is not stored yet.
#[derive(Clone, Debug, PartialEq)]
pub struct NewTransaction {
    pub date: NaiveDate,
    pub amount: i64,
    pub counterparty: String,
    pub description: String,
    pub category_id: Option<Id>,
    pub account_id: Option<Id>,
    pub note: String,
    pub counter_iban: String,
    pub import_key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct YearMonth {
    pub year: i32,
    pub month: u32,
}

impl YearMonth {
    pub fn new(year: i32, month: u32) -> Self {
        debug_assert!((1..=12).contains(&month));
        Self { year, month }
    }

    pub fn of(date: NaiveDate) -> Self {
        Self::new(date.year(), date.month())
    }

    pub fn prev(self) -> Self {
        if self.month == 1 {
            Self::new(self.year - 1, 12)
        } else {
            Self::new(self.year, self.month - 1)
        }
    }

    pub fn next(self) -> Self {
        if self.month == 12 {
            Self::new(self.year + 1, 1)
        } else {
            Self::new(self.year, self.month + 1)
        }
    }

    pub fn plus_months(self, months: i32) -> Self {
        let idx = self.year * 12 + self.month as i32 - 1 + months;
        Self::new(idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
    }

    pub fn first_day(self) -> NaiveDate {
        NaiveDate::from_ymd_opt(self.year, self.month, 1).expect("valid month")
    }

    pub fn days(self) -> u32 {
        (self.next().first_day() - self.first_day()).num_days() as u32
    }

    /// The same day in this month, clamped to the month's last day.
    pub fn day(self, day: u32) -> NaiveDate {
        let d = day.clamp(1, self.days());
        NaiveDate::from_ymd_opt(self.year, self.month, d).expect("valid day")
    }

    pub fn short_name(self) -> &'static str {
        MONTHS_SHORT[(self.month - 1) as usize]
    }

    pub fn long_name(self) -> &'static str {
        MONTHS_LONG[(self.month - 1) as usize]
    }

    pub fn label(self) -> String {
        format!("{} {}", self.long_name(), self.year)
    }
}

pub const MONTHS_SHORT: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub const MONTHS_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A span of time the overview and filters work on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Month(YearMonth),
    Year(i32),
    All,
}

impl Period {
    pub fn contains(&self, date: NaiveDate) -> bool {
        match *self {
            Period::Month(ym) => YearMonth::of(date) == ym,
            Period::Year(y) => date.year() == y,
            Period::All => true,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Period::Month(ym) => Period::Month(ym.prev()),
            Period::Year(y) => Period::Year(y - 1),
            Period::All => Period::All,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Period::Month(ym) => Period::Month(ym.next()),
            Period::Year(y) => Period::Year(y + 1),
            Period::All => Period::All,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Period::Month(ym) => ym.label(),
            Period::Year(y) => y.to_string(),
            Period::All => "All time".to_owned(),
        }
    }

    /// Number of months in the period, used for monthly averages.
    pub fn months(&self) -> u32 {
        match self {
            Period::Month(_) => 1,
            Period::Year(_) => 12,
            Period::All => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_month_arithmetic() {
        let jan = YearMonth::new(2026, 1);
        assert_eq!(jan.prev(), YearMonth::new(2025, 12));
        assert_eq!(YearMonth::new(2025, 12).next(), jan);
        assert_eq!(jan.plus_months(-13), YearMonth::new(2024, 12));
        assert_eq!(jan.plus_months(11), YearMonth::new(2026, 12));
        assert_eq!(YearMonth::new(2024, 2).days(), 29);
        assert_eq!(
            YearMonth::new(2026, 2).day(31),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()
        );
    }

    #[test]
    fn period_contains() {
        let d = NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
        assert!(Period::Month(YearMonth::new(2026, 11)).contains(d));
        assert!(!Period::Month(YearMonth::new(2026, 10)).contains(d));
        assert!(Period::Year(2026).contains(d));
        assert!(Period::All.contains(d));
    }
}
