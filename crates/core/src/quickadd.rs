//! "Dentist tomorrow 3pm" / "Dentysta jutro 15:30" / "หมอฟันพรุ่งนี้ 15:30" → a title, a day and maybe a time.
use crate::date::Date;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub day: Date,
    /// Minutes after midnight. `None` means a thing to do, not an appointment.
    pub minutes: Option<i64>,
}

const DAYS: [&[&str]; 7] = [
    &["monday", "mon", "poniedziałek", "poniedzialek", "pon"],
    &["tuesday", "tue", "wtorek", "wt"],
    &["wednesday", "wed", "środa", "środę", "sroda", "srode", "śr"],
    &["thursday", "thu", "czwartek", "czw"],
    &["friday", "fri", "piątek", "piatek", "pt"],
    &["saturday", "sat", "sobota", "sobotę", "sobote", "sob"],
    &["sunday", "sun", "niedziela", "niedzielę", "niedziele", "nd"],
];

const THAI: [&[&str]; 7] = [&["จันทร์"], &["อังคาร"], &["พุธ"], &["พฤหัสบดี", "พฤหัส"], &["ศุกร์"], &["เสาร์"], &["อาทิตย์"]];

/// The next such day, never today.
fn coming(wd: usize, today: Date) -> Date {
    let ahead = (wd as i64 - today.weekday() as i64).rem_euclid(7);
    today.add(if ahead == 0 { 7 } else { ahead })
}
/// A day in Thai, and what is written around it: there are no spaces between words.
fn thai_day(tok: &str, today: Date) -> Option<(Date, &str, &str)> {
    let mut known: Vec<(String, Date)> =
        [("วันนี้", 0), ("วันพรุ่งนี้", 1), ("พรุ่งนี้", 1), ("วันมะรืนนี้", 2), ("วันมะรืน", 2), ("มะรืนนี้", 2), ("มะรืน", 2)].into_iter().map(|(w, n)| (w.to_string(), today.add(n))).collect();
    for (wd, names) in THAI.iter().enumerate() {
        let (soon, next) = (coming(wd, today), today.week_start(true).add(7 + wd as i64));
        for n in *names {
            known.extend([(format!("วัน{n}หน้า"), next), (format!("วัน{n}นี้"), soon), (format!("วัน{n}"), soon)]);
            // Without วัน in front it has to stand alone, and อาทิตย์ would be a week.
            if wd != 6 {
                if let Some((_, d)) = [(format!("{n}หน้า"), next), (format!("{n}นี้"), soon), (n.to_string(), soon)].into_iter().find(|(w, _)| w == tok) {
                    return Some((d, "", ""));
                }
            }
        }
    }
    known.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
    let (d, before, after) = known.into_iter().find_map(|(w, d)| tok.split_once(w.as_str()).map(|(a, b)| (d, a, b)))?;
    // Every Monday, Monday to Friday, and the weekend are not one day.
    (!before.ends_with("ทุก") && !after.starts_with(['-', '–']) && !after.starts_with("ถึง") && !after.starts_with("อาทิตย์")).then_some((d, before, after))
}

fn time(tok: &str) -> Option<i64> {
    let t = tok.to_lowercase();
    // 15:30 น.
    let t = t.strip_suffix("น.").or(t.strip_suffix('น')).map_or(t.clone(), String::from);
    let (body, pm) = if let Some(b) = t.strip_suffix("pm") {
        (b.to_string(), Some(true))
    } else if let Some(b) = t.strip_suffix("am") {
        (b.to_string(), Some(false))
    } else {
        (t, None)
    };
    let (h, m) = match body.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 => (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?),
        Some(_) => return None,
        None if pm.is_some() => (body.parse().ok()?, 0),
        None => return None,
    };
    let h = match pm {
        Some(p) if (1..=12).contains(&h) => h % 12 + if p { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some(h * 60 + m)
}

pub fn parse(text: &str, today: Date) -> Option<Entry> {
    let mut day = today;
    let mut minutes = None;
    let mut words: Vec<&str> = Vec::new();
    let toks: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let raw = toks[i];
        let low = raw.trim_matches([',', ';']).to_lowercase();
        i += 1;
        if minutes.is_none() {
            // "3 pm"
            if let Some(next) = toks.get(i).map(|t| t.to_lowercase()).filter(|t| t == "pm" || t == "am") {
                if let Some(m) = time(&format!("{low}{next}")) {
                    minutes = Some(m);
                    i += 1;
                    drop_joiner(&mut words);
                    continue;
                }
            }
            if let Some(m) = time(&low) {
                minutes = Some(m);
                drop_joiner(&mut words);
                i += toks.get(i).is_some_and(|t| matches!(*t, "น." | "น")) as usize;
                continue;
            }
        }
        if day == today {
            let hit = match low.as_str() {
                "today" | "dzisiaj" | "dziś" | "dzis" => Some(today),
                "tomorrow" | "jutro" => Some(today.add(1)),
                "pojutrze" => Some(today.add(2)),
                _ => DAYS.iter().position(|n| n.contains(&low.as_str())).map(|wd| coming(wd, today)),
            };
            if let Some(d) = hit {
                day = d;
                drop_joiner(&mut words);
                continue;
            }
            if let Some((d, before, after)) = thai_day(raw.trim_matches([',', ';']), today) {
                day = d;
                words.extend(Some(before).filter(|w| !w.is_empty()));
                drop_joiner(&mut words);
                words.extend(Some(after).filter(|w| !w.is_empty()));
                continue;
            }
        }
        words.push(raw);
    }
    let title = words.join(" ").trim_matches([',', ' ']).to_string();
    (!title.is_empty()).then_some(Entry { title, day, minutes })
}

fn drop_joiner(words: &mut Vec<&str>) {
    if words.last().is_some_and(|w| ["at", "on", "o", "w", "we", "na", "@", "ตอน", "เวลา", "ใน"].contains(&w.to_lowercase().as_str())) {
        words.pop();
    }
}

/// `25`, `10m`, `1h 30m`, `90s`, `1:30` → seconds.
pub fn duration(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    if let Ok(m) = t.parse::<i64>() {
        return (1..=1440).contains(&m).then(|| m * 60);
    }
    if let Some((m, s)) = t.split_once(':') {
        let v = m.trim().parse::<i64>().ok()?.checked_mul(60)?.checked_add(s.trim().parse().ok()?)?;
        return (v > 0 && v <= DAY_MAX).then_some(v);
    }
    let (mut total, mut num) = (0i64, String::new());
    let mut unit = String::new();
    let mut flush = |num: &mut String, unit: &mut String| -> Option<()> {
        if num.is_empty() && unit.is_empty() {
            return Some(());
        }
        let k = match unit.as_str() {
            "h" | "hr" | "hour" | "hours" | "godz" | "g" => 3600,
            "m" | "min" | "mins" | "minutes" | "minut" => 60,
            "s" | "sec" | "secs" | "sek" => 1,
            _ => return None,
        };
        let secs = (num.replace(',', ".").parse::<f64>().ok()? * k as f64).round();
        if !(0.0..=DAY_MAX as f64).contains(&secs) {
            return None;
        }
        total = total.checked_add(secs as i64)?;
        num.clear();
        unit.clear();
        Some(())
    };
    for c in t.chars() {
        if c.is_ascii_digit() {
            if !unit.is_empty() {
                flush(&mut num, &mut unit)?;
            }
            num.push(c);
        } else if matches!(c, '.' | ',') && !num.is_empty() && unit.is_empty() {
            // "1.5h", or "2,5 min" the way it is written in Polish.
            num.push(c);
        } else if c.is_alphabetic() {
            unit.push(c);
        }
    }
    flush(&mut num, &mut unit)?;
    (total > 0 && total <= DAY_MAX).then_some(total)
}
const DAY_MAX: i64 = 86_400;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn understands() {
        let t = Date::new(2026, 12, 24); // Thursday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day, e.minutes));
        assert_eq!(p("Dentist 3pm"), Some(("Dentist".into(), t, Some(900))));
        assert_eq!(p("Dentist at 3 pm tomorrow"), Some(("Dentist".into(), t.add(1), Some(900))));
        assert_eq!(p("Dentysta jutro o 15:30"), Some(("Dentysta".into(), t.add(1), Some(930))));
        assert_eq!(p("Call Sam on Friday"), Some(("Call Sam".into(), t.add(1), None)));
        assert_eq!(p("Obiad w czwartek 12.00"), Some(("Obiad".into(), t.add(7), Some(720))));
        assert_eq!(p("Buy 2 tickets"), Some(("Buy 2 tickets".into(), t, None)));
        assert_eq!(p("15:00"), None);
        assert_eq!(p("  "), None);
    }
    #[test]
    fn understands_thai() {
        let t = Date::new(2026, 12, 26); // Saturday
        let p = |s: &str| parse(s, t).map(|e| (e.title, e.day.key(), e.minutes));
        for (s, title, day, minutes) in [
            ("หมอฟัน พรุ่งนี้ 15:30", "หมอฟัน", "2026-12-27", Some(930)),
            ("หมอฟันพรุ่งนี้ 15:30 น.", "หมอฟัน", "2026-12-27", Some(930)),
            ("พรุ่งนี้ประชุมทีม เวลา 14.00น.", "ประชุมทีม", "2026-12-27", Some(840)),
            ("ส่งงานมะรืนนี้", "ส่งงาน", "2026-12-28", None),
            ("ประชุมวันศุกร์ 9:00", "ประชุม", "2027-01-01", Some(540)),
            ("นัด พฤหัส 9:00", "นัด", "2026-12-31", Some(540)),
            ("นัดวันพฤหัสบดี", "นัด", "2026-12-31", None),
            ("กินข้าววันเสาร์หน้า", "กินข้าว", "2027-01-02", None),
            ("ซื้อนมวันนี้", "ซื้อนม", "2026-12-26", None),
            // Not one day.
            ("ออกกำลังทุกวันจันทร์", "ออกกำลังทุกวันจันทร์", "2026-12-26", None),
            ("เที่ยววันเสาร์อาทิตย์", "เที่ยววันเสาร์อาทิตย์", "2026-12-26", None),
            ("อีก 2 อาทิตย์", "อีก 2 อาทิตย์", "2026-12-26", None),
            ("ซื้อของวันเกิด", "ซื้อของวันเกิด", "2026-12-26", None),
        ] {
            assert_eq!(p(s), Some((title.to_string(), day.to_string(), minutes)), "{s}");
        }
        assert_eq!(p("พรุ่งนี้"), None);
    }
    #[test]
    fn durations() {
        for (s, v) in [
            ("25", 1500),
            ("10m", 600),
            ("1h 30m", 5400),
            ("1h30", 0),
            ("90s", 90),
            ("1:30", 90),
            ("5 min", 300),
            ("0", 0),
            ("abc", 0),
            ("99999999999999999999h", 0),
            ("1.5h", 5400),
            ("2,5 min", 150),
            ("0.5 h 10m", 2400),
            ("1..5h", 0),
            ("1.5", 0),
        ] {
            assert_eq!(duration(s).unwrap_or(0), v, "{s}");
        }
    }
}
