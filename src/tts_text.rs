//! Phần xử lý chữ của đọc to: chia khúc và đoán mã giọng (không phụ thuộc hệ điều hành).

use crate::translate::VI_CHARS;

fn is_term(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '。' | '！' | '？')
}

/// Tách thành các câu: "chuỗi không có dấu kết câu" + một dấu kết câu tuỳ chọn.
fn sentences(text: &[char]) -> Vec<Vec<char>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if is_term(text[i]) || text[i] == '\n' {
            i += 1; // không thể bắt đầu một câu bằng dấu kết câu/xuống dòng
            continue;
        }
        let start = i;
        while i < text.len() && !is_term(text[i]) && text[i] != '\n' {
            i += 1;
        }
        if i < text.len() && is_term(text[i]) {
            i += 1;
        }
        out.push(text[start..i].to_vec());
    }
    out
}

fn trim_chars(v: &[char]) -> String {
    v.iter().collect::<String>().trim().to_string()
}

/// Chia chữ thành các khúc <= `limit` ký tự để tải giọng đọc từng khúc.
pub fn chunks(text: &str, limit: usize) -> Vec<String> {
    let all: Vec<char> = text.chars().collect();
    let mut parts = sentences(&all);
    if parts.is_empty() {
        parts.push(all);
    }
    let mut result: Vec<String> = Vec::new();
    let mut cur: Vec<char> = Vec::new();
    for p in parts {
        if cur.len() + p.len() > limit {
            let t = trim_chars(&cur);
            if !t.is_empty() {
                result.push(t);
            }
            cur = p;
            while cur.len() > limit {
                // tìm chỗ ngắt hợp lý trong [0, limit-1], từ phải sang trái
                let mut cut: isize = -1;
                for i in (0..limit).rev() {
                    if matches!(cur[i], ',' | ';' | ':' | '，' | '、' | ' ') {
                        cut = i as isize;
                        break;
                    }
                }
                if cut < (limit / 3) as isize {
                    cut = limit as isize - 1; // không có chỗ ngắt hợp lý thì đành cắt cứng
                }
                let c = cut as usize;
                result.push(trim_chars(&cur[..=c]));
                cur = cur[c + 1..].to_vec();
            }
        } else {
            cur.extend(p);
        }
    }
    let t = trim_chars(&cur);
    if !t.is_empty() {
        result.push(t);
    }
    result
}

/// "auto"/rỗng không phải mã giọng hợp lệ: đoán theo bảng chữ; mã lạ thì lấy phần gốc.
pub fn normalize_lang(lang: &str, text: &str) -> String {
    let l = lang.trim();
    if l.is_empty() || l.eq_ignore_ascii_case("auto") {
        for ch in text.chars() {
            let c = ch as u32;
            if (0x3040..=0x30FF).contains(&c) { return "ja".into(); }
            if (0xAC00..=0xD7AF).contains(&c) { return "ko".into(); }
            if (0x4E00..=0x9FFF).contains(&c) { return "zh-CN".into(); }
            if (0x0E00..=0x0E7F).contains(&c) { return "th".into(); }
            if (0x0400..=0x04FF).contains(&c) { return "ru".into(); }
            if (0x0600..=0x06FF).contains(&c) { return "ar".into(); }
            if (0x0900..=0x097F).contains(&c) { return "hi".into(); }
        }
        // chữ Latin có dấu đặc trưng tiếng Việt
        if text.chars().any(|c| VI_CHARS.contains(c)) {
            return "vi".into();
        }
        return "en".into();
    }
    let lower = l.to_lowercase();
    match lower.as_str() {
        "zh-cn" => return "zh-CN".into(),
        "zh-tw" => return "zh-TW".into(),
        "iw" => return "he".into(),
        "jw" => return "jv".into(),
        _ => {}
    }
    if l.contains('-') && !lower.starts_with("zh") {
        l.split('-').next().unwrap_or(l).to_lowercase()
    } else {
        l.to_string()
    }
}

/// Có đúng là mp3 không (thẻ ID3 hoặc khung MPEG).
pub fn looks_like_mp3(d: &[u8]) -> bool {
    d.len() >= 3 && ((d[0] == 0x49 && d[1] == 0x44 && d[2] == 0x33) || (d[0] == 0xFF && (d[1] & 0xE0) == 0xE0))
}
