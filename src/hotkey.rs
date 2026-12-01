//! Phím tắt dạng chuỗi "<ctrl>+<alt>+t" (cùng định dạng bản cũ) <-> mã Win32.

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;
pub const MOD_NOREPEAT: u32 = 0x4000;
pub const FORCE_QUIT: &str = "<ctrl>+<alt>+<shift>+q";

fn named(p: &str) -> Option<u32> {
    Some(match p {
        "<space>" => 0x20, "<enter>" => 0x0D, "<tab>" => 0x09,
        "<left>" => 0x25, "<up>" => 0x26, "<right>" => 0x27, "<down>" => 0x28,
        "<home>" => 0x24, "<end>" => 0x23, "<page_up>" => 0x21, "<page_down>" => 0x22,
        "<insert>" => 0x2D,
        _ => return None,
    })
}

/// Phân tích chuỗi phím tắt thành (mod, vk). None nếu sai hoặc thiếu phím chính.
pub fn try_parse(spec: &str) -> Option<(u32, u32)> {
    if spec.trim().is_empty() {
        return None;
    }
    let (mut mods, mut vk) = (0u32, 0u32);
    for raw in spec.split('+') {
        let p = raw.trim().to_lowercase();
        if p.is_empty() {
            return None;
        }
        match p.as_str() {
            "<ctrl>" => { mods |= MOD_CONTROL; continue; }
            "<alt>" => { mods |= MOD_ALT; continue; }
            "<shift>" => { mods |= MOD_SHIFT; continue; }
            "<cmd>" => { mods |= MOD_WIN; continue; }
            _ => {}
        }
        if vk != 0 {
            return None; // chỉ cho một phím chính
        }
        let cs: Vec<char> = p.chars().collect();
        if cs.len() == 1 && (cs[0].is_ascii_lowercase() || cs[0].is_ascii_digit()) {
            vk = cs[0].to_ascii_uppercase() as u32;
        } else if p.len() >= 4 && p.starts_with("<f") && p.ends_with('>') {
            match p[2..p.len() - 1].parse::<u32>() {
                Ok(n) if (1..=12).contains(&n) => vk = 0x70 + n - 1,
                _ => return None,
            }
        } else {
            let v = named(&p)?;
            vk = v;
        }
    }
    if vk != 0 { Some((mods, vk)) } else { None }
}

/// Dạng đẹp để hiện cho người dùng: "Ctrl  +  Alt  +  T".
pub fn pretty(spec: &str) -> String {
    spec.split('+')
        .map(|raw| {
            let p = raw.trim();
            match p.to_lowercase().as_str() {
                "<ctrl>" => "Ctrl".to_string(),
                "<alt>" => "Alt".to_string(),
                "<shift>" => "Shift".to_string(),
                "<cmd>" => "Win".to_string(),
                _ => p.trim_matches(|c| c == '<' || c == '>').to_uppercase(),
            }
        })
        .collect::<Vec<_>>()
        .join("  +  ")
}

/// Ngược lại: dựng chuỗi phím tắt từ (mod, vk) khi người dùng bấm phím mới trong Cài đặt.
pub fn format(mods: u32, vk: u32) -> Option<String> {
    let key = if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        (vk as u8 as char).to_ascii_lowercase().to_string()
    } else if (0x70..=0x7B).contains(&vk) {
        format!("<f{}>", vk - 0x70 + 1)
    } else {
        let name = match vk {
            0x20 => "<space>", 0x0D => "<enter>", 0x09 => "<tab>",
            0x25 => "<left>", 0x26 => "<up>", 0x27 => "<right>", 0x28 => "<down>",
            0x24 => "<home>", 0x23 => "<end>", 0x21 => "<page_up>", 0x22 => "<page_down>",
            0x2D => "<insert>",
            _ => return None,
        };
        name.to_string()
    };
    let mut parts = Vec::new();
    if mods & MOD_CONTROL != 0 { parts.push("<ctrl>".to_string()); }
    if mods & MOD_ALT != 0 { parts.push("<alt>".to_string()); }
    if mods & MOD_SHIFT != 0 { parts.push("<shift>".to_string()); }
    if mods & MOD_WIN != 0 { parts.push("<cmd>".to_string()); }
    parts.push(key);
    Some(parts.join("+"))
}
