use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::Result;
use chrono::Local;
use egui::{RichText, Ui};

use crate::categorize::Categorizer;
use crate::db::Db;
use crate::model::{Account, Category, Id, NewTransaction, Period, Rule, Transaction, YearMonth};
use crate::ui::{self, accounts, categories, import, overview, transactions};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Transactions,
    Import,
    Categories,
    Accounts,
}

/// Which transactions the list shows for a category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategoryFilter {
    All,
    Uncategorized,
    Only(Id),
}

/// Everything that changes data goes through an action, applied after the
/// frame is drawn so screens never hold a borrow of the database.
pub enum Action {
    SetCategory {
        ids: Vec<Id>,
        category: Option<Id>,
    },
    AddTransaction(NewTransaction),
    UpdateTransaction(Transaction),
    DeleteTransaction(Id),
    Import {
        txs: Vec<NewTransaction>,
        links: Vec<crate::db::Link>,
        what: String,
    },
    AddRule {
        pattern: String,
        category: Id,
    },
    UpdateRule(Rule),
    DeleteRule(Id),
    AddCategory(String),
    UpdateCategory(Category),
    DeleteCategory(Id),
    MergeCategory {
        from: Id,
        into: Id,
    },
    AddAccount {
        name: String,
        iban: String,
    },
    UpdateAccount(Account),
    DeleteAccount(Id),
    /// Fill in categories for uncategorized transactions from rules and history.
    AutoCategorize,
    Undo,
    ShowTransactions {
        period: Period,
        category: CategoryFilter,
        search: String,
    },
    Notify(String),
    Error(String),
}

/// How to reverse one change, for Cmd+Z.
enum Undo {
    /// Put these transactions back as they were.
    Restore(Vec<Transaction>),
    /// Bring back a deleted transaction.
    Reinsert(Transaction),
    /// Remove a transaction that was added.
    Remove(Id),
}

struct Toast {
    text: String,
    error: bool,
    until: f64,
}

pub struct App {
    pub db: Db,
    pub data_path: PathBuf,
    pub txs: Vec<Transaction>,
    pub cats: Vec<Category>,
    pub accounts: Vec<Account>,
    pub rules: Vec<Rule>,
    pub categorizer: Categorizer,
    pub tab: Tab,
    pub overview: overview::State,
    pub transactions: transactions::State,
    pub import: import::State,
    pub categories: categories::State,
    pub accounts_ui: accounts::State,
    actions: Vec<Action>,
    toast: Option<Toast>,
    undo: Vec<(String, Undo)>,
    show_help: bool,
}

impl App {
    pub fn new(db: Db, data_path: PathBuf) -> Self {
        let today = YearMonth::of(Local::now().date_naive());
        let mut app = Self {
            db,
            data_path,
            txs: Vec::new(),
            cats: Vec::new(),
            accounts: Vec::new(),
            rules: Vec::new(),
            categorizer: Categorizer::default(),
            tab: Tab::Overview,
            overview: overview::State::new(today),
            transactions: transactions::State::new(today),
            import: import::State::default(),
            categories: categories::State::default(),
            accounts_ui: accounts::State::default(),
            actions: Vec::new(),
            toast: None,
            undo: Vec::new(),
            show_help: false,
        };
        app.reload();
        // Open on the most recent month that has data.
        if let Some(latest) = app.latest_month() {
            app.overview.period = Period::Month(latest);
            app.transactions.period = Period::Month(latest);
        }
        app
    }

    pub fn reload(&mut self) {
        let loaded = (|| -> Result<_> {
            Ok((
                self.db.transactions()?,
                self.db.categories()?,
                self.db.accounts()?,
                self.db.rules()?,
            ))
        })();
        match loaded {
            Ok((txs, cats, accounts, rules)) => {
                self.categorizer = Categorizer::new(&rules, &txs);
                self.txs = txs;
                self.cats = cats;
                self.accounts = accounts;
                self.rules = rules;
            }
            Err(e) => self.error(format!("Could not load data: {e:#}")),
        }
    }

    pub fn latest_month(&self) -> Option<YearMonth> {
        self.txs.iter().map(|t| t.month()).max()
    }

    pub fn transfer_categories(&self) -> HashSet<Id> {
        self.cats
            .iter()
            .filter(|c| c.is_transfer)
            .map(|c| c.id)
            .collect()
    }

    pub fn category_name(&self, id: Option<Id>) -> String {
        ui::category_name(&self.cats, id)
    }

    pub fn account_name(&self, id: Option<Id>) -> String {
        id.and_then(|id| self.accounts.iter().find(|a| a.id == id))
            .map(|a| a.name.clone())
            .unwrap_or_default()
    }

    /// Open a bank CSV or kasboek workbook in the import preview.
    pub fn open_file(&mut self, path: &std::path::Path) {
        import::open_file(self, path);
        self.tab = Tab::Import;
    }

    fn snapshot(&self, ids: &[Id]) -> Vec<Transaction> {
        self.txs
            .iter()
            .filter(|t| ids.contains(&t.id))
            .cloned()
            .collect()
    }

    fn remember(&mut self, what: impl Into<String>, undo: Undo) {
        self.undo.push((what.into(), undo));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }

    /// Shortcuts that work everywhere.
    fn global_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let cmd = |k: Key| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let modal = self.transactions.modal_open() || self.show_help;
        let typing = ctx.text_edit_focused();
        let pressed = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));

        if !modal && (pressed(cmd(Key::Enter)) || pressed(cmd(Key::N))) {
            self.tab = Tab::Transactions;
            transactions::open_new(self);
        }
        if !modal && pressed(cmd(Key::F)) {
            self.tab = Tab::Transactions;
            self.transactions.focus_search = true;
        }
        if !modal && !typing && pressed(cmd(Key::Z)) {
            self.push(Action::Undo);
        }
        if !modal && pressed(cmd(Key::I)) {
            self.tab = Tab::Import;
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    "Bank CSV or kasboek workbook",
                    &["csv", "txt", "xlsx", "xlsm", "xls", "ods"],
                )
                .pick_file()
            {
                self.open_file(&path);
            }
        }
        for (key, tab) in [
            (Key::Num1, Tab::Overview),
            (Key::Num2, Tab::Transactions),
            (Key::Num3, Tab::Import),
            (Key::Num4, Tab::Categories),
            (Key::Num5, Tab::Accounts),
        ] {
            if !modal && pressed(cmd(key)) {
                self.tab = tab;
            }
        }
        if modal || typing {
            return;
        }
        let alt = |k: Key| KeyboardShortcut::new(Modifiers::ALT, k);
        let plain = |k: Key| KeyboardShortcut::new(Modifiers::NONE, k);
        let step = if pressed(alt(Key::ArrowLeft)) || pressed(plain(Key::OpenBracket)) {
            -1
        } else if pressed(alt(Key::ArrowRight)) || pressed(plain(Key::CloseBracket)) {
            1
        } else {
            0
        };
        if step != 0 {
            let period = match self.tab {
                Tab::Overview => Some(&mut self.overview.period),
                Tab::Transactions => Some(&mut self.transactions.period),
                _ => None,
            };
            if let Some(p) = period {
                *p = if step < 0 { p.prev() } else { p.next() };
            }
        }
        if pressed(plain(Key::Questionmark))
            || pressed(KeyboardShortcut::new(Modifiers::SHIFT, Key::Slash))
            || pressed(plain(Key::F1))
        {
            self.show_help = true;
        }
    }

    fn help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let f = |k: egui::Key| {
            ctx.format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, k))
        };
        let save_new = ctx.format_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::Enter,
        ));
        let sections: Vec<(&str, Vec<(String, &str)>)> = vec![
            (
                "Everywhere",
                vec![
                    (
                        format!("{} or {}", f(egui::Key::Enter), f(egui::Key::N)),
                        "Add a transaction",
                    ),
                    (f(egui::Key::F), "Search transactions"),
                    (f(egui::Key::Z), "Undo the last change"),
                    (f(egui::Key::I), "Import a file"),
                    (
                        format!("{} … {}", f(egui::Key::Num1), f(egui::Key::Num5)),
                        "Switch screens",
                    ),
                    (
                        "Alt+← / Alt+→  or  [ / ]".into(),
                        "Previous / next month or year",
                    ),
                    ("?".into(), "This list"),
                ],
            ),
            (
                "Transaction list",
                vec![
                    ("Click a cell".into(), "Edit it in place"),
                    ("↑ ↓  or  J K".into(), "Select a row"),
                    ("Enter or C".into(), "Edit the category of the selected row"),
                    ("F2 / N".into(), "Edit its name / note"),
                    ("E".into(), "Open it in the dialog"),
                    (
                        f(egui::Key::D),
                        "Duplicate it as a new transaction for today",
                    ),
                    ("Delete".into(), "Delete it"),
                    ("U".into(), "Show only uncategorized / show all"),
                ],
            ),
            (
                "While editing a cell",
                vec![
                    (
                        "Tab / Shift+Tab".into(),
                        "Save, go to the next / previous cell",
                    ),
                    ("Enter / Shift+Enter".into(), "Save, go down / up"),
                    (
                        "↑ ↓".into(),
                        "Pick from the category or account list, or create a new one",
                    ),
                    ("Esc".into(), "Cancel"),
                    (
                        "Typing 12,50".into(),
                        "Keeps the sign; +12,50 makes it income",
                    ),
                    ("Typing 5 or 5-11".into(), "Date in this month / this year"),
                ],
            ),
            (
                "Transaction dialog",
                vec![
                    (f(egui::Key::Enter), "Save"),
                    (
                        save_new,
                        "Save and start the next one (same date and account)",
                    ),
                    ("Esc".into(), "Close"),
                ],
            ),
        ];
        let modal = egui::Modal::new(egui::Id::unique("help")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading("Keyboard shortcuts");
            for (title, keys) in sections {
                ui.add_space(8.0);
                ui.label(RichText::new(title).strong());
                egui::Grid::new(title)
                    .num_columns(2)
                    .spacing([24.0, 4.0])
                    .show(ui, |ui| {
                        for (k, what) in keys {
                            ui.label(RichText::new(k).monospace());
                            ui.label(what);
                            ui.end_row();
                        }
                    });
            }
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                self.show_help = false;
            }
        });
        if modal.should_close() {
            self.show_help = false;
        }
    }

    /// Create a category while entering something, so its id can be used right
    /// away. Problems are shown to the user.
    pub fn create_category(&mut self, name: &str) -> Option<Id> {
        match self.db.ensure_category(name) {
            Ok(id) => {
                // Applying the action also reloads the category list.
                self.push(Action::Notify(format!(
                    "New category \"{}\" created",
                    name.trim()
                )));
                Some(id)
            }
            Err(e) => {
                self.push(Action::Error(format!("{e:#}")));
                None
            }
        }
    }

    pub fn push(&mut self, action: Action) {
        self.actions.push(action);
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: false,
            until: 0.0,
        });
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            error: true,
            until: 0.0,
        });
    }

    fn apply(&mut self, action: Action) {
        let result: Result<Option<String>> = (|| {
            Ok(match action {
                Action::SetCategory { ids, category } => {
                    let before = self.snapshot(&ids);
                    self.db.set_categories(&ids, category)?;
                    self.remember(
                        format!(
                            "category of {}",
                            if ids.len() == 1 {
                                "1 transaction".to_owned()
                            } else {
                                format!("{} transactions", ids.len())
                            }
                        ),
                        Undo::Restore(before),
                    );
                    (ids.len() > 1).then(|| {
                        format!(
                            "Categorized {} transactions as {}",
                            ids.len(),
                            self.category_name(category)
                        )
                    })
                }
                Action::AddTransaction(tx) => {
                    if let Some(id) = self.db.insert_transaction(&tx)? {
                        self.remember("new transaction", Undo::Remove(id));
                    }
                    Some("Transaction added".into())
                }
                Action::UpdateTransaction(tx) => {
                    let before = self.snapshot(&[tx.id]);
                    self.db.update_transaction(&tx)?;
                    self.remember("edit", Undo::Restore(before));
                    None
                }
                Action::DeleteTransaction(id) => {
                    if let Some(old) = self.txs.iter().find(|t| t.id == id).cloned() {
                        self.remember("delete", Undo::Reinsert(old));
                    }
                    self.db.delete_transaction(id)?;
                    Some("Transaction deleted".into())
                }
                Action::Import { txs, links, what } => {
                    self.db.link_import(&links)?;
                    let added = self.db.insert_transactions(&txs)?;
                    let skipped = txs.len() - added;
                    let mut msg = format!("Imported {added} transactions from {what}");
                    if !links.is_empty() {
                        msg += &format!(", linked {} to entries you already had", links.len());
                    }
                    if skipped > 0 {
                        msg += &format!(" ({skipped} were already there)");
                    }
                    Some(msg)
                }
                Action::AddRule { pattern, category } => {
                    self.db.add_rule(&pattern, category)?;
                    Some(format!(
                        "Rule added: \"{pattern}\" → {}",
                        self.category_name(Some(category))
                    ))
                }
                Action::UpdateRule(rule) => {
                    self.db.update_rule(&rule)?;
                    None
                }
                Action::DeleteRule(id) => {
                    self.db.delete_rule(id)?;
                    Some("Rule deleted".into())
                }
                Action::AddCategory(name) => {
                    self.db.add_category(&name)?;
                    Some(format!("Category \"{}\" added", name.trim()))
                }
                Action::UpdateCategory(c) => {
                    self.db.update_category(&c)?;
                    None
                }
                Action::DeleteCategory(id) => {
                    let name = self.category_name(Some(id));
                    self.db.delete_category(id)?;
                    Some(format!("Category \"{name}\" deleted"))
                }
                Action::MergeCategory { from, into } => {
                    let (a, b) = (
                        self.category_name(Some(from)),
                        self.category_name(Some(into)),
                    );
                    self.db.merge_category(from, into)?;
                    Some(format!("Merged \"{a}\" into \"{b}\""))
                }
                Action::AddAccount { name, iban } => {
                    self.db.add_account(&name, &iban)?;
                    Some(format!("Account \"{}\" added", name.trim()))
                }
                Action::UpdateAccount(a) => {
                    self.db.update_account(&a)?;
                    None
                }
                Action::DeleteAccount(id) => {
                    self.db.delete_account(id)?;
                    Some("Account deleted".into())
                }
                Action::AutoCategorize => {
                    let mut by_cat: std::collections::HashMap<Id, Vec<Id>> = Default::default();
                    for tx in self.txs.iter().filter(|t| t.category_id.is_none()) {
                        if let Some((cat, _)) =
                            self.categorizer.suggest(&tx.counterparty, &tx.description)
                        {
                            by_cat.entry(cat).or_default().push(tx.id);
                        }
                    }
                    let mut n = 0;
                    let all: Vec<Id> = by_cat.values().flatten().copied().collect();
                    let before = self.snapshot(&all);
                    for (cat, ids) in by_cat {
                        n += ids.len();
                        self.db.set_categories(&ids, Some(cat))?;
                    }
                    if n > 0 {
                        self.remember("automatic categories", Undo::Restore(before));
                    }
                    Some(if n == 0 {
                        "No uncategorized transactions matched a rule or an earlier counterparty"
                            .into()
                    } else {
                        format!("Categorized {n} transactions")
                    })
                }
                Action::ShowTransactions {
                    period,
                    category,
                    search,
                } => {
                    self.transactions.show(period, category, search);
                    self.tab = Tab::Transactions;
                    return Ok(None);
                }
                Action::Undo => match self.undo.pop() {
                    None => Some("Nothing to undo".into()),
                    Some((what, undo)) => {
                        match undo {
                            Undo::Restore(txs) => {
                                for tx in &txs {
                                    self.db.update_transaction(tx)?;
                                }
                            }
                            Undo::Reinsert(tx) => {
                                self.db.insert_transaction(&NewTransaction {
                                    date: tx.date,
                                    amount: tx.amount,
                                    counterparty: tx.counterparty,
                                    description: tx.description,
                                    category_id: tx.category_id,
                                    account_id: tx.account_id,
                                    note: tx.note,
                                    counter_iban: tx.counter_iban,
                                    import_key: tx.import_key,
                                })?;
                            }
                            Undo::Remove(id) => self.db.delete_transaction(id)?,
                        }
                        Some(format!("Undone: {what}"))
                    }
                },
                Action::Notify(msg) => Some(msg),
                Action::Error(msg) => {
                    self.error(msg);
                    return Ok(None);
                }
            })
        })();
        match result {
            Ok(msg) => {
                self.reload();
                if let Some(msg) = msg {
                    self.notify(msg);
                }
            }
            Err(e) => {
                self.reload();
                self.error(format!("{e:#}"));
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path().to_path_buf();
            if path.as_os_str().is_empty() {
                continue;
            }
            self.open_file(&path);
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("📒 Kasboek").strong().size(18.0));
            ui.add_space(16.0);
            let uncategorized = self.txs.iter().filter(|t| t.category_id.is_none()).count();
            for (tab, label) in [
                (Tab::Overview, "Overview".to_owned()),
                (
                    Tab::Transactions,
                    if uncategorized > 0 {
                        format!("Transactions ({uncategorized} to do)")
                    } else {
                        "Transactions".into()
                    },
                ),
                (Tab::Import, "Import".into()),
                (Tab::Categories, "Categories & rules".into()),
                (Tab::Accounts, "Accounts".into()),
            ] {
                if ui
                    .selectable_label(self.tab == tab, RichText::new(label).size(15.0))
                    .clicked()
                {
                    self.tab = tab;
                }
            }
        });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if ui.small_button("⌨ Shortcuts (?)").clicked() {
                self.show_help = true;
            }
            if let Some((what, _)) = self.undo.last() {
                let key = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND,
                    egui::Key::Z,
                ));
                if ui
                    .small_button(format!("⟲ Undo {what}"))
                    .on_hover_text(key)
                    .clicked()
                {
                    self.push(Action::Undo);
                }
            }
            ui.separator();
            ui.label(
                RichText::new(format!("{} transactions", self.txs.len()))
                    .small()
                    .weak(),
            );
            ui.separator();
            ui.label(
                RichText::new(format!("Data: {}", self.data_path.display()))
                    .small()
                    .weak(),
            )
            .on_hover_text(
                "Everything is stored in this SQLite file. Back it up to keep your history safe.",
            );
        });
    }

    fn show_toast(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(toast) = &mut self.toast else { return };
        if toast.until == 0.0 {
            toast.until = now + if toast.error { 8.0 } else { 4.0 };
        }
        if now > toast.until {
            self.toast = None;
            return;
        }
        let (text, error) = (toast.text.clone(), toast.error);
        let mut close = false;
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -36.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let fill = if error {
                    egui::Color32::from_rgb(150, 40, 40)
                } else {
                    egui::Color32::from_rgb(40, 90, 60)
                };
                egui::Frame::new()
                    .fill(fill)
                    .corner_radius(8)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(text).color(egui::Color32::WHITE));
                            if ui.small_button("✖").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.toast = None;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_dropped_files(&ctx);
        self.global_shortcuts(&ctx);

        egui::Panel::top("tabs").show(ui, |ui| {
            ui.add_space(4.0);
            self.top_bar(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Overview => overview::show(self, ui),
            Tab::Transactions => transactions::show(self, ui),
            Tab::Import => import::show(self, ui),
            Tab::Categories => categories::show(self, ui),
            Tab::Accounts => accounts::show(self, ui),
        });

        for action in std::mem::take(&mut self.actions) {
            self.apply(action);
        }
        self.help_window(&ctx);
        self.show_toast(&ctx);
    }
}
