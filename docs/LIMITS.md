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
