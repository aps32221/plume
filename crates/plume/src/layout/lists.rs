//! Counter styles.
use crate::css::props::{ListKw, ListType};

/// Text of a counter value, without the marker suffix.
pub fn counter_text(v: i32, ty: &ListType) -> String {
    let kw = match ty {
        ListType::Str(s) => return s.to_string(),
        ListType::Kw(k) => *k,
    };
    let alpha = |set: &str| -> Option<String> {
        if v < 1 {
            return None;
        }
        let set: Vec<char> = set.chars().collect();
        let n = set.len() as i32;
        let (mut v, mut out) = (v, vec![]);
        while v > 0 {
            v -= 1;
            out.push(set[(v % n) as usize]);
            v /= n;
        }
        Some(out.iter().rev().collect())
    };
    let additive = |max: i32, t: &[(i32, &str)]| -> Option<String> {
        if v < 1 || v > max {
            return None;
        }
        let (mut v, mut o) = (v, String::new());
        for (n, s) in t {
            while v >= *n {
                o.push_str(s);
                v -= n;
            }
        }
        Some(o)
    };
    const ROMAN: &[(i32, &str)] = &[
        (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i"),
    ];
    // Letters for 9..1, 90..10, 900..100 (then thousands).
    let letters = |s: &str, max: i32| -> Option<String> {
        if v < 1 || v > max {
            return None;
        }
        let c: Vec<char> = s.chars().collect();
        let mut o = String::new();
        for (k, p) in [(3, 1000), (2, 100), (1, 10), (0, 1)] {
            let d = v / p % 10;
            if d > 0 {
                o.push(*c.get(k * 9 + d as usize - 1)?);
            }
        }
        Some(o)
    };
    let r = match kw {
        ListKw::None => Some(String::new()),
        ListKw::Disc => Some("•".into()),
        ListKw::Circle => Some("◦".into()),
        ListKw::Square => Some("▪".into()),
        ListKw::DisclosureOpen => Some("▾".into()),
        ListKw::DisclosureClosed => Some("▸".into()),
        ListKw::Decimal => None,
        ListKw::DecimalZero => Some(if v < 0 { format!("-{:02}", -v) } else { format!("{v:02}") }),
        ListKw::LowerRoman => additive(3999, ROMAN),
        ListKw::UpperRoman => additive(3999, ROMAN).map(|s| s.to_uppercase()),
        ListKw::LowerAlpha => alpha("abcdefghijklmnopqrstuvwxyz"),
        ListKw::UpperAlpha => alpha("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        ListKw::LowerGreek => alpha("αβγδεζηθικλμνξοπρστυφχψω"),
        ListKw::Hiragana => alpha("あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわゐゑをん"),
        ListKw::Katakana => alpha("アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヰヱヲン"),
        ListKw::Armenian => letters("ԱԲԳԴԵԶԷԸԹԺԻԼԽԾԿՀՁՂՃՄՅՆՇՈՉՊՋՌՍՎՏՐՑՒՓՔ", 9999),
        ListKw::LowerArmenian => letters("աբգդեզէըթժիլխծկհձղճմյնշոչպջռսվտրցւփք", 9999),
        ListKw::Georgian => {
            if v >= 10000 && v < 20000 {
                let rest = counter_text(v - 10000, ty);
                return format!("ჵ{}", if v == 10000 { String::new() } else { rest });
            }
            letters("აბგდევზჱთიკლმნჲოპჟრსტჳფქღყშჩცძწჭხჴჯჰ", 9999)
        }
        ListKw::Hebrew => {
            let mut t: Vec<(i32, &str)> = vec![(400, "ת"), (300, "ש"), (200, "ר"), (100, "ק"), (90, "צ"), (80, "פ"), (70, "ע"), (60, "ס"), (50, "נ"), (40, "מ"), (30, "ל"), (20, "כ")];
            t.extend([(19, "יט"), (18, "יח"), (17, "יז"), (16, "טז"), (15, "טו"), (10, "י"), (9, "ט"), (8, "ח"), (7, "ז"), (6, "ו"), (5, "ה"), (4, "ד"), (3, "ג"), (2, "ב"), (1, "א")]);
            additive(999, &t)
        }
        ListKw::CjkDecimal => (v >= 0).then(|| v.to_string().chars().map(|c| "〇一二三四五六七八九".chars().nth(c as usize - 48).unwrap()).collect()),
        ListKw::CjkStem => (1..=10).contains(&v).then(|| "甲乙丙丁戊己庚辛壬癸".chars().nth(v as usize - 1).unwrap().to_string()),
        ListKw::CjkBranch => (1..=12).contains(&v).then(|| "子丑寅卯辰巳午未申酉戌亥".chars().nth(v as usize - 1).unwrap().to_string()),
        ListKw::CjkIdeographic | ListKw::SimpChinese => cjk(v, kw == ListKw::SimpChinese),
    };
    r.unwrap_or_else(|| match kw {
        ListKw::CjkStem | ListKw::CjkBranch => counter_text(v, &ListType::Kw(ListKw::CjkDecimal)),
        _ => v.to_string(),
    })
}

fn cjk(v: i32, simp: bool) -> Option<String> {
    if v.abs() > 9999 {
        return Some(counter_text(v, &ListType::Kw(ListKw::CjkDecimal)));
    }
    if v == 0 {
        return Some("零".into());
    }
    let d: Vec<char> = "零一二三四五六七八九".chars().collect();
    let u = ["", "十", "百", "千"];
    let mut o = String::from(if v < 0 { if simp { "负" } else { "負" } } else { "" });
    let v = v.abs();
    let mut zero = false;
    for k in (0..4).rev() {
        let n = v / 10i32.pow(k) % 10;
        if n == 0 {
            zero |= v >= 10i32.pow(k);
            continue;
        }
        if zero {
            o.push('零');
            zero = false;
        }
        if !(n == 1 && k == 1 && v < 20) {
            o.push(d[n as usize]);
        }
        o.push_str(u[k as usize]);
    }
    Some(o)
}

/// Suffix between a marker's text and the list item content.
pub fn suffix(ty: &ListType) -> &'static str {
    match ty {
        ListType::Str(_) => "",
        ListType::Kw(k) => match k {
            ListKw::Disc | ListKw::Circle | ListKw::Square | ListKw::DisclosureClosed | ListKw::DisclosureOpen => " ",
            ListKw::CjkDecimal | ListKw::CjkIdeographic | ListKw::SimpChinese | ListKw::CjkStem | ListKw::CjkBranch | ListKw::Hiragana
            | ListKw::Katakana => "、",
            _ => ". ",
        },
    }
}
