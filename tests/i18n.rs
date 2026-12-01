//! Kiểm thử ngôn ngữ giao diện (Tiếng Việt / English).
//! Nằm ở file riêng (một tiến trình riêng) vì ngôn ngữ hiện tại là biến toàn cục: đổi sang English ở đây
//! không được làm hỏng các test trong `core.rs` đang kiểm chữ tiếng Việt.
//! Mọi kiểm tra đổi ngôn ngữ gom vào một hàm test để không chạy song song với nhau.

use sngtrans::i18n::{self, Ui};
use sngtrans::langs;
use sngtrans::settings::{Settings, SettingsData};
use sngtrans::translate::{self, TrError};

#[test]
fn ui_language_end_to_end() {
    // ---- tên ngôn ngữ không cấp phát (dùng khi vẽ lại liên tục)
    assert_eq!(langs::name_ref("zh-TW"), Some("中文 (繁體)"));
    assert_eq!(langs::name_ref("EN"), Some("English"));
    assert_eq!(langs::name_ref("xx"), None);
    assert_eq!(langs::name("xx"), "XX");

    // ---- mã ngôn ngữ
    assert_eq!(Ui::from_code("vi"), Ui::Vi);
    assert_eq!(Ui::from_code("en"), Ui::En);
    assert_eq!(Ui::from_code(" EN "), Ui::En);
    assert_eq!(Ui::from_code("en-US"), Ui::En);
    assert_eq!(Ui::from_code("EN_us"), Ui::En);
    assert_eq!(Ui::from_code("e"), Ui::Vi);
    assert_eq!(Ui::from_code("english"), Ui::Vi, "chỉ nhận mã, không nhận tên");
    assert_eq!(Ui::from_code(""), Ui::Vi, "rỗng -> tiếng Việt");
    assert_eq!(Ui::from_code("fr"), Ui::Vi, "mã chưa hỗ trợ -> tiếng Việt");
    assert_eq!(i18n::normalize("en-GB"), "en");
    assert_eq!(i18n::normalize("zzz"), "vi");
    assert_eq!(i18n::ALL.iter().map(|(c, _)| *c).collect::<Vec<_>>(), ["vi", "en"]);
    for (code, _) in i18n::ALL {
        assert_eq!(Ui::from_code(code).code(), *code, "mã trong ALL phải khớp Ui::code");
    }

    // ---- tr() theo ngôn ngữ hiện tại (mặc định tiếng Việt)
    assert_eq!(i18n::current(), Ui::Vi);
    assert_eq!(i18n::tr("Cài đặt", "Settings"), "Cài đặt");
    i18n::set("en");
    assert!(i18n::is_en());
    assert_eq!(i18n::tr("Cài đặt", "Settings"), "Settings");
    i18n::set("lạ");
    assert_eq!(i18n::tr("Cài đặt", "Settings"), "Cài đặt", "giá trị lạ về tiếng Việt");

    // ---- thông báo lỗi hiện ra
    let net = TrError::Network("không kết nối được".into());
    let rate = TrError::Other("Google đang giới hạn tần suất dịch. Đợi vài giây rồi bấm Thử lại.".into());
    let weird = TrError::Other("HTTP 503".into());
    let empty = TrError::Other("phản hồi rỗng".into());
    assert!(translate::friendly_error(&net).starts_with("Không dịch được"));
    assert!(translate::friendly_error(&net).contains("kết nối mạng"));
    assert!(translate::friendly_error(&rate).contains("Thử lại"));
    i18n::set("en");
    let e = translate::friendly_error(&net);
    assert!(e.starts_with("Translation failed"), "{}", e);
    assert!(e.contains("internet connection"), "{}", e);
    // lỗi "quá thời gian chờ" vẫn được nhận ra là lỗi mạng dù chữ hiện ra là tiếng Anh
    let timeout = TrError::Other("quá thời gian chờ, kiểm tra mạng".into());
    assert!(translate::friendly_error(&timeout).contains("internet connection"));
    assert!(translate::friendly_error(&rate).contains("Retry"));
    assert!(translate::friendly_error(&empty).contains("empty response"));
    assert_eq!(translate::friendly_error(&weird), "Translation failed (HTTP 503)", "chuỗi lạ giữ nguyên");
    for err in [&net, &rate, &weird, &empty, &timeout] {
        let m = translate::friendly_error(err);
        assert!(!m.chars().any(|c| "ăâđêôơưĂÂĐÊÔƠƯạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ".contains(c)),
            "bản tiếng Anh còn dấu tiếng Việt: {}", m);
    }
    i18n::set("vi");

    // ---- cài đặt: lưu / đọc lại ngôn ngữ giao diện
    let d = SettingsData::default();
    assert_eq!(d.ui_lang, "vi", "mặc định giữ tiếng Việt như các bản trước");
    assert!(d.to_json().contains("\"ui_lang\": \"vi\""));

    // file cài đặt của bản cũ (không có khoá ui_lang) -> tiếng Việt
    let (old, _) = SettingsData::from_json(r#"{"native":"vi","foreign":"en","ver":3}"#).unwrap();
    assert_eq!(old.ui_lang, "vi");
    let (en, _) = SettingsData::from_json(r#"{"ui_lang":"en","ver":3}"#).unwrap();
    assert_eq!(en.ui_lang, "en");
    let (bad, _) = SettingsData::from_json(r#"{"ui_lang":"klingon","ver":3}"#).unwrap();
    assert_eq!(bad.ui_lang, "vi", "giá trị lạ -> tiếng Việt");
    let (nul, _) = SettingsData::from_json(r#"{"ui_lang":null,"ver":3}"#).unwrap();
    assert_eq!(nul.ui_lang, "vi", "null -> tiếng Việt");
    // vòng đi vòng lại
    let mut x = SettingsData::default();
    x.ui_lang = "en".into();
    let (back, _) = SettingsData::from_json(&x.to_json()).unwrap();
    assert_eq!(back, x);

    // ghi ra đĩa rồi mở lại; các cài đặt khác không bị đổi
    let dir = std::env::temp_dir().join(format!("sngtrans_test_ui_lang_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    {
        let s = Settings::new(Some(&dir));
        assert_eq!(s.ui_lang(), "vi");
        s.update(|d| d.ui_lang = "en".into());
    }
    let s2 = Settings::new(Some(&dir));
    assert_eq!(s2.ui_lang(), "en", "chọn English rồi thì lần sau vẫn English");
    assert_eq!(s2.native(), "vi", "đổi ngôn ngữ giao diện không đụng ngôn ngữ dịch");
    assert_eq!(s2.foreign(), "en");
    assert_eq!(s2.card_theme(), SettingsData::default().card_theme);

    // đọc nhanh lúc khởi động (trước khi nạp cài đặt đầy đủ): đọc từ %APPDATA%\SngTrans\settings.json
    let appdata = std::env::temp_dir().join(format!("sngtrans_test_appdata_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&appdata);
    std::env::set_var("APPDATA", &appdata);
    assert_eq!(sngtrans::settings::read_ui_lang(), "vi", "chưa có file -> tiếng Việt");
    std::fs::write(appdata.join("SngTrans").join("settings.json"), r#"{"ui_lang":"en","ver":3}"#).unwrap();
    assert_eq!(sngtrans::settings::read_ui_lang(), "en");
    std::fs::write(appdata.join("SngTrans").join("settings.json"), "không phải JSON").unwrap();
    assert_eq!(sngtrans::settings::read_ui_lang(), "vi", "file hỏng -> tiếng Việt");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&appdata);
}
