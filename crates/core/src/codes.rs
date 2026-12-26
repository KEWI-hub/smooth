//! Finds one-time codes in notification text. Runs on this PC only.

const HINTS: &[&str] = &[
    "code",
    "otp",
    "one-time",
    "one time",
    "passcode",
    "verification",
    "verify",
    "login",
    "log in",
    "sign in",
    "sign-in",
    "2fa",
    "kod",
    "kodu",
    "kodem",
    "hasło jednorazowe",
    "weryfik",
    "logowani",
    "autoryz",
    "uwierzyteln",
    "código",
    "codigo",
    "codice",
    "bestätigung",
    "bestatigung",
    // Not รหัส alone: that is also a postcode or the number of a product.
    "รหัสยืนยัน",
    "รหัสตรวจสอบ",
    "รหัสความปลอดภัย",
    "รหัสเข้าสู่ระบบ",
    "รหัสผ่านชั่วคราว",
    "รหัสผ่านครั้งเดียว",
    "รหัสผ่านแบบใช้ครั้งเดียว",
    "ยืนยันตัวตน",
];

fn plausible(tok: &str) -> bool {
    let n = tok.chars().count();
    let digits = tok.chars().filter(|c| c.is_ascii_digit()).count();
    if digits == n {
        return (4..=8).contains(&n) && !(n == 4 && (tok.starts_with("19") || tok.starts_with("20")));
    }
    // Mixed codes: 6-8 characters, upper case only, at least one digit.
    (6..=8).contains(&n) && digits >= 1 && tok.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub fn find(text: &str) -> Option<String> {
    let low = text.to_lowercase();
    if !HINTS.iter().any(|h| low.contains(h)) {
        return None;
    }
    // The first hint, the longest of those that start there. In characters, like the places of the codes.
    let (at, len) = HINTS.iter().filter_map(|h| Some((low.find(h)?, h.len()))).min_by_key(|&(at, len)| (at, std::cmp::Reverse(len))).unwrap_or((0, 0));
    let (from, to) = (low[..at].chars().count(), low[..at + len].chars().count());
    let far = |at: usize| if at >= to { at - to } else { from.saturating_sub(at) };
    let bytes: Vec<char> = text.chars().collect();
    let mut toks: Vec<(usize, String, bool)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            let s = i;
            while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let money = s > 0 && matches!(bytes[s - 1], '$' | '€' | '£' | '#' | '.' | ',' | ':' | '/' | '+' | '@')
                || i < bytes.len() && matches!(bytes[i], ':' | '/' | '%' | '@')
                || i + 1 < bytes.len() && matches!(bytes[i], '.' | ',') && bytes[i + 1].is_ascii_digit();
            let bad = money && !(s > 0 && bytes[s - 1] == ':' && (s < 2 || !bytes[s - 2].is_ascii_digit()));
            toks.push((s, bytes[s..i].iter().collect(), bad));
        } else {
            i += 1;
        }
    }
    // "482 913" and "482-913" are one code.
    let mut cands: Vec<(usize, String)> = Vec::new();
    for w in toks.windows(2) {
        let d3 = |t: &str| t.len() == 3 && t.bytes().all(|c| c.is_ascii_digit());
        if d3(&w[0].1) && d3(&w[1].1) && w[1].0 == w[0].0 + 4 && !w[0].2 && !w[1].2 {
            cands.push((w[0].0, format!("{}{}", w[0].1, w[1].1)));
        }
    }
    cands.extend(toks.iter().filter(|t| !t.2 && plausible(&t.1)).map(|t| (t.0, t.1.clone())));
    cands.into_iter().min_by_key(|(at, c)| (c.len() != 6, far(*at))).map(|c| c.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds() {
        assert_eq!(find("Your login code is 482913").as_deref(), Some("482913"));
        assert_eq!(find("482 913 to Twój kod weryfikacyjny").as_deref(), Some("482913"));
        assert_eq!(find("Verification code: 7KQ2XM").as_deref(), Some("7KQ2XM"));
        assert_eq!(find("Kod: 0042. Ważny 10 minut").as_deref(), Some("0042"));
        assert_eq!(find("G-123456 is your Google verification code").as_deref(), Some("123456"));
    }
    #[test]
    fn finds_thai() {
        for t in ["รหัสยืนยัน 482913", "482913 คือรหัสยืนยันของคุณ", "รหัสยืนยันของคุณคือ 482913 ใช้ได้ 5 นาที", "เลขอ้างอิงของรายการนี้คือ 771204 และรหัสยืนยัน 482913", "ธนาคารแจ้งรายการของคุณ รหัสยืนยัน 482913 อ้างอิง 771204"]
        {
            assert_eq!(find(t).as_deref(), Some("482913"), "{t}");
        }
        for t in ["รหัสไปรษณีย์ 10110", "รหัสสินค้า 482913", "ยอดโอน 482913 บาท"] {
            assert_eq!(find(t), None, "{t}");
        }
    }
    #[test]
    fn ignores() {
        for t in ["Meeting at 14:30 in room 204512", "Your code review is ready, 2026", "Kod rabatowy na zakupy za 199,99 zł", "Login from 192.168.1.10", "Order #123456 login to view"] {
            assert_eq!(find(t), None, "{t}");
        }
    }
}
