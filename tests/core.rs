//! Bộ kiểm thử phần lõi, chuyển từ tests/Core.Tests (C#). Chạy: `cargo test`.
//! Các kiểm tra dùng mạng giả nằm chung một hàm test vì chúng dùng chung bộ nhớ đệm/mạng toàn cục.

use serde_json::json;
use sngtrans::click::{ClickDetector, Gesture};
use sngtrans::settings::{Settings, SettingsData, VocabItem, DEFAULT_CARD_THEME, DEFAULT_HOTKEY, DEFAULT_TOGGLE_HOTKEY};
use sngtrans::translate::{self, TrError};
use sngtrans::{hotkey, langs, tts_text, update};
use std::sync::{Arc, Mutex};

// ---------- Langs
#[test]
fn langs_basic() {
    assert_eq!(langs::name("zh-TW"), "中文 (繁體)", "zh-TW không bị nhận nhầm là giản thể");
    assert_eq!(langs::name("zh"), "中文 (简体)", "zh -> giản thể");
    assert_eq!(langs::name("xx"), "XX", "mã lạ");
    assert!(langs::same("zh-CN", "zh-TW"));
    assert_eq!(langs::plain("Tiếng Việt Đức"), "tieng viet duc", "bỏ dấu");
    assert_eq!(langs::plain("Nguyễn Ánh Đạo ƠƯ"), "nguyen anh dao ou", "tiếng Việt hoa/thường, ơ ư đ");
    assert_eq!(langs::plain("Café Ñandú Łódź Çava"), "cafe nandu lodz cava", "Latin có dấu");
    assert_eq!(langs::plain("e\u{301}a\u{323}"), "ea", "dấu rời (dạng phân rã) cũng được bỏ");
    assert_eq!(langs::plain("日本語 한국어"), "日本語 한국어", "chữ không phải Latin giữ nguyên");
    assert_eq!(langs::plain(""), "");
    // mọi chữ Việt có dấu đều về chữ gốc ASCII
    for c in "ăâđêôơưàáãạảấầẩẫậắằẳẵặèéẹẻẽếềểễệìíĩỉịòóõọỏốồổỗộớờởỡợùúũụủứừửữựỳýỵỷỹ".chars() {
        assert!(langs::plain(&c.to_string()).chars().all(|r| r.is_ascii_lowercase()), "{} chưa bỏ dấu", c);
    }
}

#[test]
fn langs_extended() {
    // mã không trùng nhau, tên không rỗng
    let mut seen = std::collections::HashSet::new();
    for (code, name) in langs::ALL {
        assert!(seen.insert(*code), "mã {} bị trùng", code);
        assert!(!name.is_empty(), "{} chưa có tên", code);
    }
    assert!(langs::ALL.len() >= 70, "danh sách ngôn ngữ đã mở rộng");
    // mọi ngôn ngữ thêm sau "he" đều tìm được bằng từ khoá tiếng Việt không dấu
    let from = langs::ALL.iter().position(|(c, _)| *c == "he").unwrap() + 1;
    for (code, _) in &langs::ALL[from..] {
        assert!(!langs::aliases(code).is_empty(), "{} chưa có từ khoá tìm kiếm", code);
        assert_eq!(langs::aliases(code), langs::aliases(code).to_lowercase(), "{}: từ khoá phải viết thường", code);
        assert!(langs::aliases(code).chars().all(|c| c.is_ascii()), "{}: từ khoá phải không dấu", code);
    }
    assert_eq!(langs::name("ro"), "Română");
    assert_eq!(langs::name("fa"), "فارسی");
    assert_eq!(langs::name("iw"), "עברית", "mã cũ của Hebrew");
    assert_eq!(langs::name("nb"), "Norsk", "Norwegian Bokmål -> no");
    assert!(langs::same("iw", "he"));
    assert!(langs::same("nb", "no"));
    assert!(langs::aliases("hu").contains("hungary"));
}

// ---------- HotkeySpec
#[test]
fn hotkey_spec() {
    let (m, vk) = hotkey::try_parse("<ctrl>+<alt>+t").unwrap();
    assert!(m == (hotkey::MOD_CONTROL | hotkey::MOD_ALT) && vk == 'T' as u32);
    let (m, vk) = hotkey::try_parse("<ctrl>+<alt>+<shift>+q").unwrap();
    assert!(m == 7 && vk == 'Q' as u32);
    assert_eq!(hotkey::try_parse("<ctrl>+<f5>").unwrap().1, 0x74);
    assert_eq!(hotkey::try_parse("<alt>+<page_up>").unwrap().1, 0x21);
    assert!(hotkey::try_parse("<ctrl>+<alt>").is_none(), "thiếu phím chính");
    assert!(hotkey::try_parse("<ctrl>+ab").is_none(), "phím lạ");
    assert!(hotkey::try_parse("").is_none(), "rỗng");
    assert_eq!(hotkey::pretty("<ctrl>+<alt>+t"), "Ctrl  +  Alt  +  T");
    // khứ hồi: format -> try_parse
    let spec = hotkey::format(hotkey::MOD_CONTROL | hotkey::MOD_ALT, 0x74).unwrap();
    assert_eq!(spec, "<ctrl>+<alt>+<f5>");
    assert_eq!(hotkey::try_parse(&spec), Some((3, 0x74)));
}

// ---------- ClickDetector
#[test]
fn click_detector() {
    let mut d = ClickDetector::default();
    d.press(100.0, 100.0, 0.0);
    assert_eq!(d.release(160.0, 100.0, 0.2), Some(Gesture::Drag), "kéo");
    d.press(10.0, 10.0, 1.0);
    assert_eq!(d.release(10.0, 10.0, 1.05), None, "nhấp đơn");
    d.press(10.0, 10.0, 1.2);
    assert_eq!(d.release(11.0, 10.0, 1.25), Some(Gesture::Multi), "nhấp đúp");
    d.press(10.0, 10.0, 1.4);
    assert_eq!(d.release(10.0, 10.0, 1.45), Some(Gesture::Multi), "nhấp ba");
    d.press(10.0, 10.0, 3.0);
    assert_eq!(d.release(10.0, 10.0, 3.05), None, "quá lâu thì tính lại từ đầu");
    d.press(10.0, 10.0, 3.2);
    assert_eq!(d.release(40.0, 10.0, 3.25), Some(Gesture::Drag), "xa nhau thì là kéo");
}

// ---------- ParseResponse / ParseLite
#[test]
fn parse_response_and_lite() {
    let v: serde_json::Value = serde_json::from_str(
        r#"[[["Xin chào","Hello",null,null,10],["!", "!",null,null,10]],
     [["interjection",["xin chào","chào","này","ê","a","b"],[["xin chào",["hello"],null,0.5]],"hello",1]],
     "en",null,null,null,null,[],null,null,null,
     [["interjection",[[["hi","greeting","hallo"],""]],"hello"]],
     null,
     [[["<b>Hello</b> world","x"],["Say <b>hello</b>","y"],["third","z"]]]]"#,
    )
    .unwrap();
    let r = translate::parse_response(&v, "auto");
    assert_eq!(r.translation, "Xin chào!", "ghép bản dịch");
    assert_eq!(r.detected, "en");
    assert_eq!(r.meanings.len(), 1);
    assert_eq!(r.meanings[0].pos, "interjection");
    assert_eq!(r.meanings[0].words.len(), 5, "tối đa 5 nghĩa");
    assert_eq!(r.synonyms.join("|"), "hi|greeting|hallo", "đồng nghĩa");
    assert_eq!(r.examples.len(), 2, "tối đa 2 ví dụ");
    assert_eq!(r.examples[0], "Hello world", "bỏ thẻ HTML ở ví dụ");

    let v2: serde_json::Value = serde_json::from_str(r#"[[["Xin chào","Hello"]],null,"en"]"#).unwrap();
    let r2 = translate::parse_response(&v2, "auto");
    assert_eq!(r2.translation, "Xin chào", "dạng ngắn");
    assert!(r2.meanings.is_empty() && r2.synonyms.is_empty() && r2.examples.is_empty());

    let l1 = json!({"sentences":[{"trans":"Xin "},{"trans":"chào"}],"src":"en"});
    let rl1 = translate::parse_lite(&l1, "auto").unwrap();
    assert_eq!(rl1.translation, "Xin chào", "lite dạng object");
    assert_eq!(rl1.detected, "en", "lite src");
    assert_eq!(translate::parse_lite(&json!([["Bonjour", "en"]]), "auto").unwrap().translation, "Bonjour");
    assert_eq!(translate::parse_lite(&json!(["Hola"]), "auto").unwrap().translation, "Hola");
    assert!(translate::parse_lite(&json!({}), "auto").is_err(), "lite rỗng phải báo lỗi");
}

// ---------- GuessNative
#[test]
fn guess_native() {
    assert_eq!(translate::guess_native("Xin chào các bạn", "vi"), Some(true), "có dấu Việt");
    assert_eq!(translate::guess_native("This is a rather long english sentence indeed", "vi"), Some(false));
    assert_eq!(translate::guess_native("hello", "vi"), None, "ngắn không chắc");
    assert_eq!(translate::guess_native("Xin chào", "en"), None, "native không phải vi");
}

// ---------- Split
#[test]
fn split_basic() {
    let long_text = "Đây là một câu khá dài để thử chia nhỏ. ".repeat(40);
    let parts = translate::split(&long_text);
    assert!(parts.len() > 1, "chia thành nhiều khúc");
    assert!(parts.iter().all(|p| p.chars().count() <= 450), "mỗi khúc <= 450");
    assert_eq!(parts.concat(), long_text, "ghép lại đúng nguyên văn");
    let no_dot = "a".repeat(1000);
    assert_eq!(translate::split(&no_dot).concat(), no_dot, "câu không dấu chấm vẫn đủ chữ");
}

fn han(c: char) -> bool { ('\u{4E00}'..='\u{9FFF}').contains(&c) }
fn hangul(c: char) -> bool { ('\u{AC00}'..='\u{D7AF}').contains(&c) }
fn latin(c: char) -> bool { c.is_alphabetic() && (c as u32) < 0x250 }
fn kinds(s: &str) -> i32 {
    s.chars().any(han) as i32 + s.chars().any(hangul) as i32 + s.chars().any(latin) as i32
}

#[test]
fn split_by_script() {
    let mixed = "1. When the sun goes down, the city changes.\n2. 当太阳落山时，城市变了。灯光照亮了街道。\n3. 해가 지면 도시가 변합니다.\n4. Khi mặt trời lặn, thành phố khác hẳn.";
    let parts = translate::split(mixed);
    assert_eq!(parts.concat(), mixed, "lẫn nhiều chữ: ghép lại đúng nguyên văn");
    assert!(parts.iter().all(|p| kinds(p) <= 1), "mỗi khúc chỉ một hệ chữ: {:?}", parts);
    assert!(parts.len() >= 4, "Anh, Trung, Hàn, Việt tách riêng");
    assert!(parts.iter().any(|p| p.starts_with("\n2.") || p.starts_with("2.")), "số thứ tự đi theo câu của nó");

    let one_line = "Hello world. 你好，世界。 안녕하세요.";
    assert!(translate::split(one_line).iter().all(|p| kinds(p) <= 1), "một dòng lẫn chữ vẫn tách");

    let cjk_long = "这是很长的一句话没有句号".repeat(80);
    let cp = translate::split(&cjk_long);
    assert!(cp.iter().all(|p| p.chars().count() <= 450), "Trung dài không dấu chấm: khúc <= 450");
    assert_eq!(cp.concat(), cjk_long, "Trung dài: đủ chữ");
}

// ---------- Prepare
#[test]
fn prepare_joins_lines() {
    let p = translate::prepare;
    assert_eq!(p("작은 식당들은 맛있는 음식을 즐기며\n즐겁게 대화하는 사람들로 가득합니다."),
        "작은 식당들은 맛있는 음식을 즐기며 즐겁게 대화하는 사람들로 가득합니다.", "Hàn: nối dòng bằng dấu cách");
    assert_eq!(p("수많은 불빛이 거리를 밝히고,자동차와 오토바이가"),
        "수많은 불빛이 거리를 밝히고, 자동차와 오토바이가", "Hàn: thiếu dấu cách sau dấu phẩy");
    assert_eq!(p("今天天气\n很好。"), "今天天气很好。", "Trung: nối dòng không dấu cách");
    assert_eq!(p("This is a long sen-\ntence that wraps\r\nacross lines."),
        "This is a long sentence that wraps across lines.", "Anh: nối gạch cuối dòng và dòng ngắt");
    assert_eq!(p("Đoạn một dòng một\ndòng hai\n\nĐoạn hai"), "Đoạn một dòng một dòng hai\n\nĐoạn hai", "giữ ranh giới đoạn");
    assert_eq!(p("Mua:\n- táo\n- cam"), "Mua:\n- táo\n- cam", "giữ danh sách");
    assert_eq!(p("pi = 3.14,abc"), "pi = 3.14,abc", "không sửa dấu câu ngoài chữ Hàn");
    assert_eq!(p("  \n "), "", "toàn khoảng trắng");
    // thêm: danh sách đánh số và chữ vô hình
    assert_eq!(p("Việc cần làm:\n1. một\n2) hai\n(a) ba"), "Việc cần làm:\n1. một\n2) hai\n(a) ba");
    assert_eq!(p("a\u{200b}b\u{ad}c"), "abc", "bỏ ký tự vô hình");
}

// ---------- escape: bản không cấp phát theo từng byte phải cho đúng kết quả của bản cũ
#[test]
fn escape_matches_reference() {
    fn reference(sv: &str) -> String {
        let mut out = String::new();
        for b in sv.bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{:02X}", b));
            }
        }
        out
    }
    let samples = [
        "", "hello world", "Xin chào các bạn!", "当太阳落山时，城市变了。", "해가 지면 도시가 변합니다.",
        "a&b=c?d#e+f/g%h", "-._~", "😀 emoji\n\ttab", "ÀÁẠ ƠƯ ễ", "\u{0}\u{7f}",
    ];
    for s in samples {
        assert_eq!(translate::escape(s), reference(s), "{:?}", s);
        assert_eq!(unescape(&translate::escape(s)), s, "khứ hồi {:?}", s);
    }
    // quét thưa toàn bộ không gian Unicode
    for cp in (0u32..=0x10FFFF).step_by(61) {
        if let Some(c) = char::from_u32(cp) {
            let s = c.to_string();
            assert_eq!(translate::escape(&s), reference(&s), "U+{:04X}", cp);
        }
    }
}

// ---------- Từ ngoại ngữ xen trong câu Việt
#[test]
fn foreign_words_in_vietnamese() {
    let has = translate::has_foreign_words;
    // có từ Anh/Hán xen vào
    assert!(has("Có những lúc cảm thấy tired, mất phương hướng."));
    assert!(has("Đừng quá pressure bản thân, cứ take your time."));
    assert!(has("Sometimes, cuộc sống không cần quá hoàn hảo."), "từ đầu câu viết hoa vẫn là từ thường");
    assert!(has("Mình thấy ổn, nhưng it's okay, vì everyone has their own journey."));
    assert!(has("Hôm nay tôi có meeting lúc ba giờ."));
    assert!(has("Mình thích game này và coffee ở đó."));
    assert!(has("Tôi thích 日本語 lắm."), "chữ Hán xen trong câu Việt");
    // thuần Việt (kể cả từ không dấu như xung quanh, nhanh, anh) và tên riêng/thương hiệu
    assert!(!has("Sau cùng, điều quan trọng không phải là mình đi nhanh đến đâu."));
    assert!(!has("Cuộc sống xung quanh vẫn đẹp, anh ấy nói vậy."));
    assert!(!has("Tôi dùng iPhone và Facebook mỗi ngày, hay ChatGPT và USB."));
    assert!(!has("Tôi đi Paris với anh Tuan vào 2025."), "tên riêng và số không tính");
    assert!(!has("toi dang hoc bai o nha, nguyen van khoa quyen giup anh"), "tiếng Việt không dấu");
    assert!(!has("Xin chào các bạn."));
    assert!(!has(""));
    // chiều ngược lại: câu Anh có chèn từ Việt
    let vi = translate::has_vietnamese_words;
    assert!(vi("I feel rất mệt today, but it's okay."));
    assert!(vi("Rất tired but fine."), "từ Việt đầu câu viết hoa vẫn tính");
    assert!(!vi("Please contact Nguyễn Văn A tomorrow."), "tên riêng viết hoa giữa câu không tính");
    assert!(!vi("The weather is nice, naïve café résumé."), "chữ có dấu của Pháp/Âu không phải Việt");
    assert!(!vi(""));
}

// ---------- TranslateAsync với mạng giả (tuần tự, vì dùng chung trạng thái toàn cục)
fn query_param(url: &str, key: &str) -> String {
    let pat = format!("&{}=", key);
    let i = url.find(&pat).unwrap() + pat.len();
    url[i..].split('&').next().unwrap().to_string()
}
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn translate_with_fake_network() {
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let c2 = calls.clone();
    translate::set_fetcher(Some(Arc::new(move |url: &str| {
        c2.lock().unwrap().push(url.to_string());
        let q = unescape(url.split("&q=").nth(1).unwrap());
        let tl = query_param(url, "tl");
        let src = if q.contains("chào") || q.contains("toi di hoc") { "vi" } else { "en" };
        Ok(format!("[[[\"[{}] {}\",\"{}\"]],null,\"{}\"]", tl, q.replace('"', "'").replace('\n', "\\n"), q.replace('"', "'").replace('\n', "\\n"), src).into_bytes())
    })));
    translate::clear_cache();
    let n = |calls: &Arc<Mutex<Vec<String>>>| calls.lock().unwrap().len();

    let r1 = translate::translate("Xin chào các bạn", "vi", "en", true, None).unwrap();
    assert_eq!(r1.tl, "en", "tiếng Việt -> dịch sang en");
    assert_eq!(n(&calls), 1, "đoán đúng native: chỉ 1 lần gọi");

    calls.lock().unwrap().clear();
    let r2 = translate::translate("hello", "vi", "en", true, None).unwrap();
    assert_eq!(r2.tl, "vi", "tiếng Anh -> dịch sang vi");
    assert_eq!(n(&calls), 1, "một lần gọi");

    calls.lock().unwrap().clear();
    translate::translate("hello", "vi", "en", true, None).unwrap(); // lần 2 lấy từ bộ nhớ đệm
    assert_eq!(n(&calls), 0, "bộ nhớ đệm");

    calls.lock().unwrap().clear();
    let r4 = translate::translate("chào", "vi", "en", true, None).unwrap();
    assert_eq!(r4.tl, "en", "chào -> en");

    calls.lock().unwrap().clear();
    let r5 = translate::translate("xin", "en", "fr", false, Some(("auto", "ja"))).unwrap();
    assert_eq!(r5.tl, "ja", "dịch tay");
    assert!(calls.lock().unwrap()[0].contains("tl=ja"), "dịch tay gọi đúng đích");

    // đảo chiều: không đoán được (không dấu) -> dịch sang tiếng mẹ đẻ trước; Google báo nguồn là tiếng Việt -> dịch lại sang ngoại ngữ
    calls.lock().unwrap().clear();
    let rf = translate::translate("toi di hoc", "vi", "en", true, None).unwrap();
    assert_eq!(rf.tl, "en", "tiếng Việt không dấu bị dịch nhầm sang vi phải được dịch lại sang en");
    assert_eq!(n(&calls), 2, "đảo chiều cần 2 lần gọi");
    // ngược lại: có dấu Việt (đoán là tiếng Việt) nhưng Google báo nguồn không phải vi -> dịch lại sang tiếng mẹ đẻ
    calls.lock().unwrap().clear();
    let rg = translate::translate("đáp án xyz", "vi", "en", true, None).unwrap();
    assert_eq!(rg.tl, "vi", "đoán sai là tiếng Việt thì dịch lại sang vi");
    assert_eq!(n(&calls), 2, "đảo chiều ngược cần 2 lần gọi");
    // tắt "tự đảo chiều" thì không bao giờ gọi lần hai
    calls.lock().unwrap().clear();
    translate::translate("toi di hoc roi", "vi", "en", false, None).unwrap();
    assert_eq!(n(&calls), 1, "smart=false: một lần gọi");

    // văn bản lẫn Anh/Trung/Hàn: mỗi ngôn ngữ một lần gọi riêng, không khúc nào lẫn hai hệ chữ
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let multi = "1. When the sun goes down, the city changes.\n2. 当太阳落山时，城市变了。\n3. 해가 지면 도시가 변합니다.";
    let rm = translate::translate(multi, "vi", "en", true, None).unwrap();
    assert_eq!(n(&calls), 3, "Anh/Trung/Hàn: 3 lần gọi");
    assert!(calls.lock().unwrap().iter().all(|u| kinds(&unescape(u.split("&q=").nth(1).unwrap())) <= 1),
        "không lần gọi nào lẫn hai hệ chữ");
    assert!(rm.translation.contains('\n'), "giữ xuống dòng giữa các mục: {:?}", rm.translation);


    // đích = tiếng Việt (bấm đảo chiều) mà câu Việt lẫn Anh: Google coi nguồn = đích nên trả nguyên văn;
    // chỉ các câu có từ Anh được dịch vòng qua tiếng Anh, câu thuần Việt giữ nguyên
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let c3 = calls.clone();
    translate::set_fetcher(Some(Arc::new(move |url: &str| {
        c3.lock().unwrap().push(url.to_string());
        let q = unescape(url.split("&q=").nth(1).unwrap());
        let (sl, tl) = (query_param(url, "sl"), query_param(url, "tl"));
        let (tr, det) = match (sl.as_str(), tl.as_str()) {
            ("en", "vi") => (format!("<vi:{}>", q), "en"),
            (_, "en") => (format!("<en:{}>", q), "vi"),
            _ => (q.clone(), "vi"), // auto -> vi: thấy tiếng Việt nên trả nguyên văn
        };
        Ok(format!("[[[\"{}\",\"x\"]],null,\"{}\"]", tr.replace('"', "'"), det).into_bytes())
    })));
    let s1 = "Có những lúc cảm thấy tired, mất phương hướng và không biết mình đang đi đâu.";
    let s2 = "Cuộc sống vẫn tiếp tục, xung quanh vẫn có người yêu thương mình.";
    let s3 = "Đừng quá pressure bản thân, cứ take your time.";
    let mixed = format!("{} {} {}", s1, s2, s3);
    let rv = translate::translate(&mixed, "vi", "en", true, Some(("auto", "vi"))).unwrap();
    assert_eq!(rv.tl, "vi");
    assert_eq!(rv.translation, format!("<vi:<en:{}>> {} <vi:<en:{}>>", s1, s2, s3), "{:?}", rv.translation);
    assert_eq!(n(&calls), 5, "1 lần dịch cả đoạn + 2 câu lẫn Anh x (Việt->Anh, Anh->Việt)");
    {
        let cs = calls.lock().unwrap();
        assert!(cs.iter().filter(|u| u.contains("sl=vi&tl=en")).count() == 2, "bước 1 ép nguồn là tiếng Việt");
        assert!(cs.iter().filter(|u| u.contains("sl=en&tl=vi")).count() == 2, "bước 2 ép nguồn là tiếng Anh");
    }
    // lần sau lấy từ bộ nhớ đệm
    calls.lock().unwrap().clear();
    translate::translate(&mixed, "vi", "en", true, Some(("auto", "vi"))).unwrap();
    assert_eq!(n(&calls), 0, "kết quả đã sửa được lưu đệm");
    // thuần Việt: đúng 1 lần gọi, nguyên văn
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let rp = translate::translate(s2, "vi", "en", true, Some(("auto", "vi"))).unwrap();
    assert_eq!(rp.translation, s2);
    assert_eq!(n(&calls), 1, "không có từ ngoại ngữ thì không gọi thêm");
    // đích không phải tiếng Việt: giữ nguyên cách cũ, 1 lần gọi
    translate::clear_cache();
    calls.lock().unwrap().clear();
    translate::translate(&mixed, "vi", "en", true, Some(("auto", "en"))).unwrap();
    assert_eq!(n(&calls), 1, "đích en: không vòng qua tiếng Anh");
    // các câu lẫn liền nhau gom thành MỘT đoạn: 1 lần dịch cả đoạn + (Việt->Anh, Anh->Việt) = 3 lần gọi thay vì 5
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let adj = format!("{} {}", s1, s3);
    let ra = translate::translate(&adj, "vi", "en", true, Some(("auto", "vi"))).unwrap();
    assert_eq!(ra.translation, format!("<vi:<en:{}>>", adj), "{:?}", ra.translation);
    assert_eq!(n(&calls), 3, "câu lẫn liền nhau được gom lại");
    assert!(calls.lock().unwrap().iter().skip(1).all(|u| !u.contains("dt=bd")), "lượt dịch phụ không lấy nghĩa/ví dụ");
    // tự đảo chiều: bản dịch sang ngoại ngữ (đã đúng) không tốn lượt dịch vòng nào
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let rs = translate::translate(&mixed, "vi", "en", true, None).unwrap();
    assert_eq!(rs.tl, "en");
    assert_eq!(n(&calls), 1, "đích en: một lần gọi, không dịch vòng");
    // dịch vòng bị lỗi thì giữ câu gốc, không làm hỏng cả bản dịch
    translate::clear_cache();
    translate::reset_network();
    translate::set_fetcher(Some(Arc::new(|url: &str| {
        let q = unescape(url.split("&q=").nth(1).unwrap());
        if query_param(url, "tl") == "en" {
            return Err(TrError::Other("HTTP 500".into()));
        }
        Ok(format!("[[[\"{}\",\"x\"]],null,\"vi\"]", q.replace('"', "'")).into_bytes())
    })));
    let rk = translate::translate(&mixed, "vi", "en", true, Some(("auto", "vi"))).unwrap();
    assert_eq!(rk.translation, mixed, "lỗi bước vòng thì trả lại nguyên văn");
    translate::reset_network();

    // chiều ngược lại: đích = tiếng Anh, câu Anh có chèn từ Việt, Google trả nguyên văn (nguồn = đích)
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let c4 = calls.clone();
    translate::set_fetcher(Some(Arc::new(move |url: &str| {
        c4.lock().unwrap().push(url.to_string());
        let q = unescape(url.split("&q=").nth(1).unwrap());
        let (sl, tl) = (query_param(url, "sl"), query_param(url, "tl"));
        let (tr, det) = match (sl.as_str(), tl.as_str()) {
            ("en", "vi") => (format!("<vi:{}>", q), "en"),
            ("vi", "en") => (format!("<en:{}>", q), "vi"),
            _ => (q.clone(), "en"), // auto -> en: thấy tiếng Anh nên trả nguyên văn
        };
        Ok(format!("[[[\"{}\",\"x\"]],null,\"{}\"]", tr.replace('"', "'"), det).into_bytes())
    })));
    let e1 = "I feel rất mệt today, but it's okay.";
    let e2 = "The weather is nice.";
    let re = translate::translate(&format!("{} {}", e1, e2), "vi", "en", false, Some(("auto", "en"))).unwrap();
    assert_eq!(re.translation, format!("<en:<vi:{}>> {}", e1, e2), "{:?}", re.translation);
    assert_eq!(n(&calls), 3, "1 lần dịch cả đoạn + vòng Anh->Việt->Anh cho câu lẫn");
    translate::clear_cache();
    calls.lock().unwrap().clear();
    let rn = translate::translate("Please contact Nguyễn Văn A tomorrow.", "vi", "en", false, Some(("auto", "en"))).unwrap();
    assert_eq!(rn.translation, "Please contact Nguyễn Văn A tomorrow.");
    assert_eq!(n(&calls), 1, "tên riêng có dấu Việt không kích hoạt dịch vòng");
    translate::reset_network();

    // bị giới hạn tần suất ở mọi endpoint rồi tới dự phòng
    translate::clear_cache();
    translate::set_fetcher(Some(Arc::new(|_u: &str| Err(TrError::RateLimited(0.0)))));
    let msg = translate::translate("zzz limited", "vi", "en", true, None).unwrap_err().to_string();
    assert!(msg.contains("giới hạn"), "báo giới hạn tần suất: {}", msg);

    // endpoint chính hỏng, dự phòng sống
    translate::clear_cache();
    translate::reset_network(); // bỏ thời gian "phạt" endpoint từ bước trước
    translate::set_fetcher(Some(Arc::new(|u: &str| {
        if u.contains("clients5") {
            Ok(r#"{"sentences":[{"trans":"dự phòng"}],"src":"en"}"#.as_bytes().to_vec())
        } else {
            Err(TrError::Other("HTTP 500".into()))
        }
    })));
    let rb = translate::translate("backup test", "vi", "en", true, None).unwrap();
    assert_eq!(rb.translation, "dự phòng", "dùng endpoint dự phòng");

    // mất mạng hẳn: báo lỗi thân thiện
    translate::clear_cache();
    translate::set_fetcher(Some(Arc::new(|_u: &str| Err(TrError::Network("dns".into())))));
    let e = translate::translate("no network", "vi", "en", true, None).unwrap_err();
    assert!(translate::friendly_error(&e).contains("kết nối mạng"), "{}", translate::friendly_error(&e));

    // văn bản ngắn được đệm; văn bản dài thì không (đệm 200 đoạn dài có thể giữ hàng chục MB)
    translate::clear_cache();
    translate::reset_network();
    let hits = Arc::new(Mutex::new(0usize));
    let h2 = hits.clone();
    translate::set_fetcher(Some(Arc::new(move |url: &str| {
        *h2.lock().unwrap() += 1;
        let q = unescape(url.split("&q=").nth(1).unwrap());
        Ok(format!("[[[\"{}\",\"x\"]],null,\"vi\"]", q.replace('"', "'")).into_bytes())
    })));
    let hits_now = || *hits.lock().unwrap();
    translate::translate("short cached text", "vi", "en", true, None).unwrap();
    let after_first = hits_now();
    translate::translate("short cached text", "vi", "en", true, None).unwrap();
    assert_eq!(hits_now(), after_first, "văn bản ngắn dịch lại lấy từ bộ đệm");
    let long = "A long sentence without any special letters. ".repeat(60); // ~2.7 KB
    assert!(long.len() > 2000);
    translate::translate(&long, "vi", "en", true, None).unwrap();
    let after_long = hits_now();
    assert!(after_long > after_first, "lần dịch đầu có gọi mạng");
    translate::translate(&long, "vi", "en", true, None).unwrap();
    assert_eq!(hits_now(), after_long + (after_long - after_first), "văn bản dài không vào bộ đệm nên gọi mạng lại");
    translate::clear_cache();
    translate::set_fetcher(None);
}

// ---------- Settings (đọc file kiểu Python cũ)
#[test]
fn settings_roundtrip_and_migration() {
    let dir = std::env::temp_dir().join(format!("sngtrans_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"),
        r#"{"native":"ja","foreign":"vi","smart":false,"auto":true,"ibeam_only":true,"hotkey":"<ctrl>+<alt>+y","ver":1,"first_run":false,"blocked_apps":["code.exe"]}"#).unwrap();
    std::fs::write(dir.join("vocab.json"),
        r#"[{"text":"hello","translation":"xin chào","source":"en","ts":1700000000000}]"#).unwrap();
    let s = Settings::new(Some(&dir));
    assert_eq!(s.native(), "ja");
    assert!(!s.smart());
    assert!(!s.ibeam_only(), "ver<2 tắt ibeam_only");
    assert_eq!(s.hotkey(), DEFAULT_HOTKEY, "ver<3: bỏ phím tắt khách đã lưu, về mặc định");
    assert_eq!(s.toggle_hotkey(), DEFAULT_TOGGLE_HOTKEY, "ver<3: phím bật/tắt về mặc định");
    assert!(!s.first_run());
    assert_eq!(s.blocked_apps().len(), 1, "blocked_apps");
    assert_eq!(s.foreign(), "vi");
    // các hàm đọc từng trường (không sao chép cả struct) phải khớp với bản sao đầy đủ
    let d = s.data();
    assert!(
        s.native() == d.native && s.foreign() == d.foreign && s.hotkey() == d.hotkey
            && s.toggle_hotkey() == d.toggle_hotkey && s.blocked_apps() == d.blocked_apps
            && s.smart() == d.smart && s.auto() == d.auto && s.ibeam_only() == d.ibeam_only
            && s.first_run() == d.first_run,
        "accessor khớp data()"
    );
    s.update(|d| {
        d.auto = false;
        d.blocked_apps.push("winword.exe".into());
        d.hotkey = "<ctrl>+<alt>+y".into();
    });
    let s2 = Settings::new(Some(&dir));
    assert_eq!(s2.hotkey(), "<ctrl>+<alt>+y", "ver 3: phím khách đổi sau đó được giữ nguyên");
    assert!(!s2.auto(), "lưu và đọc lại");
    assert_eq!(s2.blocked_apps().len(), 2, "blocked_apps lưu lại");
    let json = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(json.contains("\"ibeam_only\"") && json.contains("\"first_run\"") && json.contains("\"blocked_apps\""),
        "khoá JSON giữ tên cũ");

    assert_eq!(s.vocab().len(), 1, "đọc ghi chú cũ");
    assert_eq!(s.vocab()[0].translation, "xin chào", "bản dịch ghi chú");
    s.add_vocab(VocabItem { text: "a,b".into(), translation: "x\"y".into(), source: "en".into(), ts: 5 });
    assert_eq!(s.vocab()[0].ts, 5, "ghi chú mới lên đầu");
    let out = s.export_csv(Some(&dir.join("out.csv"))).unwrap();
    let csv = std::fs::read_to_string(out).unwrap();
    assert!(csv.contains("\"a,b\",\"x\"\"y\""), "CSV thoát dấu phẩy và nháy kép");
    assert!(csv.starts_with('\u{feff}'), "CSV có BOM cho Excel");
    s.remove_vocab(5);
    assert_eq!(s.vocab().len(), 1, "xoá ghi chú");
    s.clear_vocab();
    assert_eq!(s.vocab().len(), 0, "xoá hết");

    // file hỏng / null vẫn nạp được bằng mặc định
    std::fs::write(dir.join("settings.json"), r#"{"native":null,"blocked_apps":null,"ver":3}"#).unwrap();
    let s3 = Settings::new(Some(&dir));
    assert_eq!(s3.native(), "vi");
    assert!(s3.blocked_apps().is_empty());
    std::fs::write(dir.join("settings.json"), "không phải json").unwrap();
    assert_eq!(Settings::new(Some(&dir)).native(), "vi");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- Ghi chú: đọc / ghi từng mục (không dựng cây JSON cho cả file)
#[test]
fn vocab_streaming_read_write() {
    let dir = std::env::temp_dir().join(format!("sngtrans_vocab_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("vocab.json");
    let s = Settings::new(Some(&dir));

    // chưa có file / file hỏng / không phải mảng -> rỗng
    assert!(s.vocab().is_empty());
    std::fs::write(&path, "không phải json").unwrap();
    assert!(s.vocab().is_empty(), "file hỏng");
    std::fs::write(&path, r#"{"text":"x"}"#).unwrap();
    assert!(s.vocab().is_empty(), "gốc là đối tượng chứ không phải mảng");
    std::fs::write(&path, r#"[{"text":"a","translation":"b"}, "#).unwrap();
    assert!(s.vocab().is_empty(), "file cụt giữa chừng");

    // chịu BOM, mục không phải đối tượng, khoá sai kiểu hoặc thiếu
    let mut raw = vec![0xEF, 0xBB, 0xBF];
    raw.extend_from_slice(
        r#"[{"text":"hello","translation":"xin chào","source":"en","ts":7}, 42, "str", null, [1,2],
            {"text":5,"translation":null,"ts":"x"}, {"text":"only text"}, {"text":"dup","text":"dup2","ts":3}]"#
            .as_bytes(),
    );
    std::fs::write(&path, &raw).unwrap();
    let v = s.vocab();
    assert_eq!(v.len(), 4, "bỏ các mục không phải đối tượng: {:?}", v);
    assert_eq!((v[0].text.as_str(), v[0].translation.as_str(), v[0].source.as_str(), v[0].ts), ("hello", "xin chào", "en", 7));
    assert_eq!((v[1].text.as_str(), v[1].translation.as_str(), v[1].ts), ("", "", 0), "sai kiểu thì rỗng / 0");
    assert_eq!((v[2].text.as_str(), v[2].ts), ("only text", 0), "thiếu khoá");
    assert_eq!((v[3].text.as_str(), v[3].ts), ("dup2", 3), "khoá lặp lấy giá trị cuối như trước");

    // định dạng ghi giữ nguyên như `to_string_pretty` của mảng đối tượng (khoá xếp theo tên)
    s.clear_vocab();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]", "danh sách rỗng");
    let items = vec![
        VocabItem { text: "hello".into(), translation: "xin \"chào\"".into(), source: "en".into(), ts: 2 },
        VocabItem { text: "tạm biệt".into(), translation: "bye\nbye".into(), source: "vi".into(), ts: 1 },
    ];
    for it in items.iter().rev() {
        s.add_vocab(it.clone());
    }
    let expected: Vec<serde_json::Value> = items
        .iter()
        .map(|i| serde_json::json!({ "text": i.text, "translation": i.translation, "source": i.source, "ts": i.ts }))
        .collect();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), serde_json::to_string_pretty(&expected).unwrap(), "định dạng file");
    assert_eq!(s.vocab(), items, "ghi rồi đọc lại đúng thứ tự và nội dung");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- Giao diện thẻ mặc định (tím) và đọc khoá cũ
#[test]
fn card_theme_default_and_legacy() {
    let theme = |json: &str| SettingsData::from_json(json).expect("JSON hợp lệ").0.card_theme;
    assert_eq!(DEFAULT_CARD_THEME, 2, "mặc định là tím");
    assert_eq!(SettingsData::default().card_theme, DEFAULT_CARD_THEME);
    assert_eq!(theme(r#"{"ver":3}"#), DEFAULT_CARD_THEME, "thiếu khoá -> mặc định");
    assert_eq!(theme(r#"{"ver":3,"card_theme":0}"#), 0, "đã chọn Tối thì giữ Tối");
    assert_eq!(theme(r#"{"ver":3,"card_theme":1}"#), 1);
    assert_eq!(theme(r#"{"ver":3,"card_theme":2}"#), 2);
    assert_eq!(theme(r#"{"ver":3,"card_theme":9}"#), 3, "số ngoài 0..3 bị kẹp về 3");
    // khoá cũ card_light: chọn rõ ràng thì giữ nguyên, chỉ khi không có khoá nào mới dùng mặc định
    assert_eq!(theme(r#"{"ver":3,"card_light":true}"#), 1, "card_light=true -> Sáng");
    assert_eq!(theme(r#"{"ver":3,"card_light":false}"#), 0, "card_light=false -> Tối");
    assert_eq!(theme(r#"{"ver":3,"card_theme":2,"card_light":true}"#), 2, "card_theme thắng card_light");

    // máy chưa có settings.json: thẻ đầu tiên hiện màu mặc định, và ghi ra file thì đọc lại vẫn đúng
    let dir = std::env::temp_dir().join(format!("sngtrans_test_theme_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let s = Settings::new(Some(&dir));
    assert_eq!(s.card_theme(), DEFAULT_CARD_THEME);
    s.update(|d| d.card_theme = 0);
    assert_eq!(Settings::new(Some(&dir)).card_theme(), 0, "chọn Tối rồi thì lần sau vẫn Tối");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------- Tts.Chunks
#[test]
fn tts_chunks_and_lang() {
    let c = tts_text::chunks("Câu một. Câu hai! Câu ba?", 180);
    assert_eq!(c.len(), 1, "gộp câu ngắn");
    let big = "Một câu khá dài để thử. ".repeat(30);
    let cs = tts_text::chunks(&big, 180);
    assert!(cs.len() > 1 && cs.iter().all(|x| x.chars().count() <= 180), "chia khúc <= 180");
    assert_eq!(tts_text::normalize_lang("auto", "Xin chào các bạn"), "vi", "auto -> vi theo dấu");
    assert_eq!(tts_text::normalize_lang("auto", "こんにちは"), "ja", "auto -> ja");
    assert_eq!(tts_text::normalize_lang("", "hello"), "en", "rỗng -> en");
    assert_eq!(tts_text::normalize_lang("zh-cn", "你好"), "zh-CN", "zh-cn -> zh-CN");
    assert_eq!(tts_text::normalize_lang("en-US", "hi"), "en", "en-US -> en");
    assert!(tts_text::looks_like_mp3(b"ID3\x03") && tts_text::looks_like_mp3(&[0xFF, 0xFB, 0x90]));
    assert!(!tts_text::looks_like_mp3(b"<html>"));
}

// ---------- Updater: kiểm tra SHA256, phiên bản, chọn file
#[test]
fn updater_sha_and_release() {
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"; // SHA256("abc")
    let p = |s: &str| update::parse_sha256(Some(s));
    assert_eq!(p(&format!("{}  SngTrans.exe\n", ABC)).as_deref(), Some(ABC), "sha256: mã + tên file");
    assert_eq!(p(&format!("{} *SngTrans.exe", ABC)).as_deref(), Some(ABC), "sha256: dạng nhị phân (*)");
    assert_eq!(p(&format!("\u{feff}{}\r\n", ABC.to_uppercase())).as_deref(), Some(ABC), "BOM, chữ hoa, CRLF");
    assert_eq!(p(ABC).as_deref(), Some(ABC), "chỉ có mã");
    assert!(p("").is_none() && update::parse_sha256(None).is_none(), "rỗng -> null");
    assert!(p("abc123").is_none(), "quá ngắn -> null");
    assert!(p(&"z".repeat(64)).is_none(), "không phải hex -> null");

    let f = std::env::temp_dir().join(format!("sngtrans-sha-{}.bin", std::process::id()));
    std::fs::write(&f, b"abc").unwrap();
    assert_eq!(update::sha256_of(&f).unwrap(), ABC, "Sha256Of(\"abc\")");
    std::fs::write(&f, b"abd").unwrap();
    assert_ne!(update::sha256_of(&f).unwrap(), ABC, "đổi 1 byte thì mã khác");
    let _ = std::fs::remove_file(&f);

    // phiên bản
    use update::Version;
    assert!(Version::parse("2.1.0").unwrap() > Version::parse("2.0.9").unwrap());
    assert_eq!(Version::parse("2.0"), Some(Version(2, 0, 0, 0)));
    assert!(Version::parse("2.0.0-beta").is_none() && Version::parse("x").is_none());
    assert_eq!(update::parse_repo("https://github.com/abc/SngTrans.git/").as_deref(), Some("abc/SngTrans"));
    assert_eq!(update::parse_repo("abc/SngTrans").as_deref(), Some("abc/SngTrans"));
    assert!(update::parse_repo("abc").is_none());

    let rel = r#"{"tag_name":"v2.1.0","html_url":"https://x/r","body":"n","assets":[
        {"name":"SngTrans-nhe.exe","browser_download_url":"https://x/nhe.exe"},
        {"name":"SngTrans.exe","browser_download_url":"https://x/full.exe"},
        {"name":"SngTrans.exe.sha256","browser_download_url":"https://x/full.sha"}]}"#;
    let info = update::parse_release(rel, "abc/SngTrans", Version(2, 0, 0, 0)).unwrap();
    assert_eq!(info.asset_url.as_deref(), Some("https://x/full.exe"));
    assert_eq!(info.hash_url.as_deref(), Some("https://x/full.sha"));
    assert!(update::parse_release(rel, "abc/SngTrans", Version(2, 1, 0, 0)).is_none(), "đang dùng bản mới nhất");
}
