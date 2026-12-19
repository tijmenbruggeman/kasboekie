//! Rabobank "CSV (nieuw)" export: comma separated, quoted, Windows-1252,
//! amounts like `-25,00`.

use anyhow::{Context, Result, anyhow, bail};
use chrono::NaiveDate;

use super::decode_text;
use crate::db::normalize_iban;
use crate::money;

#[derive(Clone, Debug, PartialEq)]
pub struct BankLine {
    pub own_iban: String,
    pub seq: String,
    pub date: NaiveDate,
    pub amount: i64,
    pub counter_iban: String,
    pub counterparty: String,
    pub description: String,
    /// Rabobank transaction code: `bc` card payment, `id` iDEAL, `ei` direct debit, ...
    pub code: String,
}

impl BankLine {
    /// Stable key so that importing an overlapping export twice adds nothing.
    pub fn import_key(&self) -> String {
        format!("rabo:{}:{}", self.own_iban, self.seq)
    }
}

pub fn parse(bytes: &[u8]) -> Result<Vec<BankLine>> {
    let text = decode_text(bytes);
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers = reader.headers().context("reading header row")?.clone();
    let col = |name: &str| headers.iter().position(|h| h.trim() == name);
    let need = |name: &str| {
        col(name)
            .ok_or_else(|| anyhow!("column \"{name}\" is missing: is this a Rabobank CSV export?"))
    };

    let c_iban = need("IBAN/BBAN")?;
    let c_seq = need("Volgnr")?;
    let c_date = need("Datum")?;
    let c_amount = need("Bedrag")?;
    let c_counter_iban = col("Tegenrekening IBAN/BBAN");
    let c_name = col("Naam tegenpartij");
    let c_final = col("Naam uiteindelijke partij");
    let c_code = col("Code");
    let c_desc: Vec<usize> = ["Omschrijving-1", "Omschrijving-2", "Omschrijving-3"]
        .iter()
        .filter_map(|n| col(n))
        .collect();

    let mut lines = Vec::new();
    for (i, record) in reader.records().enumerate() {
        let record = record.with_context(|| format!("reading line {}", i + 2))?;
        let get = |c: Option<usize>| {
            c.and_then(|c| record.get(c))
                .map(str::trim)
                .unwrap_or("")
                .to_owned()
        };
        let date_raw = get(Some(c_date));
        if date_raw.is_empty() {
            continue;
        }
        let date = NaiveDate::parse_from_str(&date_raw, "%Y-%m-%d")
            .or_else(|_| NaiveDate::parse_from_str(&date_raw, "%d-%m-%Y"))
            .with_context(|| format!("line {}: date \"{date_raw}\"", i + 2))?;
        let amount_raw = get(Some(c_amount));
        let Some(amount) = money::parse_amount(&amount_raw) else {
            bail!("line {}: amount \"{amount_raw}\"", i + 2);
        };
        let mut counterparty = get(c_name);
        if counterparty.is_empty() {
            counterparty = get(c_final);
        }
        let description = c_desc
            .iter()
            .map(|c| get(Some(*c)))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if counterparty.is_empty() {
            counterparty = description.chars().take(40).collect();
        }
        lines.push(BankLine {
            own_iban: normalize_iban(&get(Some(c_iban))),
            seq: get(Some(c_seq)),
            date,
            amount,
            counter_iban: normalize_iban(&get(c_counter_iban)),
            counterparty,
            description,
            code: get(c_code),
        });
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &[u8] = b"\"IBAN/BBAN\",\"Munt\",\"BIC\",\"Volgnr\",\"Datum\",\"Rentedatum\",\"Bedrag\",\"Saldo na trn\",\"Tegenrekening IBAN/BBAN\",\"Naam tegenpartij\",\"Naam uiteindelijke partij\",\"Naam initi\xEBrende partij\",\"BIC tegenpartij\",\"Code\",\"Batch ID\",\"Transactiereferentie\",\"Machtigingskenmerk\",\"Incassant ID\",\"Betalingskenmerk\",\"Omschrijving-1\",\"Omschrijving-2\",\"Omschrijving-3\",\"Reden retour\",\"Oorspr bedrag\",\"Oorspr munt\",\"Koers\"\n";

    fn sample() -> Vec<u8> {
        let mut out = HEADER.to_vec();
        out.extend_from_slice(
            b"\"NL00TEST0123456789\",\"EUR\",\"RABONL2U\",\"000000000000000101\",\"2026-11-01\",\"2026-11-01\",\"-1.058,08\",\"+130,42\",\"\",\"Lidl 123 Utrecht\",\"\",\"\",\"\",\"bc\",\"\",\"\",\"\",\"\",\"\",\"UTRECHT, NLD\",\". Pas: 6xxxx\",\"\",\"\",\"\",\"\",\"\"\n\
              \"NL00TEST0123456789\",\"EUR\",\"RABONL2U\",\"000000000000000102\",\"2026-11-02\",\"2026-11-02\",\"+80,00\",\"+210,42\",\"NL00TEST0000000001\",\"J. Caf\xE9\",\"\",\"\",\"RABONL2U\",\"cb\",\"\",\"\",\"\",\"\",\"\",\"Terugbetaling\",\" \",\"\",\"\",\"\",\"\",\"\"\n",
        );
        out
    }

    #[test]
    fn parses_windows_1252_export() {
        let lines = parse(&sample()).unwrap();
        assert_eq!(lines.len(), 2);
        let a = &lines[0];
        assert_eq!(a.own_iban, "NL00TEST0123456789");
        assert_eq!(a.date, NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
        assert_eq!(a.amount, -105808);
        assert_eq!(a.counterparty, "Lidl 123 Utrecht");
        assert_eq!(a.description, "UTRECHT, NLD . Pas: 6xxxx");
        assert_eq!(a.code, "bc");
        assert_eq!(a.import_key(), "rabo:NL00TEST0123456789:000000000000000101");
        let b = &lines[1];
        assert_eq!(b.counterparty, "J. Café");
        assert_eq!(b.amount, 8000);
        assert_eq!(b.counter_iban, "NL00TEST0000000001");
        assert_eq!(b.description, "Terugbetaling");
    }

    #[test]
    fn rejects_other_csv() {
        let err = parse(b"a,b,c\n1,2,3\n").unwrap_err();
        assert!(err.to_string().contains("Rabobank"));
    }
}
