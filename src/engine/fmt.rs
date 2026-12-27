//! Tailles, nombres et dates, en français ou en anglais.
use super::{dit, english};
use chrono::{DateTime, Datelike, Days, Local};

pub fn size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    let (giga, mega, kilo) = if english() { ("GB", "MB", "KB") } else { ("Go", "Mo", "Ko") };
    if b >= 100.0 * K * K * K { format!("{:.0} {giga}", b / (K * K * K)) }
    else if b >= K * K * K { format!("{:.1} {giga}", b / (K * K * K)).replace('.', dit(",", ".")) }
    else if b >= K * K { format!("{:.0} {mega}", b / (K * K)) }
    else if bytes > 0 { format!("{} {kilo}", (bytes / 1024).max(1)) }
    else { format!("0 {giga}") }
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 { out.push(if english() { ',' } else { '\u{202f}' }) }
        out.push(c);
    }
    format!("{out} {}", if n == 1 || n == 0 && !english() { one } else { many })
}

pub fn when(t: DateTime<Local>) -> String {
    const MONTHS: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
    const ENGLISH: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (day, today) = (t.date_naive(), Local::now().date_naive());
    let name = if day == today { dit("Aujourd’hui", "Today").into() } else if Some(day) == today.checked_sub_days(Days::new(1)) { dit("Hier", "Yesterday").into() } else { format!("{} {}", day.day(), if english() { ENGLISH } else { MONTHS }[day.month0() as usize]) };
    format!("{name}, {}", t.format("%H:%M"))
}
