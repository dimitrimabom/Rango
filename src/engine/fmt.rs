//! Tailles, nombres et dates en français.
use chrono::{DateTime, Datelike, Days, Local};

pub fn size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b >= 100.0 * K * K * K { format!("{:.0} Go", b / (K * K * K)) }
    else if b >= K * K * K { format!("{:.1} Go", b / (K * K * K)).replace('.', ",") }
    else if b >= K * K { format!("{:.0} Mo", b / (K * K)) }
    else if bytes > 0 { format!("{} Ko", (bytes / 1024).max(1)) }
    else { "0 Go".into() }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 { out.push('\u{202f}') }
        out.push(c);
    }
    format!("{out} {}", if n < 2 { one } else { many })
}

pub fn when(t: DateTime<Local>) -> String {
    const MONTHS: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
    let (day, today) = (t.date_naive(), Local::now().date_naive());
    let name = if day == today { "Aujourd’hui".into() } else if Some(day) == today.checked_sub_days(Days::new(1)) { "Hier".into() } else { format!("{} {}", day.day(), MONTHS[day.month0() as usize]) };
    format!("{name}, {}", t.format("%H:%M"))
}
