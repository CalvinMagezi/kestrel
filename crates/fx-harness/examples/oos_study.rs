use anyhow::{Context, Result};
use fx_core::backtest::{self, BacktestConfig, Report};
use fx_core::stats::{Interval, default_bootstrap};
use fx_core::types::PAIRS;
use fx_core::{Candle, Timeframe};
use fx_feed::yahoo;
use std::time::{SystemTime, UNIX_EPOCH};

const IN_SAMPLE_PERCENT: usize = 70;
const FULL_PERCENT: usize = 100;
const POOLED_BOOTSTRAP_SEED: u64 = 42;
const TIMEFRAMES: [Timeframe; 2] = [Timeframe::H1, Timeframe::H4];

struct Cell {
    timeframe: Timeframe,
    first_ts: i64,
    in_sample_bars: usize,
    report: Report,
}

fn backtest_cell(pair: &str, timeframe: Timeframe, candles: &[Candle]) -> Result<Cell> {
    let split = candles.len() * IN_SAMPLE_PERCENT / FULL_PERCENT;
    let report = backtest::run(pair, &candles[split..], &BacktestConfig::default())
        .map_err(anyhow::Error::msg)
        .with_context(|| format!("{pair} {timeframe:?} backtest"))?;
    Ok(Cell {
        timeframe,
        first_ts: candles[0].ts,
        in_sample_bars: split,
        report,
    })
}

fn mean(sum: f64, count: usize) -> String {
    if count == 0 {
        return "n/a".into();
    }
    format!("{:+.4}", sum / count as f64)
}

fn interval(interval: Option<&Interval>) -> String {
    interval.map_or_else(
        || "n/a".into(),
        |ci| format!("[{:+.4}, {:+.4}]", ci.low, ci.high),
    )
}

fn print_pool<'a>(label: &str, cells: impl Iterator<Item = &'a Cell>) {
    let mut strategy_rs = Vec::new();
    let mut random_sum = 0.0;
    let mut random_count = 0;
    for cell in cells {
        strategy_rs.extend(cell.report.trades.iter().map(|trade| trade.r));
        if let Some(baseline) = &cell.report.baseline {
            random_sum += baseline.expectancy_r * baseline.trades as f64;
            random_count += baseline.trades;
        }
    }
    let ci = default_bootstrap(&strategy_rs, POOLED_BOOTSTRAP_SEED);
    println!(
        "| {label} | {} | {} | {} | {random_count} | {} |",
        strategy_rs.len(),
        mean(strategy_rs.iter().sum(), strategy_rs.len()),
        interval(ci.as_ref()),
        mean(random_sum, random_count),
    );
}

fn print_results(cells: &[Cell]) {
    println!(
        "| Series | Strategy trades | Strategy mean R | Strategy 95% interval, R | Random trades | Random mean R |"
    );
    println!("|---|---:|---:|---:|---:|---:|");
    for cell in cells {
        let report = &cell.report;
        let (random_count, random_mean) = report.baseline.as_ref().map_or_else(
            || (0, "n/a".into()),
            |baseline| (baseline.trades, format!("{:+.4}", baseline.expectancy_r)),
        );
        println!(
            "| {} {:?} | {} | {} | {} | {random_count} | {random_mean} |",
            report.pair,
            cell.timeframe,
            report.summary.trades,
            mean(
                report.trades.iter().map(|trade| trade.r).sum(),
                report.summary.trades
            ),
            interval(report.bootstrap.as_ref()),
        );
    }
    print_pool("All cells", cells.iter());
    print_pool(
        "Excluding EURUSD H1",
        cells
            .iter()
            .filter(|cell| cell.report.pair != "EURUSD" || cell.timeframe != Timeframe::H1),
    );
    println!();
    println!("Candle opens in Unix seconds UTC.");
    println!();
    println!("| Series | First open | First OOS open | Last open | In-sample bars | OOS bars |");
    println!("|---|---:|---:|---:|---:|---:|");
    for cell in cells {
        let report = &cell.report;
        println!(
            "| {} {:?} | {} | {} | {} | {} | {} |",
            report.pair,
            cell.timeframe,
            cell.first_ts,
            report.first_ts,
            report.last_ts,
            cell.in_sample_bars,
            report.bars,
        );
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let now = i64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?;
    let client = yahoo::client()?;
    let mut cells = Vec::new();
    for spec in PAIRS {
        let (hourly, _) = yahoo::fetch(&client, spec.name, Timeframe::H1, now, true)
            .await
            .with_context(|| format!("Yahoo full hourly history for {}", spec.name))?;
        let four_hourly = yahoo::aggregate(&hourly, Timeframe::H4.secs(), now);
        for (timeframe, candles) in TIMEFRAMES.into_iter().zip([hourly, four_hourly]) {
            cells.push(backtest_cell(spec.name, timeframe, &candles)?);
        }
    }
    println!("Candle close cutoff, Unix seconds UTC: {now}\n");
    print_results(&cells);
    Ok(())
}
