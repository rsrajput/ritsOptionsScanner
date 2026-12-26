# ritsOptionsScanner

A Linux console application in Rust that reads Nifty 50 and India VIX end-of-day (EOD) data and suggests a **hedged weekly option-selling strategy** for Nifty 50, or tells you to stay out.

**Priority: capital preservation first, returns second.**

> The rules are heuristics and have **not been backtested**. This is not financial advice. Paper trade before using real money.

## What it does
- Classifies the market as BULLISH, BEARISH, SIDEWAYS or UNCLEAR
- Suggests a bull put spread, bear call spread, short iron condor, or NO TRADE
- Gives the strikes to buy (hedge) and sell
- Sizes the position from your capital and risk limit
- Never suggests a naked short option

## Requirements
- Linux
- Rust with Cargo, edition 2021, version 1.70 or later ([rustup.rs](https://rustup.rs))
- `curl` (`sudo apt install curl`)
- No external Rust crates

## Compile
    cargo build --release

The binary is `target/release/ritsOptionsScanner`. **Run it from the project folder**, because data paths are relative.

## First-time setup
    ./target/release/ritsOptionsScanner --download

This fetches the last 250 calendar days of NSE's daily index close files into `data/raw/`. At least 60 trading days are needed. Use `--days N` (up to 1000) for a different period.

## Daily routine
Run after NSE has published the day's closing files.

    ./target/release/ritsOptionsScanner --download
    ./target/release/ritsOptionsScanner --capital 1500000 --risk 1

1. `--download` fetches only the files you do not have yet. It does not scan.
2. Running without it processes local data into `data/market.csv` and scans.
3. If a trade is suggested, enter the premiums in `data/chain.csv` and run the scan again.
4. Check the date in the report header is the latest trading day.

## Commands
| Command | Purpose |
|---|---|
| `--download [--days N]` | Download Nifty and VIX data |
| (no command) or `scan` | Process data and scan |
| `add DATE OPEN HIGH LOW CLOSE VIX` | Enter one day by hand |
| `import NIFTY.csv VIX.csv` | Import history CSVs with Date, Open, High, Low, Close columns |

A downloaded file overrides a manual entry for the same date.

## Scan options
| Option | Default | Meaning |
|---|---|---|
| `--capital N` | 1000000 | Trading capital in rupees |
| `--risk PCT` | 1 | Maximum loss per trade, % of capital (capped at 2) |
| `--width PTS` | 200 | Distance to the hedge strike (multiple of 50) |
| `--expiry DATE` | First Tuesday at least 2 days after the data date | Set this for holiday-shifted expiries |

## Optional input files

### data/chain.csv (option premiums)
The first line is the **data date, expiry date**. Then one row per strike: strike, call price, put price. Include every strike the scanner suggested. Format:

    YYYY-MM-DD,YYYY-MM-DD
    strike,ce,pe
    <strike>,<call price>,<put price>

If either date does not match the scan, or a strike is missing, the report says premiums are not verified.

### data/events.csv (days to avoid)
    date,description
    YYYY-MM-DD,RBI policy

An event after the data date and on or before expiry blocks the trade.

## How it decides

### Market view
| View | Conditions | Suggestion |
|---|---|---|
| Bullish | Close > EMA20 > EMA50, +DI > -DI, ADX 20 or more | Bull put spread |
| Bearish | Close < EMA20 < EMA50, -DI > +DI, ADX 20 or more | Bear call spread |
| Sideways | ADX below 20, RSI 40 to 60, close within 1 ATR of EMA20 | Short iron condor |
| Unclear | Anything else | No trade |

### No-trade filters
- Data more than 4 days old
- VIX 20 or higher, or below 10
- 20-day realised volatility above VIX
- VIX up more than 15% in a day
- Day's range above 2 ATR, or opening gap above 1.5 ATR
- Expiry already past, or a listed event before expiry

### Strikes
- Expected move = close × VIX/100 × √(days to expiry / 365)
- Short strikes lie beyond both 1.1 times the expected move (1.25 for a condor) and the 10-day low or high, rounded outward to 50
- Hedge strikes are `--width` points further out

### Position size
- Max loss per lot = (width − net credit) × 65
- Lots = risk budget ÷ max loss per lot, rounded down
- **SKIP** means do not trade: the credit is below 10% of width (or invalid), or one lot exceeds the risk budget. Strikes and other figures may still be printed.

## Trade management
- Place the hedge (buy) legs first
- Stop when the cost to close reaches 2 times the credit
- Take profit when it falls to half the credit
- Exit if Nifty touches a short strike
- Close by the day before expiry

The scanner prints these rules but does not monitor positions or place orders.

## Limitations
- EOD data only; overnight gaps can jump past a stop
- Brokerage, taxes, slippage and margin are not calculated
- Lot size (65) is set in `src/main.rs`; check it against NSE's current contract file
- NSE may change its file format or block automated downloads

## Troubleshooting
| Problem | Fix |
|---|---|
| Usage message has no `--download` | Old source or binary: run `touch src/*.rs`, then rebuild |
| `cannot run curl` | `sudo apt install curl` |
| Repeated HTTP 401 or 403 | NSE is blocking the request; try later, or use `import` |
| `need 60+ days of history` | `--download --days 400` |
| `no India VIX row` | The file lacks VIX; check it in `data/raw/`, or use `import` |

## Project layout
    Cargo.toml
    src/main.rs        indicators, rules, commands
    src/download.rs    downloader and raw-file parser
    data/              local data (not committed)
