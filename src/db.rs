//! SQLite storage. All data lives in one file in the user's data folder.

use std::path::Path;

use anyhow::{Context, Result};
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension, params};

use crate::model::{Account, Category, Id, NewTransaction, Rule, Transaction};

/// Categories a fresh database starts with. Users add their own on top.
pub const DEFAULT_CATEGORIES: &[(&str, bool)] = &[
    ("Boodschappen", false),
    ("Horeca", false),
    ("Huishouden", false),
    ("Huis & Tuin", false),
    ("Hypotheek", false),
    ("GWL", false),
    ("Verzekering", false),
    ("Media", false),
    ("Telefonie", false),
    ("Auto", false),
    ("Parkeren", false),
    ("Kleding", false),
    ("Kids", false),
    ("Kinderopvang", false),
    ("Zorg", false),
    ("Tandarts", false),
    ("Kapper", false),
    ("Sport & Hobby", false),
    ("Vakanties", false),
    ("Cadeaus", false),
    ("Huisdieren", false),
    ("Donaties", false),
    ("Belasting", false),
    ("Subsidies", false),
    ("Salaris", false),
    ("Betaalrekeningen", false),
    ("Overig", false),
    ("Beleggingen", true),
    ("Sparen", true),
    ("Eigen rekening", true),
];

pub struct Db {
    conn: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS accounts (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE,
                 iban TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS categories (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 budget INTEGER,
                 is_transfer INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS rules (
                 id INTEGER PRIMARY KEY,
                 pattern TEXT NOT NULL,
                 category_id INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE
             );
             CREATE TABLE IF NOT EXISTS transactions (
                 id INTEGER PRIMARY KEY,
                 date TEXT NOT NULL,
                 amount INTEGER NOT NULL,
                 counterparty TEXT NOT NULL DEFAULT '',
                 description TEXT NOT NULL DEFAULT '',
                 category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL,
                 account_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
                 note TEXT NOT NULL DEFAULT '',
                 counter_iban TEXT NOT NULL DEFAULT '',
                 import_key TEXT UNIQUE
             );
             CREATE INDEX IF NOT EXISTS transactions_date ON transactions(date);
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        let db = Self { conn };
        if db.meta("seeded")?.is_none() {
            for (name, is_transfer) in DEFAULT_CATEGORIES {
                db.conn.execute(
                    "INSERT OR IGNORE INTO categories (name, is_transfer) VALUES (?1, ?2)",
                    params![name, is_transfer],
                )?;
            }
            db.set_meta("seeded", "1")?;
        }
        Ok(db)
    }

    fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // ---- accounts ----

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, iban FROM accounts ORDER BY name")?;
        let rows = stmt.query_map([], |r| {
            Ok(Account {
                id: r.get(0)?,
                name: r.get(1)?,
                iban: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_account(&self, name: &str, iban: &str) -> Result<Id> {
        self.conn
            .execute(
                "INSERT INTO accounts (name, iban) VALUES (?1, ?2)",
                params![name.trim(), normalize_iban(iban)],
            )
            .with_context(|| format!("an account named \"{}\" may already exist", name.trim()))?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_account(&self, account: &Account) -> Result<()> {
        self.conn.execute(
            "UPDATE accounts SET name = ?1, iban = ?2 WHERE id = ?3",
            params![
                account.name.trim(),
                normalize_iban(&account.iban),
                account.id
            ],
        )?;
        Ok(())
    }

    pub fn delete_account(&self, id: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Find an account by name, creating it when missing.
    pub fn ensure_account(&self, name: &str, iban: &str) -> Result<Id> {
        let name = name.trim();
        if let Some(id) = self
            .conn
            .query_row("SELECT id FROM accounts WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()?
        {
            return Ok(id);
        }
        self.add_account(name, iban)
    }

    pub fn account_by_iban(&self, iban: &str) -> Result<Option<Id>> {
        let iban = normalize_iban(iban);
        if iban.is_empty() {
            return Ok(None);
        }
        Ok(self
            .conn
            .query_row("SELECT id FROM accounts WHERE iban = ?1", [iban], |r| {
                r.get(0)
            })
            .optional()?)
    }

    // ---- categories ----

    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, budget, is_transfer FROM categories ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Category {
                id: r.get(0)?,
                name: r.get(1)?,
                budget: r.get(2)?,
                is_transfer: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_category(&self, name: &str) -> Result<Id> {
        self.conn
            .execute("INSERT INTO categories (name) VALUES (?1)", [name.trim()])
            .with_context(|| format!("a category named \"{}\" may already exist", name.trim()))?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_category(&self, category: &Category) -> Result<()> {
        self.conn
            .execute(
                "UPDATE categories SET name = ?1, budget = ?2, is_transfer = ?3 WHERE id = ?4",
                params![
                    category.name.trim(),
                    category.budget,
                    category.is_transfer,
                    category.id
                ],
            )
            .with_context(|| {
                format!(
                    "a category named \"{}\" may already exist",
                    category.name.trim()
                )
            })?;
        Ok(())
    }

    /// Deleting a category leaves its transactions uncategorized and drops its rules.
    pub fn delete_category(&self, id: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM categories WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Move all transactions and rules of `from` to `into`, then delete `from`.
    pub fn merge_category(&mut self, from: Id, into: Id) -> Result<()> {
        if from == into {
            return Ok(());
        }
        let sql = self.conn.transaction()?;
        sql.execute(
            "UPDATE transactions SET category_id = ?1 WHERE category_id = ?2",
            params![into, from],
        )?;
        sql.execute(
            "UPDATE rules SET category_id = ?1 WHERE category_id = ?2",
            params![into, from],
        )?;
        sql.execute("DELETE FROM categories WHERE id = ?1", [from])?;
        sql.commit()?;
        Ok(())
    }

    /// Find a category by name (case-insensitive), creating it when missing.
    pub fn ensure_category(&self, name: &str) -> Result<Id> {
        let name = name.trim();
        if let Some(id) = self
            .conn
            .query_row("SELECT id FROM categories WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()?
        {
            return Ok(id);
        }
        self.add_category(name)
    }

    // ---- rules ----

    pub fn rules(&self) -> Result<Vec<Rule>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, pattern, category_id FROM rules ORDER BY pattern COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Rule {
                id: r.get(0)?,
                pattern: r.get(1)?,
                category_id: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_rule(&self, pattern: &str, category_id: Id) -> Result<Id> {
        self.conn.execute(
            "INSERT INTO rules (pattern, category_id) VALUES (?1, ?2)",
            params![pattern.trim(), category_id],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_rule(&self, rule: &Rule) -> Result<()> {
        self.conn.execute(
            "UPDATE rules SET pattern = ?1, category_id = ?2 WHERE id = ?3",
            params![rule.pattern.trim(), rule.category_id, rule.id],
        )?;
        Ok(())
    }

    pub fn delete_rule(&self, id: Id) -> Result<()> {
        self.conn.execute("DELETE FROM rules WHERE id = ?1", [id])?;
        Ok(())
    }

    // ---- transactions ----

    pub fn transactions(&self) -> Result<Vec<Transaction>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, date, amount, counterparty, description, category_id, account_id, note, counter_iban, import_key
             FROM transactions ORDER BY date DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let date: String = r.get(1)?;
            let date = NaiveDate::parse_from_str(&date, "%Y-%m-%d").map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?;
            Ok(Transaction {
                id: r.get(0)?,
                date,
                amount: r.get(2)?,
                counterparty: r.get(3)?,
                description: r.get(4)?,
                category_id: r.get(5)?,
                account_id: r.get(6)?,
                note: r.get(7)?,
                counter_iban: r.get(8)?,
                import_key: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Insert one transaction. Returns `None` when its import key was already imported.
    pub fn insert_transaction(&self, tx: &NewTransaction) -> Result<Option<Id>> {
        let changed = self.conn.execute(
            "INSERT OR IGNORE INTO transactions
                 (date, amount, counterparty, description, category_id, account_id, note, counter_iban, import_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                tx.date.format("%Y-%m-%d").to_string(),
                tx.amount,
                tx.counterparty.trim(),
                tx.description.trim(),
                tx.category_id,
                tx.account_id,
                tx.note.trim(),
                normalize_iban(&tx.counter_iban),
                tx.import_key,
            ],
        )?;
        Ok((changed == 1).then(|| self.conn.last_insert_rowid()))
    }

    /// Insert many transactions in one database transaction.
    /// Returns how many were new (the rest were already imported).
    pub fn insert_transactions(&mut self, txs: &[NewTransaction]) -> Result<usize> {
        let sql = self.conn.transaction()?;
        let mut added = 0;
        {
            let mut stmt = sql.prepare(
                "INSERT OR IGNORE INTO transactions
                     (date, amount, counterparty, description, category_id, account_id, note, counter_iban, import_key)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for tx in txs {
                added += stmt.execute(params![
                    tx.date.format("%Y-%m-%d").to_string(),
                    tx.amount,
                    tx.counterparty.trim(),
                    tx.description.trim(),
                    tx.category_id,
                    tx.account_id,
                    tx.note.trim(),
                    normalize_iban(&tx.counter_iban),
                    tx.import_key,
                ])?;
            }
        }
        sql.commit()?;
        Ok(added)
    }

    pub fn update_transaction(&self, tx: &Transaction) -> Result<()> {
        self.conn.execute(
            "UPDATE transactions SET date = ?1, amount = ?2, counterparty = ?3, description = ?4,
                 category_id = ?5, account_id = ?6, note = ?7, counter_iban = ?8
             WHERE id = ?9",
            params![
                tx.date.format("%Y-%m-%d").to_string(),
                tx.amount,
                tx.counterparty.trim(),
                tx.description.trim(),
                tx.category_id,
                tx.account_id,
                tx.note.trim(),
                normalize_iban(&tx.counter_iban),
                tx.id,
            ],
        )?;
        Ok(())
    }

    pub fn set_categories(&mut self, ids: &[Id], category_id: Option<Id>) -> Result<()> {
        let sql = self.conn.transaction()?;
        {
            let mut stmt = sql.prepare("UPDATE transactions SET category_id = ?1 WHERE id = ?2")?;
            for id in ids {
                stmt.execute(params![category_id, id])?;
            }
        }
        sql.commit()?;
        Ok(())
    }

    /// Attach bank details to a transaction that was typed in by hand, so the
    /// same bank line is recognised on the next import.
    pub fn link_import(&mut self, links: &[Link]) -> Result<()> {
        let sql = self.conn.transaction()?;
        {
            let mut stmt = sql.prepare(
                "UPDATE transactions SET import_key = ?1,
                     counter_iban = CASE WHEN counter_iban = '' THEN ?2 ELSE counter_iban END,
                     description = CASE WHEN description = '' THEN ?3 ELSE description END,
                     account_id = COALESCE(account_id, ?4)
                 WHERE id = ?5",
            )?;
            for l in links {
                stmt.execute(params![
                    l.import_key,
                    normalize_iban(&l.counter_iban),
                    l.description,
                    l.account_id,
                    l.id
                ])?;
            }
        }
        sql.commit()?;
        Ok(())
    }

    pub fn delete_transaction(&self, id: Id) -> Result<()> {
        self.conn
            .execute("DELETE FROM transactions WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Import keys already stored, to mark duplicates in an import preview.
    pub fn has_import_key(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM transactions WHERE import_key = ?1",
                [key],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

/// Bank details for an existing transaction, see [`Db::link_import`].
#[derive(Clone, Debug)]
pub struct Link {
    pub id: Id,
    pub import_key: String,
    pub counter_iban: String,
    pub description: String,
    pub account_id: Option<Id>,
}

pub fn normalize_iban(iban: &str) -> String {
    iban.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx(date: &str, amount: i64, key: Option<&str>) -> NewTransaction {
        NewTransaction {
            date: NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap(),
            amount,
            counterparty: "Lidl".into(),
            description: String::new(),
            category_id: None,
            account_id: None,
            note: String::new(),
            counter_iban: String::new(),
            import_key: key.map(Into::into),
        }
    }

    #[test]
    fn seeds_default_categories_once() {
        let db = Db::open_in_memory().unwrap();
        let n = db.categories().unwrap().len();
        assert_eq!(n, DEFAULT_CATEGORIES.len());
        assert!(
            db.categories()
                .unwrap()
                .iter()
                .any(|c| c.name == "Beleggingen" && c.is_transfer)
        );
    }

    #[test]
    fn import_keys_prevent_duplicates() {
        let mut db = Db::open_in_memory().unwrap();
        let batch = vec![
            tx("2026-11-01", -100, Some("a")),
            tx("2026-11-02", -200, Some("b")),
            tx("2026-11-02", -5, None),
        ];
        assert_eq!(db.insert_transactions(&batch).unwrap(), 3);
        assert_eq!(
            db.insert_transactions(&batch).unwrap(),
            1,
            "only the keyless one is added again"
        );
        assert!(db.has_import_key("a").unwrap());
        assert!(!db.has_import_key("c").unwrap());
        assert_eq!(db.transactions().unwrap().len(), 4);
    }

    #[test]
    fn deleting_category_uncategorizes() {
        let db = Db::open_in_memory().unwrap();
        let cat = db.ensure_category("Test").unwrap();
        assert_eq!(
            db.ensure_category("test").unwrap(),
            cat,
            "lookup ignores case"
        );
        db.add_rule("lidl", cat).unwrap();
        let mut t = tx("2026-01-01", -1, None);
        t.category_id = Some(cat);
        db.insert_transaction(&t).unwrap();
        db.delete_category(cat).unwrap();
        assert_eq!(db.transactions().unwrap()[0].category_id, None);
        assert!(db.rules().unwrap().is_empty());
    }

    #[test]
    fn merging_moves_transactions_and_rules() {
        let mut db = Db::open_in_memory().unwrap();
        let a = db.ensure_category("Tanken").unwrap();
        let b = db.ensure_category("Auto").unwrap();
        db.add_rule("shell", a).unwrap();
        let mut t = tx("2026-01-01", -1, None);
        t.category_id = Some(a);
        db.insert_transaction(&t).unwrap();
        db.merge_category(a, b).unwrap();
        assert_eq!(db.transactions().unwrap()[0].category_id, Some(b));
        assert_eq!(db.rules().unwrap()[0].category_id, b);
        assert!(!db.categories().unwrap().iter().any(|c| c.id == a));
    }

    #[test]
    fn linking_sets_key_and_keeps_own_text() {
        let mut db = Db::open_in_memory().unwrap();
        let mut t = tx("2026-11-01", -5808, Some("xlsx:11-2026:3"));
        t.description = "mine".into();
        let id = db.insert_transaction(&t).unwrap().unwrap();
        db.link_import(&[Link {
            id,
            import_key: "rabo:X:1".into(),
            counter_iban: "nl01".into(),
            description: "bank text".into(),
            account_id: None,
        }])
        .unwrap();
        let t = db.transactions().unwrap().remove(0);
        assert_eq!(t.import_key.as_deref(), Some("rabo:X:1"));
        assert_eq!(t.description, "mine");
        assert_eq!(t.counter_iban, "NL01");
        assert!(db.has_import_key("rabo:X:1").unwrap());
    }

    #[test]
    fn accounts_by_iban() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .add_account("Betaalrekening", "nl00 test 0000 0000 02")
            .unwrap();
        assert_eq!(db.account_by_iban("NL00TEST0000000002").unwrap(), Some(id));
        assert_eq!(db.ensure_account("Betaalrekening", "").unwrap(), id);
    }

    #[test]
    fn updates_round_trip() {
        let db = Db::open_in_memory().unwrap();
        let id = db
            .insert_transaction(&tx("2026-03-04", -999, None))
            .unwrap()
            .unwrap();
        let mut t = db.transactions().unwrap().remove(0);
        assert_eq!(t.id, id);
        t.amount = 1234;
        t.note = "hello".into();
        db.update_transaction(&t).unwrap();
        assert_eq!(db.transactions().unwrap()[0], t);
        db.delete_transaction(id).unwrap();
        assert!(db.transactions().unwrap().is_empty());
    }
}
