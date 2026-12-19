//! Suggests a category for a new transaction: first from the user's rules,
//! then from how earlier transactions with the same counterparty were
//! categorized.

use std::collections::HashMap;

use crate::model::{Id, Rule, Transaction};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Rule,
    History,
}

#[derive(Default)]
pub struct Categorizer {
    rules: Vec<(String, Id)>,
    /// Normalized full counterparty → category counts.
    by_name: HashMap<String, HashMap<Id, u32>>,
    /// First significant word of the counterparty → category counts.
    by_word: HashMap<String, HashMap<Id, u32>>,
}

impl Categorizer {
    pub fn new(rules: &[Rule], txs: &[Transaction]) -> Self {
        let mut c = Self::default();
        c.set_rules(rules);
        for tx in txs {
            if let Some(cat) = tx.category_id {
                c.learn(&tx.counterparty, cat);
            }
        }
        c
    }

    pub fn set_rules(&mut self, rules: &[Rule]) {
        self.rules = rules
            .iter()
            .filter(|r| !r.pattern.trim().is_empty())
            .map(|r| (r.pattern.trim().to_lowercase(), r.category_id))
            .collect();
        // Longer patterns are more specific, so they win.
        self.rules.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    }

    pub fn learn(&mut self, counterparty: &str, category: Id) {
        let words = words(counterparty);
        if words.is_empty() {
            return;
        }
        *self
            .by_name
            .entry(words.join(" "))
            .or_default()
            .entry(category)
            .or_default() += 1;
        *self
            .by_word
            .entry(words[0].clone())
            .or_default()
            .entry(category)
            .or_default() += 1;
    }

    pub fn suggest(&self, counterparty: &str, description: &str) -> Option<(Id, Source)> {
        let cp = counterparty.to_lowercase();
        let desc = description.to_lowercase();
        if let Some((_, cat)) = self
            .rules
            .iter()
            .find(|(p, _)| cp.contains(p.as_str()) || desc.contains(p.as_str()))
        {
            return Some((*cat, Source::Rule));
        }
        let words = words(counterparty);
        if words.is_empty() {
            return None;
        }
        if let Some(cat) = self.by_name.get(&words.join(" ")).and_then(best) {
            return Some((cat, Source::History));
        }
        if let Some(cat) = self.by_word.get(&words[0]).and_then(best) {
            return Some((cat, Source::History));
        }
        // e.g. "P.J. Verbeek" matches an earlier "Verbeek".
        words
            .iter()
            .skip(1)
            .filter(|w| w.len() >= 4)
            .find_map(|w| self.by_word.get(w).and_then(best))
            .map(|cat| (cat, Source::History))
    }
}

fn best(counts: &HashMap<Id, u32>) -> Option<Id> {
    counts
        .iter()
        .max_by_key(|(id, n)| (**n, std::cmp::Reverse(**id)))
        .map(|(id, _)| *id)
}

/// Lowercase words without punctuation, numbers or noise like "B.V.".
pub fn words(s: &str) -> Vec<String> {
    const NOISE: &[&str] = &[
        "bv",
        "nv",
        "vof",
        "the",
        "de",
        "het",
        "van",
        "www",
        "com",
        "nl",
        "eo",
        // Payment providers that say nothing about what was bought.
        "rabo",
        "betaalverzoek",
        "tikkie",
        "mollie",
        "bck",
        "ccv",
        "pay",
        "sumup",
        "zettle",
    ];
    let mut s = s.to_lowercase();
    // "K. Jansen via Tikkie": what follows "via" is the payment provider.
    if let Some(i) = s.find(" via ") {
        s.truncate(i);
    }
    s.replace('\'', "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 2 && !w.chars().all(|c| c.is_ascii_digit()) && !NOISE.contains(w))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn tx(cp: &str, cat: Option<Id>) -> Transaction {
        Transaction {
            id: 0,
            date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            amount: -100,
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
    fn words_are_normalized() {
        assert_eq!(words("Lidl 123 Utrecht"), vec!["lidl", "utrecht"]);
        assert_eq!(words("P.J. Verbeek"), vec!["verbeek"]);
        assert_eq!(words("Bol.com B.V."), vec!["bol"]);
        assert_eq!(words("lookx.com via Rabo Smart Pay"), vec!["lookx"]);
        assert_eq!(words("123"), Vec::<String>::new());
        assert_eq!(words("K. Jansen via Tikkie"), vec!["jansen"]);
        assert_eq!(
            words("BCK*Albert Heijn Wierd"),
            vec!["albert", "heijn", "wierd"]
        );
        assert_eq!(words("Rabo Betaalverzoek"), Vec::<String>::new());
    }

    #[test]
    fn rules_win_over_history() {
        let rules = vec![Rule {
            id: 1,
            pattern: "SimpelBeleggen".into(),
            category_id: 9,
        }];
        let c = Categorizer::new(&rules, &[tx("Rabo BeleggersRekening", Some(3))]);
        assert_eq!(
            c.suggest("Rabo BeleggersRekening", "Inleg SimpelBeleggen 8233"),
            Some((9, Source::Rule))
        );
        assert_eq!(
            c.suggest("Rabo BeleggersRekening", ""),
            Some((3, Source::History))
        );
    }

    #[test]
    fn learns_from_history_by_first_word() {
        let history = vec![
            tx("Lidl", Some(1)),
            tx("Lidl", Some(1)),
            tx("Lidl", Some(2)),
            tx("Verbeek", Some(5)),
            tx("x", None),
        ];
        let c = Categorizer::new(&[], &history);
        assert_eq!(
            c.suggest("Lidl 123 Utrecht", ""),
            Some((1, Source::History))
        );
        assert_eq!(c.suggest("P.J. Verbeek", ""), Some((5, Source::History)));
        assert_eq!(c.suggest("Unknown shop", ""), None);
    }

    #[test]
    fn longest_rule_first() {
        let rules = vec![
            Rule {
                id: 1,
                pattern: "albert".into(),
                category_id: 1,
            },
            Rule {
                id: 2,
                pattern: "albert heijn".into(),
                category_id: 2,
            },
        ];
        let c = Categorizer::new(&rules, &[]);
        assert_eq!(c.suggest("Albert Heijn 1234", ""), Some((2, Source::Rule)));
    }
}
