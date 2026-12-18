use crate::Store;
use anyhow::{Context, Result, ensure};
use fx_core::{Candle, Timeframe, pair_spec};
use std::io::BufRead;

const HEADER: &str = "time,open,high,low,close";
// Limit times to calendar years 0001 through 9999 so downstream time arithmetic stays in range.
const MIN_TIMESTAMP: i64 = -62_135_596_800;
const MAX_TIMESTAMP: i64 = 253_402_300_799;

#[derive(Debug, PartialEq, Eq)]
pub struct Gap {
    pub line: usize,
    pub previous_time: i64,
    pub next_time: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ImportReport {
    pub candles_written: usize,
    pub gaps: Vec<Gap>,
}

pub fn import_csv(
    store: &mut Store,
    pair: &str,
    tf: Timeframe,
    reader: impl BufRead,
    now: i64,
) -> Result<ImportReport> {
    let spec = pair_spec(pair).context("unsupported pair")?;
    let mut lines = reader.lines().enumerate();
    let (_, header) = lines.next().context("line 1: missing CSV header")?;
    let header = header.context("line 1: cannot read header")?;
    ensure!(header == HEADER, "line 1: expected header {HEADER}");

    let mut candles: Vec<Candle> = Vec::new();
    let mut gaps = Vec::new();
    for (index, row) in lines {
        let line = index + 1;
        let row = row.with_context(|| format!("line {line}: cannot read row"))?;
        let candle = parse_candle(&row).with_context(|| format!("line {line}"))?;
        ensure!(
            candle.ts + tf.secs() <= now,
            "line {line}: candle is still open"
        );
        if let Some(previous) = candles.last() {
            ensure!(candle.ts != previous.ts, "line {line}: duplicate timestamp");
            ensure!(
                candle.ts > previous.ts,
                "line {line}: timestamps must be ascending"
            );
            if candle.ts - previous.ts > tf.secs() {
                gaps.push(Gap {
                    line,
                    previous_time: previous.ts,
                    next_time: candle.ts,
                });
            }
        }
        candles.push(candle);
    }
    ensure!(!candles.is_empty(), "line 2: expected a candle");
    let candles_written = store.upsert_candles(spec.name, tf, &candles)?;
    Ok(ImportReport {
        candles_written,
        gaps,
    })
}

fn parse_candle(row: &str) -> Result<Candle> {
    let mut fields = row.split(',').map(str::trim);
    let [
        Some(time),
        Some(open),
        Some(high),
        Some(low),
        Some(close),
        None,
    ] = std::array::from_fn(|_| fields.next())
    else {
        anyhow::bail!("expected five fields");
    };
    let ts = time
        .parse::<i64>()
        .context("time must be integer Unix seconds")?;
    ensure!(
        (MIN_TIMESTAMP..=MAX_TIMESTAMP).contains(&ts),
        "time must be in years 0001 through 9999 UTC"
    );
    let open = parse_price("open", open)?;
    let high = parse_price("high", high)?;
    let low = parse_price("low", low)?;
    let close = parse_price("close", close)?;
    ensure!(high >= low, "high must be at least low");
    ensure!(
        (low..=high).contains(&open),
        "open must be between low and high"
    );
    ensure!(
        (low..=high).contains(&close),
        "close must be between low and high"
    );
    Ok(Candle {
        ts,
        open,
        high,
        low,
        close,
    })
}

fn parse_price(field: &str, value: &str) -> Result<f64> {
    let price = value
        .parse::<f64>()
        .with_context(|| format!("{field} must be a number"))?;
    ensure!(
        price.is_finite() && price > 0.0,
        "{field} must be finite and positive"
    );
    Ok(price)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIR: &str = "EURUSD";
    const TF: Timeframe = Timeframe::H1;
    const FIRST_TIME: i64 = 1_700_002_800;
    const NOW: i64 = FIRST_TIME + 10_800;
    const PRICES: &str = "1.1,1.2,1.0,1.15";

    fn csv_with_second(ts: i64, prices: &str) -> String {
        format!("{HEADER}\r\n{FIRST_TIME},{PRICES}\r\n{ts},{prices}\r\n")
    }

    fn assert_rejected(csv: &str, line: usize, reason: &str) {
        let mut store = Store::memory().unwrap();
        let original = Candle {
            ts: FIRST_TIME,
            open: 2.0,
            high: 2.0,
            low: 2.0,
            close: 2.0,
        };
        store.upsert_candles(PAIR, TF, &[original]).unwrap();
        let err = import_csv(&mut store, PAIR, TF, csv.as_bytes(), NOW).unwrap_err();
        let message = format!("{err:#}");
        assert!(message.starts_with(&format!("line {line}:")), "{message}");
        assert!(message.contains(reason), "{message}");
        assert_eq!(store.load(PAIR, TF, 10).unwrap(), [original]);
    }

    #[test]
    fn imports_and_reimports_contiguous_candles() {
        let next = FIRST_TIME + TF.secs();
        let csv = csv_with_second(next, PRICES);
        let mut store = Store::memory().unwrap();
        for _ in 0..2 {
            let report =
                import_csv(&mut store, "eur/usd", TF, csv.as_bytes(), next + TF.secs()).unwrap();
            assert_eq!(
                report,
                ImportReport {
                    candles_written: 2,
                    gaps: vec![]
                }
            );
        }
        let first = Candle {
            ts: FIRST_TIME,
            open: 1.1,
            high: 1.2,
            low: 1.0,
            close: 1.15,
        };
        assert_eq!(
            store.load(PAIR, TF, 10).unwrap(),
            [first, Candle { ts: next, ..first }]
        );
        assert_eq!(store.count(PAIR, Timeframe::M15).unwrap(), 0);
    }

    #[test]
    fn rejects_unsorted_timestamps() {
        assert_rejected(
            &csv_with_second(FIRST_TIME - TF.secs(), PRICES),
            3,
            "ascending",
        );
    }

    #[test]
    fn rejects_duplicate_timestamps() {
        assert_rejected(
            &csv_with_second(FIRST_TIME, PRICES),
            3,
            "duplicate timestamp",
        );
    }

    #[test]
    fn rejects_a_still_open_candle() {
        let ts = NOW - TF.secs() + 1;
        assert_rejected(&csv_with_second(ts, PRICES), 3, "candle is still open");
    }

    #[test]
    fn rejects_bad_numbers_and_ohlc_ranges() {
        let next = FIRST_TIME + TF.secs();
        for (prices, reason) in [
            ("x,1.2,1.0,1.15", "open must be a number"),
            ("1.1,inf,1.0,1.15", "high must be finite and positive"),
            ("1.1,1.2,0,1.15", "low must be finite and positive"),
            ("1.1,1.2,1.0,-1.15", "close must be finite and positive"),
            ("1.1,1.2,1.0,NaN", "close must be finite and positive"),
            ("1.1,1.0,1.2,1.15", "high must be at least low"),
            ("1.25,1.2,1.0,1.15", "open must be between low and high"),
            ("1.1,1.2,1.0,0.9", "close must be between low and high"),
        ] {
            assert_rejected(&csv_with_second(next, prices), 3, reason);
        }
        assert_rejected(
            &format!("{HEADER}\n1.5,{PRICES}"),
            2,
            "integer Unix seconds",
        );
        assert_rejected(
            &format!("{HEADER}\n{},{PRICES}", i64::MIN),
            2,
            "years 0001 through 9999",
        );
    }

    #[test]
    fn rejects_bad_structure_at_the_first_invalid_line() {
        assert_rejected("timestamp,open,high,low,close", 1, "expected header");
        assert_rejected(HEADER, 2, "expected a candle");
        assert_rejected(
            &format!("{HEADER}\n{FIRST_TIME},{PRICES}\n\ninvalid"),
            3,
            "expected five fields",
        );
        assert_rejected(
            &csv_with_second(FIRST_TIME + TF.secs(), "1.1,1.2,1.0,1.15,0"),
            3,
            "expected five fields",
        );
    }

    #[test]
    fn reports_gaps_without_filling_them() {
        let next = FIRST_TIME + 2 * TF.secs();
        let csv = csv_with_second(next, PRICES);
        let mut store = Store::memory().unwrap();
        let report = import_csv(&mut store, PAIR, TF, csv.as_bytes(), NOW).unwrap();
        assert_eq!(report.candles_written, 2);
        assert_eq!(
            report.gaps,
            [Gap {
                line: 3,
                previous_time: FIRST_TIME,
                next_time: next
            }]
        );
        let times: Vec<_> = store
            .load(PAIR, TF, 10)
            .unwrap()
            .into_iter()
            .map(|c| c.ts)
            .collect();
        assert_eq!(times, [FIRST_TIME, next]);
    }
}
