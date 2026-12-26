//! Fetches NSE "all indices close" files (Nifty 50 and India VIX in one file) with the system curl.
use crate::{civil, date, fields, num, today, valid, Bar, Res};
use std::{collections::BTreeMap, fs, path::Path, process::Command, thread, time::Duration};

const RAW: &str = "data/raw";
const BASE: &str = "https://nsearchives.nseindia.com/content/indices";

pub fn download(back: i64) -> Res<()> {
    fs::create_dir_all(RAW).map_err(|e| e.to_string())?;
    let (now, tmp) = (today()?, format!("{RAW}/.part"));
    let (mut saved, mut fails) = (0, 0);
    for day in now - back..=now {
        let iso = civil(day);
        let name = format!("ind_close_all_{}{}{}.csv", &iso[8..], &iso[5..7], &iso[..4]);
        let path = format!("{RAW}/{name}");
        if Path::new(&path).exists() { continue; }
        let out = Command::new("curl")
            .args(["-sS", "-L", "--compressed", "--max-time", "30", "-A", "Mozilla/5.0 (X11; Linux x86_64)"])
            .args(["-e", "https://www.nseindia.com/", "-o", &tmp, "-w", "%{http_code}"])
            .arg(format!("{BASE}/{name}"))
            .output().map_err(|e| format!("cannot run curl (install it): {e}"))?;
        let code = String::from_utf8_lossy(&out.stdout).to_string();
        let body = fs::read_to_string(&tmp).unwrap_or_default();
        if out.status.success() && code == "200" && body.starts_with("Index Name") {
            fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
            println!("downloaded {iso}");
            saved += 1;
            fails = 0;
        } else if out.status.success() && code == "404" {
            // holiday: remember old ones so they are not requested again
            if now - day > 7 { fs::write(&path, "").map_err(|e| e.to_string())?; }
            fails = 0;
        } else {
            eprintln!("{iso}: failed (HTTP {code}) {}", String::from_utf8_lossy(&out.stderr).trim());
            fails += 1;
            if fails == 5 { return Err("5 failures in a row; NSE may be blocking or you are offline".into()); }
        }
        thread::sleep(Duration::from_millis(500));
    }
    let _ = fs::remove_file(&tmp);
    println!("{saved} new file(s). Now run without --download to scan.");
    Ok(())
}

/// Adds every downloaded file to the history map.
pub fn merge(m: &mut BTreeMap<i64, Bar>) -> Res<()> {
    let Ok(dir) = fs::read_dir(RAW) else { return Ok(()) };
    for entry in dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|x| x.to_str()) != Some("csv") { continue; }
        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if text.is_empty() { continue; }
        let mut lines = text.lines();
        let head = fields(lines.next().unwrap_or(""));
        let col = |n: &str| head.iter().position(|h| h.eq_ignore_ascii_case(n))
            .ok_or(format!("{}: no '{n}' column", path.display()));
        let (name, day) = (col("Index Name")?, col("Index Date")?);
        let ohlc = [col("Open Index Value")?, col("High Index Value")?, col("Low Index Value")?, col("Closing Index Value")?];
        let rows: Vec<Vec<String>> = lines.map(fields).collect();
        let row = |want: &str| rows.iter()
            .find(|r| r.get(name).is_some_and(|s| s.eq_ignore_ascii_case(want)));
        let parsed = (|| -> Res<(i64, Bar)> {
            let n = row("Nifty 50").ok_or("no Nifty 50 row")?;
            let v = row("India VIX").ok_or("no India VIX row")?;
            let get = |r: &Vec<String>, i: usize| num(r.get(i).map(String::as_str).unwrap_or(""));
            let bar = Bar { o: get(n, ohlc[0])?, h: get(n, ohlc[1])?, l: get(n, ohlc[2])?,
                            c: get(n, ohlc[3])?, vix: get(v, ohlc[3])? };
            Ok((date(n.get(day).map(String::as_str).unwrap_or(""))?, valid(bar)?))
        })();
        match parsed {
            Ok((d, bar)) => { m.insert(d, bar); }
            Err(e) => eprintln!("skipped {}: {e}", path.display()),
        }
    }
    Ok(())
}
