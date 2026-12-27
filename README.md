# Kasboekie

A desktop kasboek (household cash book) written in Rust with [egui](https://github.com/emilk/egui).
It replaces the "Familie Kasboek" spreadsheet: one sheet per month with date, amount,
location, category and payment method.

## What it does

- **Overview**: income, spending, net and savings rate for a month, a year or all time,
  compared with the previous period. Spending per category with a marker for what you
  usually spend (the 12 months before) and an optional monthly budget, a 12-month
  income/expense chart, your income sources and where the money went.
  Click any category, shop or month to drill in.
- **Transactions**: search and filter by period, category and account; change a
  category straight from the list (optionally for every uncategorized line from the same
  shop); add, edit and delete entries; export what you see to CSV.
- **Keyboard first**: click any cell to edit it in place, then Tab / Shift+Tab and
  Enter / Shift+Enter move like a spreadsheet; category and account cells filter as you
  type. A category that doesn't exist yet can be created on the spot, from the list, the
  add/edit dialog or the import preview. ⌘↩ adds a transaction, ⌘⇧↩ saves it and starts the next one, ⌘Z undoes, ⌘F
  searches, `[` `]` step through months, and Enter on a row opens its category with the
  suggestion ready. Press `?` in the app for the full list.
- **Import**
  - *Rabobank CSV export*: lines you imported before are skipped, so overlapping
    exports are safe. A bank line you already typed in by hand (same amount, date within
    a few days) is linked to your entry instead of being added twice.
  - *Old kasboek workbook (.xlsx)*: reads every `MM-YYYY` / `MM-YY` month sheet,
    creates the categories and payment methods it uses, and fixes dates that fall
    outside their sheet's month. Sheets from before mid-2018 (no *Betaling* column, only
    positive spending) are imported as expenses.
  - Drop either file on the window, or start the app with the file as argument.
- **Automatic categories**: new lines get a category from your rules ("name contains
  *albert heijn* → Boodschappen") or, without a rule, from how you categorized the same
  shop before. Payment-provider noise like "via Tikkie" or "BCK\*" is ignored.
- **Categories & rules**: rename, set a monthly budget, mark a category as a transfer
  (savings, investments, own accounts) so it is left out of income and spending, merge
  duplicates (e.g. *Cadeau* into *Cadeaus*), delete.
- **Accounts**: your bank accounts, savings, credit card and PayPal, matched to bank
  imports by IBAN.

## Running

Needs Rust 1.96 or newer (egui 0.38 requires it). The toolchain is pinned in
`rust-toolchain.toml`, which only [rustup](https://rustup.rs) reads: with rustup the right
version is installed automatically on the first build. Rust from Homebrew or a Linux package
ignores the pin and may be too old; in that case install rustup
(`brew uninstall rust && curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`).

```sh
cargo run --release
# or open a file straight into the import preview:
cargo run --release -- ~/Downloads/CSV_A_NL..._EUR_202611.csv
```

Data is stored in a single SQLite file in your user data folder
(the path is shown at the bottom of the window):

| OS      | Location                                                     |
|---------|--------------------------------------------------------------|
| Windows | `%APPDATA%\Kasboekie\Kasboekie\data\kasboek.sqlite`          |
| macOS   | `~/Library/Application Support/nl.Kasboekie.Kasboekie/kasboek.sqlite` |
| Linux   | `~/.local/share/kasboekie/kasboek.sqlite`                    |

Set `KASBOEK_DB=/some/path.sqlite` to use another file. Back this file up to keep your history.

On Linux the app needs the usual desktop libraries at runtime (`libxkbcommon-x11`,
Vulkan or OpenGL drivers).

## Development

```sh
./dev.sh                                  # run the app, restart it on every code change
KASBOEK_DB=/tmp/dev.sqlite ./dev.sh       # the same, without touching your own data
cargo test
cargo clippy --all-targets
```

`dev.sh` needs [watchexec](https://github.com/watchexec/watchexec): `brew install watchexec` or
`cargo install --locked watchexec-cli`.

The core (`money`, `model`, `db`, `import`, `categorize`, `stats`) has no UI code and is
unit-tested; the screens live in `src/ui/`.
