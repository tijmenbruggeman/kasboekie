//! Numbers for the overview screen.

use std::collections::{HashMap, HashSet};

use crate::categorize::words;
use crate::model::{Id, Period, Transaction, YearMonth};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CategoryTotal {
    pub category: Option<Id>,
    /// Signed sum in cents.
    pub total: i64,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// Money in, in cents (≥ 0).
    pub income: i64,
    /// Money out, in cents (≥ 0).
    pub expenses: i64,
    /// Net movement in transfer categories (savings, investments).
    pub transfers: i64,
    /// Expense categories, biggest first.
    pub expense_categories: Vec<CategoryTotal>,
    /// Income categories, biggest first.
    pub income_categories: Vec<CategoryTotal>,
    pub uncategorized: usize,
    pub count: usize,
}

impl Summary {
    pub fn net(&self) -> i64 {
        self.income - self.expenses
    }

    /// Share of income that was not spent, in percent.
    pub fn savings_rate(&self) -> Option<f64> {
        (self.income > 0).then(|| self.net() as f64 / self.income as f64 * 100.0)
    }
}

/// Totals per category: a refund lowers its category's spending instead of
/// counting as income. Uncategorized lines count by their own sign.
pub fn summarize<'a>(
    txs: impl IntoIterator<Item = &'a Transaction>,
    transfer: &HashSet<Id>,
) -> Summary {
    let mut per_cat: HashMap<Id, CategoryTotal> = HashMap::new();
    let mut unc_in = CategoryTotal::default();
    let mut unc_out = CategoryTotal::default();
    let mut s = Summary::default();
    for tx in txs {
        s.count += 1;
        match tx.category_id {
            Some(c) if transfer.contains(&c) => s.transfers += tx.amount,
            Some(c) => {
                let e = per_cat.entry(c).or_insert_with(|| CategoryTotal {
                    category: Some(c),
                    ..Default::default()
                });
                e.total += tx.amount;
                e.count += 1;
            }
            None => {
                s.uncategorized += 1;
                let e = if tx.amount >= 0 {
                    &mut unc_in
                } else {
                    &mut unc_out
                };
                e.total += tx.amount;
                e.count += 1;
            }
        }
    }
    for ct in per_cat.into_values().chain([unc_in, unc_out]) {
        if ct.total > 0 {
            s.income += ct.total;
            s.income_categories.push(ct);
        } else if ct.total < 0 {
            s.expenses -= ct.total;
            s.expense_categories.push(ct);
        }
    }
    s.expense_categories.sort_by_key(|c| (c.total, c.category));
    s.income_categories
        .sort_by_key(|c| (std::cmp::Reverse(c.total), c.category));
    s
}

pub fn summarize_period(txs: &[Transaction], period: Period, transfer: &HashSet<Id>) -> Summary {
    summarize(txs.iter().filter(|t| period.contains(t.date)), transfer)
}

/// One summary per month, oldest first.
pub fn monthly(txs: &[Transaction], months: &[YearMonth], transfer: &HashSet<Id>) -> Vec<Summary> {
    let mut groups: HashMap<YearMonth, Vec<&Transaction>> = HashMap::new();
    for tx in txs {
        groups.entry(tx.month()).or_default().push(tx);
    }
    months
        .iter()
        .map(|m| summarize(groups.get(m).into_iter().flatten().copied(), transfer))
        .collect()
}

/// Average monthly signed total per category over the given months.
pub fn category_averages(
    txs: &[Transaction],
    months: &[YearMonth],
    transfer: &HashSet<Id>,
) -> HashMap<Option<Id>, i64> {
    let set: HashSet<YearMonth> = months.iter().copied().collect();
    let mut sums: HashMap<Option<Id>, i64> = HashMap::new();
    for tx in txs.iter().filter(|t| set.contains(&t.month())) {
        if tx.category_id.is_some_and(|c| transfer.contains(&c)) {
            continue;
        }
        *sums.entry(tx.category_id).or_default() += tx.amount;
    }
    let n = months.len().max(1) as i64;
    sums.into_iter().map(|(k, v)| (k, v / n)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Counterparty {
    pub name: String,
    pub total: i64,
    pub count: usize,
}

/// Counterparties with the most spending, biggest first.
pub fn top_spenders<'a>(
    txs: impl IntoIterator<Item = &'a Transaction>,
    transfer: &HashSet<Id>,
    limit: usize,
) -> Vec<Counterparty> {
    let mut map: HashMap<String, Counterparty> = HashMap::new();
    for tx in txs {
        if tx.amount >= 0 || tx.category_id.is_some_and(|c| transfer.contains(&c)) {
            continue;
        }
        let w = words(&tx.counterparty);
        let key = w
            .first()
            .cloned()
            .unwrap_or_else(|| tx.counterparty.to_lowercase());
        let e = map.entry(key).or_insert_with(|| Counterparty {
            name: tx.counterparty.clone(),
            total: 0,
            count: 0,
        });
        e.total += tx.amount;
        e.count += 1;
        if tx.counterparty.len() < e.name.len() {
            e.name = tx.counterparty.clone(); // the shortest spelling reads best
        }
    }
    let mut v: Vec<_> = map.into_values().collect();
    v.sort_by_key(|c| (c.total, c.name.clone()));
    v.truncate(limit);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn tx(day: (i32, u32, u32), amount: i64, cat: Option<Id>, cp: &str) -> Transaction {
        Transaction {
            id: 0,
            date: NaiveDate::from_ymd_opt(day.0, day.1, day.2).unwrap(),
            amount,
            counterparty: cp.into(),
            description: String::new(),
            category_id: cat,
            account_id: None,
            note: String::new(),
            counter_iban: String::new(),
            import_key: None,
        }
    }

    #[test]
    fn refunds_lower_spending_and_transfers_are_separate() {
        let txs = vec![
            tx((2026, 11, 1), -10000, Some(1), "Zalando"),
            tx((2026, 11, 2), 2500, Some(1), "Zalando"),
            tx((2026, 11, 3), 300000, Some(2), "Werk"),
            tx((2026, 11, 4), -200000, Some(3), "DeGiro"),
            tx((2026, 11, 5), -500, None, "?"),
            tx((2026, 10, 5), -999, Some(1), "old"),
        ];
        let transfer = HashSet::from([3]);
        let s = summarize_period(&txs, Period::Month(YearMonth::new(2026, 11)), &transfer);
        assert_eq!(s.income, 300000);
        assert_eq!(s.expenses, 7500 + 500);
        assert_eq!(s.transfers, -200000);
        assert_eq!(s.net(), 292000);
        assert_eq!(s.uncategorized, 1);
        assert_eq!(
            s.expense_categories[0],
            CategoryTotal {
                category: Some(1),
                total: -7500,
                count: 2
            }
        );
        assert_eq!(s.expense_categories[1].category, None);
        assert_eq!(s.count, 5);
    }

    #[test]
    fn monthly_and_averages() {
        let txs = vec![
            tx((2026, 10, 1), -100, Some(1), "a"),
            tx((2026, 11, 1), -300, Some(1), "a"),
        ];
        let months = [
            YearMonth::new(2026, 10),
            YearMonth::new(2026, 11),
            YearMonth::new(2026, 12),
        ];
        let m = monthly(&txs, &months, &HashSet::new());
        assert_eq!(
            m.iter().map(|s| s.expenses).collect::<Vec<_>>(),
            vec![100, 300, 0]
        );
        let avg = category_averages(&txs, &months, &HashSet::new());
        assert_eq!(avg[&Some(1)], -133);
    }

    #[test]
    fn top_spenders_group_by_first_word() {
        let txs = vec![
            tx((2026, 11, 1), -1000, None, "Lidl 123 Utrecht"),
            tx((2026, 11, 2), -500, None, "Lidl"),
            tx((2026, 11, 3), -1200, None, "Picnic"),
            tx((2026, 11, 3), 99999, None, "Salary"),
        ];
        let top = top_spenders(&txs, &HashSet::new(), 10);
        assert_eq!(top.len(), 2);
        assert_eq!(
            top[0],
            Counterparty {
                name: "Lidl".into(),
                total: -1500,
                count: 2
            }
        );
    }
}
