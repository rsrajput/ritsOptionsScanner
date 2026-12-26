//! ritsOptionsScanner: EOD Nifty 50 weekly credit-spread scanner. No external crates.
#![allow(non_snake_case)]
use std::{collections::BTreeMap, env, fs, process};

mod download;

const LOT: f64 = 65.0; // verify against the NSE contract file
const DATA: &str = "data/market.csv"; // date,open,high,low,close,vix

#[derive(Clone, Copy)]
struct Bar { o: f64, h: f64, l: f64, c: f64, vix: f64 }
type Res<T> = Result<T, String>;

// days since 1970-01-01
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
fn civil(z: i64) -> String {
    let z = z + 719468;
    let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{:02}-{:02}", yoe + era * 400 + i64::from(m <= 2), m, d)
}
// accepts 2026-12-24, 24-Dec-2026, 24 Dec 2026
fn date(s: &str) -> Res<i64> {
    let p: Vec<&str> = s.trim().split(&['-', ' '][..]).collect();
    let bad = || format!("bad date '{s}'");
    if p.len() != 3 { return Err(bad()); }
    let n = |x: &str| x.parse::<i64>().map_err(|_| bad());
    let (y, m, d) = if p[0].len() == 4 {
        (n(p[0])?, n(p[1])?, n(p[2])?)
    } else if let Ok(m) = p[1].parse::<i64>() {
        (n(p[2])?, m, n(p[0])?)
    } else {
        let names = ["jan","feb","mar","apr","may","jun","jul","aug","sep","oct","nov","dec"];
        let key = p[1].to_lowercase();
        let m = names.iter().position(|x| key.starts_with(x)).ok_or_else(bad)? as i64 + 1;
        (n(p[2])?, m, n(p[0])?)
    };
    let z = days(y, m, d);
    if civil(z) != format!("{y:04}-{m:02}-{d:02}") { return Err(bad()); }
    Ok(z)
}
fn fields(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut q) = (vec![], String::new(), false);
    for ch in line.trim_start_matches('\u{feff}').chars() {
        match ch {
            '"' => q = !q,
            ',' if !q => { out.push(cur.trim().to_string()); cur.clear(); }
            _ => cur.push(ch),
        }
    }
    out.push(cur.trim().to_string());
    out
}
fn num(s: &str) -> Res<f64> {
    s.replace(',', "").parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| format!("bad number '{s}'"))
}
fn read(path: &str) -> Res<String> { fs::read_to_string(path).map_err(|e| format!("{path}: {e}")) }

fn valid(b: Bar) -> Res<Bar> {
    if b.h < b.o.max(b.c) || b.l > b.o.min(b.c) { return Err("OHLC inconsistent".into()); }
    Ok(b)
}
fn load() -> Res<BTreeMap<i64, Bar>> {
    let mut m = BTreeMap::new();
    for line in fs::read_to_string(DATA).unwrap_or_default().lines().skip(1) {
        let f = fields(line);
        if f.len() < 6 { return Err(format!("short row: {line}")); }
        let b = Bar { o: num(&f[1])?, h: num(&f[2])?, l: num(&f[3])?, c: num(&f[4])?, vix: num(&f[5])? };
        m.insert(date(&f[0])?, valid(b)?);
    }
    Ok(m)
}
fn save(m: &BTreeMap<i64, Bar>) -> Res<()> {
    let mut s = String::from("date,open,high,low,close,vix\n");
    for (d, b) in m {
        s += &format!("{},{},{},{},{},{}\n", civil(*d), b.o, b.h, b.l, b.c, b.vix);
    }
    fs::create_dir_all("data").map_err(|e| e.to_string())?;
    fs::write(DATA, s).map_err(|e| e.to_string())
}
// read an NSE-style history file by header names: date -> [open, high, low, close]
fn history(path: &str) -> Res<BTreeMap<i64, [f64; 4]>> {
    let text = read(path)?;
    let mut lines = text.lines();
    let head: Vec<String> = fields(lines.next().ok_or("empty file")?).iter().map(|h| h.to_lowercase()).collect();
    let col = |n: &str| head.iter().position(|h| h.starts_with(n)).ok_or(format!("{path}: no '{n}' column"));
    let idx = [col("date")?, col("open")?, col("high")?, col("low")?, col("close")?];
    let mut m = BTreeMap::new();
    for line in lines.filter(|l| !l.trim().is_empty()) {
        let f = fields(line);
        let get = |i: usize| f.get(idx[i]).map(String::as_str).unwrap_or("");
        let row = (|| -> Res<_> { Ok((date(get(0))?, [num(get(1))?, num(get(2))?, num(get(3))?, num(get(4))?])) })();
        match row { Ok((d, v)) => { m.insert(d, v); } Err(e) => eprintln!("skipped row ({e})") }
    }
    Ok(m)
}

fn ema(x: &[f64], n: usize) -> f64 {
    let k = 2.0 / (n as f64 + 1.0);
    x.iter().skip(1).fold(x[0], |e, v| e + k * (v - e))
}
// Wilder ATR, +DI, -DI, ADX, RSI (period 14)
fn wilder(b: &[Bar]) -> [f64; 5] {
    let (mut tr, mut p, mut m, mut adx, mut up, mut dn) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    let (mut pdi, mut mdi) = (0.0_f64, 0.0_f64);
    for (i, w) in b.windows(2).enumerate() {
        let (a, c) = (w[0], w[1]);
        let k = 1.0 / (i + 1).min(14) as f64; // simple average seed, then Wilder
        let t = (c.h - c.l).max((c.h - a.c).abs()).max((c.l - a.c).abs());
        let (u, d) = (c.h - a.h, a.l - c.l);
        tr += k * (t - tr);
        p += k * (if u > d && u > 0.0 { u } else { 0.0 } - p);
        m += k * (if d > u && d > 0.0 { d } else { 0.0 } - m);
        up += k * ((c.c - a.c).max(0.0) - up);
        dn += k * ((a.c - c.c).max(0.0) - dn);
        pdi = 100.0 * p / tr.max(1e-9);
        mdi = 100.0 * m / tr.max(1e-9);
        adx += k * (100.0 * (pdi - mdi).abs() / (pdi + mdi).max(1e-9) - adx);
    }
    [tr, pdi, mdi, adx, 100.0 * up / (up + dn).max(1e-9)]
}

fn today() -> Res<i64> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?.as_secs() as i64;
    Ok((secs + 19_800) / 86_400) // IST
}

fn scan(args: &[String]) -> Res<()> {
    let opt = |k: &str, d: f64| -> Res<f64> {
        match args.iter().position(|a| a == k) {
            Some(i) => num(args.get(i + 1).ok_or(format!("{k} needs a value"))?),
            None => Ok(d),
        }
    };
    let capital = opt("--capital", 1_000_000.0)?;
    let risk = opt("--risk", 1.0)?.min(2.0); // hard cap 2% per trade
    let width = opt("--width", 200.0)?;
    if width % 50.0 != 0.0 { return Err("--width must be a multiple of 50".into()); }

    let mut m = load()?;
    download::merge(&mut m)?;
    if !m.is_empty() { save(&m)?; }
    if m.len() < 60 { return Err(format!("need 60+ days of history, have {} (run with --download first)", m.len())); }
    let bars: Vec<Bar> = m.values().copied().collect();
    let last = *m.keys().next_back().unwrap();
    let (n, b) = (bars.len(), bars[bars.len() - 1]);
    let closes: Vec<f64> = bars.iter().map(|b| b.c).collect();
    let (e20, e50) = (ema(&closes, 20), ema(&closes, 50));
    let [atr, pdi, mdi, adx, rsi] = wilder(&bars);
    let rets: Vec<f64> = closes[n - 21..].windows(2).map(|w| (w[1] / w[0]).ln()).collect();
    let mean = rets.iter().sum::<f64>() / 20.0;
    let rv = (rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / 19.0 * 252.0).sqrt() * 100.0;

    // expiry: next Tuesday at least 2 days out, unless given (holidays)
    let expiry = match args.iter().position(|a| a == "--expiry") {
        Some(i) => date(args.get(i + 1).ok_or("--expiry needs a date")?)?,
        None => (last + 2..last + 10).find(|d| (d + 4).rem_euclid(7) == 2).unwrap(),
    };
    let dte = expiry - last;
    if dte < 1 { return Err("expiry must be after the last data date".into()); }

    let bull = b.c > e20 && e20 > e50 && pdi > mdi && adx >= 20.0;
    let bear = b.c < e20 && e20 < e50 && mdi > pdi && adx >= 20.0;
    let side = adx < 20.0 && (40.0..=60.0).contains(&rsi) && (b.c - e20).abs() <= atr;
    let view = if bull { "BULLISH" } else if bear { "BEARISH" } else if side { "SIDEWAYS" } else { "UNCLEAR" };

    println!("=== ritsOptionsScanner | EOD {} | expiry {} ({dte} days) ===", civil(last), civil(expiry));
    println!("Close {:.2}  EMA20 {e20:.0}  EMA50 {e50:.0}  ATR {atr:.0}", b.c);
    println!("ADX {adx:.1}  +DI {pdi:.1}  -DI {mdi:.1}  RSI {rsi:.1}");
    println!("India VIX {:.2}  20d realised vol {rv:.2}\nMARKET VIEW: {view}\n", b.vix);

    let today = today()?;
    let mut veto = vec![];
    if today - last > 4 { veto.push("data is stale".to_string()); }
    if view == "UNCLEAR" { veto.push("trend signals conflict".into()); }
    if b.vix >= 20.0 { veto.push("VIX 20 or higher".into()); }
    if b.vix < 10.0 { veto.push("VIX below 10: premium too thin for the risk".into()); }
    if b.vix < rv { veto.push("realised vol exceeds VIX".into()); }
    if b.vix > bars[n - 2].vix * 1.15 { veto.push("VIX jumped over 15% in a day".into()); }
    if b.h - b.l > 2.0 * atr || (b.o - bars[n - 2].c).abs() > 1.5 * atr { veto.push("abnormal range or gap".into()); }
    if expiry < today { veto.push("expiry already past".into()); }
    for line in fs::read_to_string("data/events.csv").unwrap_or_default().lines() {
        let f = fields(line);
        if let Ok(d) = date(&f[0]) {
            if d > last && d <= expiry { veto.push(format!("event before expiry: {}", f[1..].join(" "))); }
        }
    }
    if !veto.is_empty() {
        println!(">>> NO TRADE. Stay in cash.");
        veto.iter().for_each(|v| println!("  - {v}"));
        return Ok(());
    }

    // strikes: beyond both the VIX expected move and the 10-day swing
    let em = b.c * b.vix / 100.0 * (dte as f64 / 365.0).sqrt();
    let lo = bars[n - 10..].iter().fold(f64::MAX, |a, x| a.min(x.l));
    let hi = bars[n - 10..].iter().fold(0.0_f64, |a, x| a.max(x.h));
    let k = if side { 1.25 } else { 1.1 };
    let sp = ((b.c - k * em).min(lo) / 50.0).floor() * 50.0;
    let sc = ((b.c + k * em).max(hi) / 50.0).ceil() * 50.0;
    // (action, type, strike)
    let mut legs: Vec<(&str, &str, f64)> = vec![];
    if side || bull { legs.extend([("SELL", "PE", sp), ("BUY ", "PE", sp - width)]); }
    if side || bear { legs.extend([("SELL", "CE", sc), ("BUY ", "CE", sc + width)]); }
    let name = if side { "SHORT IRON CONDOR" } else if bull { "BULL PUT SPREAD" } else { "BEAR CALL SPREAD" };
    println!(">>> CANDIDATE: {name}  (expected move +/-{em:.0})");
    println!("Place the BUY (hedge) legs first:");
    for (a, t, s) in legs.iter().filter(|l| l.0 == "BUY ").chain(legs.iter().filter(|l| l.0 == "SELL")) {
        println!("  {a} {s:.0} {t}");
    }

    // optional premiums: first line "asof,expiry", then "strike,ce,pe"
    let chain = fs::read_to_string("data/chain.csv").ok();
    let credit = chain.as_deref().and_then(|text| {
        let head = fields(text.lines().next()?);
        if date(head.first()?).ok()? != last || date(head.get(1)?).ok()? != expiry { return None; }
        legs.iter().try_fold(0.0_f64, |sum, (a, t, s)| {
            let row = text.lines().skip(1).map(fields).find(|f| f.len() >= 3 && num(&f[0]).ok() == Some(*s))?;
            let p = num(&row[if *t == "CE" { 1 } else { 2 }]).ok()?;
            Some(sum + if *a == "SELL" { p } else { -p })
        })
    });
    let budget = capital * risk / 100.0;
    let max_pts = width - credit.filter(|c| *c >= 0.0 && *c < width).unwrap_or(0.0);
    let lots = (budget / (max_pts * LOT)).floor();
    println!("\nRisk budget Rs {budget:.0} ({risk}% of Rs {capital:.0})");
    println!("Max loss per lot Rs {:.0} | lots: {lots:.0} | max loss Rs {:.0}", max_pts * LOT, lots * max_pts * LOT);
    match credit {
        None => println!("PREMIUMS NOT VERIFIED: fill data/chain.csv for these strikes and rerun before entry."),
        Some(c) if c < 0.10 * width || c >= width => println!(">>> SKIP: credit {c:.2} is below 10% of width, or the prices are wrong."),
        Some(c) => println!("Net credit {c:.2} pts (Rs {:.0}). Stop: cost to close {:.2}. Target: {:.2}.",
            c * LOT * lots, 2.0 * c, 0.5 * c),
    }
    if lots < 1.0 { println!(">>> SKIP: even one lot breaks your risk budget."); }
    println!("\nExit if spot touches a short strike, and close by the day before expiry.");
    println!("Heuristic rules, not backtested. Not financial advice.");
    Ok(())
}

fn run() -> Res<()> {
    let a: Vec<String> = env::args().skip(1).collect();
    if a.iter().any(|x| x == "--download") {
        let back = match a.iter().position(|x| x == "--days") {
            Some(i) => num(a.get(i + 1).ok_or("--days needs a value")?)? as i64,
            None => 250,
        };
        return download::download(back.min(1000));
    }
    match a.first().map(String::as_str) {
        Some("add") if a.len() == 7 => {
            let mut m = load()?;
            let bar = Bar { o: num(&a[2])?, h: num(&a[3])?, l: num(&a[4])?, c: num(&a[5])?, vix: num(&a[6])? };
            m.insert(date(&a[1])?, valid(bar)?);
            save(&m)?;
            println!("saved; {} days on file", m.len());
            Ok(())
        }
        Some("import") if a.len() == 3 => {
            let (nifty, vix, mut m) = (history(&a[1])?, history(&a[2])?, load()?);
            for (d, [o, h, l, c]) in nifty {
                if let Some(v) = vix.get(&d) {
                    match valid(Bar { o, h, l, c, vix: v[3] }) {
                        Ok(bar) => { m.insert(d, bar); }
                        Err(e) => eprintln!("{}: {e}", civil(d)),
                    }
                }
            }
            save(&m)?;
            println!("{} days on file", m.len());
            Ok(())
        }
        None | Some("scan") => scan(&a),
        Some(x) if x.starts_with("--") => scan(&a),
        _ => Err("usage:\n  --download [--days N]\n  scan [--capital N] [--risk PCT] [--width PTS] [--expiry DATE]\n  add DATE OPEN HIGH LOW CLOSE VIX\n  import NIFTY.csv VIX.csv".into()),
    }
}
fn main() {
    if let Err(e) = run() { eprintln!("error: {e}"); process::exit(1); }
}
