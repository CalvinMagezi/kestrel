# Limits

Read this before trusting any number Kestrel shows.

## What the results mean
- The strategy that ships with Kestrel showed no edge over random entries on the data it was tested on (EURUSD, hourly, about 3,000 bars, modelled costs). That is one pair, one window, one set of parameters. It is a measurement, not a conclusion about smart money concepts.
- A backtest uses mid prices and modelled spread, slippage and swap. Real brokers differ, and the swap table is illustrative.
- A few hundred trades are needed before a small edge becomes visible. A forward test of a few weeks is a start, not proof.

## The data
- Automatic polling uses Yahoo's public chart endpoint. It is unofficial, has no service guarantee, can change or throttle without notice, and its terms are the user's responsibility. Kestrel caches downloads and can backtest stored candles, including imported history, without contacting Yahoo.
- Yahoo's four-hour candles are built from hourly candles. A late final hourly bar is handled with a ten-minute grace window, not perfectly.
- FX volume is not available and is not used.

### Import candles from CSV

```sh
fxh import-csv EURUSD H1 candles.csv --data-dir ./fx-data
```

Use a supported pair and one of `M15`, `H1`, `H4`, or `D1`. The command uses the daemon's candle store in the chosen data directory, which defaults to `./fx-data`. It runs without starting the daemon or making network requests. An import replaces stored candles at matching timestamps for that pair and timeframe. Later Yahoo polls can also replace overlapping candles.

Supply closed candles at the selected timeframe in a UTF-8 file with the exact header below and one unquoted, comma-separated row per candle. The primary timestamp format is integer Unix seconds. `time` is the candle's opening time in UTC, in calendar years 0001 through 9999. Use strictly ascending timestamps. A candle must have closed by the time the import starts, according to the system clock. Prices must be finite and positive, with `high >= low` and both `open` and `close` inside that range.

```csv
time,open,high,low,close
1700002800,1.1000,1.1020,1.0990,1.1010
1700006400,1.1010,1.1030,1.1000,1.1020
```

The first invalid line rejects the entire file and leaves existing candles intact. The command reports each gap between consecutive CSV rows whose timestamps are more than one timeframe apart, including market closures. It stores only the supplied rows.

## The journal
- It is tamper-evident, not tamper-proof. Editing or deleting an entry in the middle breaks the chain. Deleting the newest entries cannot be detected unless the latest seal was noted elsewhere. Someone who controls the device can rebuild the whole chain from scratch.
- Old entries are pruned after 20,000 rows. The chain stays valid from the oldest row kept.

## The app
- The daemon survives the screen closing as a foreground service. Phone makers add their own battery rules (Samsung's sleeping apps, for example) that the app can only point you to.
- Sharing very large exports is capped at the newest 200,000 characters. The full journal is available from the local API.
- One timeframe at a time, three majors by default, USD-based or USD-quoted pairs only.
- Alerts are checked every 30 seconds and are only as timely as the candles: setups form when an hourly candle closes.

## Cost profiles
- The built-in `default` profile holds the illustrative numbers Kestrel has always used. It is not a broker quote and no profile is claimed to be accurate.
- A profile sets `spread_pips` and the long and short swap per standard lot per night (`swap_long_usd`, `swap_short_usd`) for each pair, plus `slippage_pips` for the profile and an optional `swap_enabled` flag. A pair may add `sessions` to override its spread in fixed UTC buckets: `asia` 00:00 to 07:00, `london` 07:00 to 13:00, `new_york` 13:00 to 21:00 and `off_hours` 21:00 to 24:00. The buckets do not adjust for daylight saving. Pairs left out of a profile keep the built-in illustrative numbers.
- Profiles load from JSON with `--profiles <file>` and `--profile <name>`. The backtester and the live paper loop both use the selected profile. The risk engine's maximum spread check reads the pair's base spread; fills use the session spread for the candle timestamp.
- Example file:
```json
{
  "profiles": {
    "my_broker": {
      "slippage_pips": 0.4,
      "swap_enabled": true,
      "pairs": {
        "EURUSD": {
          "spread_pips": 1.2,
          "sessions": {"asia": 1.8, "london": 0.9, "new_york": 1.1},
          "swap_long_usd": -7.0,
          "swap_short_usd": 2.5
        }
      }
    }
  }
}
```
- To fill a profile from real broker quote samples, record timestamped bid and ask quotes for each pair you trade. Convert each sample to pips with `(ask - bid) / pip`, where a pip is 0.0001 for USD-quoted pairs and 0.01 for USDJPY. Sort samples into the UTC session buckets if you want session spreads and summarise each bucket with the statistic that matches your question, for example the median for a typical cost or a high percentile for a conservative one. Use the base `spread_pips` for the overall median when you do not want session overrides.
- Estimate `slippage_pips` from the adverse difference in pips between the quote when an order was sent and the actual fill, using your own fill history where available. Estimate swaps from the broker contract specification or rollover statements as USD per standard lot for one night; Kestrel applies its own triple swap on Wednesday, so enter a single-night amount. If you have no samples for a number, write down that it is a guess.
- Quote samples only cover the minutes, pairs and market conditions you recorded. Spread widening, commissions, requotes, execution delays, financing changes and broker differences remain unmodelled, so a filled profile is still an assumption, not a promise.
