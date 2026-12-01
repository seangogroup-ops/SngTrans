//! Danh sách ngôn ngữ và tiện ích so sánh mã ngôn ngữ.

pub const ALL: &[(&str, &str)] = &[
    ("vi", "Tiếng Việt"), ("en", "English"), ("ja", "日本語"), ("ko", "한국어"),
    ("zh-CN", "中文 (简体)"), ("zh-TW", "中文 (繁體)"), ("fr", "Français"),
    ("de", "Deutsch"), ("es", "Español"), ("pt", "Português"), ("it", "Italiano"),
    ("ru", "Русский"), ("th", "ไทย"), ("id", "Bahasa Indonesia"),
    ("ar", "العربية"), ("hi", "हिन्दी"),
    ("tr", "Türkçe"), ("nl", "Nederlands"), ("pl", "Polski"), ("uk", "Українська"),
    ("sv", "Svenska"), ("ms", "Bahasa Melayu"), ("tl", "Filipino"), ("el", "Ελληνικά"),
    ("cs", "Čeština"), ("he", "עברית"),
    // ---- mở rộng: tiếp theo là các ngôn ngữ Google Dịch hỗ trợ (tìm được bằng ô tìm kiếm, gõ tiếng Việt không dấu cũng được)
    ("ro", "Română"), ("hu", "Magyar"), ("da", "Dansk"), ("no", "Norsk"), ("fi", "Suomi"),
    ("bg", "Български"), ("hr", "Hrvatski"), ("sr", "Српски"), ("sk", "Slovenčina"),
    ("sl", "Slovenščina"), ("lt", "Lietuvių"), ("lv", "Latviešu"), ("et", "Eesti"),
    ("be", "Беларуская"), ("mk", "Македонски"), ("bs", "Bosanski"), ("sq", "Shqip"),
    ("ca", "Català"), ("eu", "Euskara"), ("gl", "Galego"), ("is", "Íslenska"),
    ("ga", "Gaeilge"), ("cy", "Cymraeg"), ("la", "Latina"), ("eo", "Esperanto"),
    ("fa", "فارسی"), ("ur", "اردو"), ("bn", "বাংলা"), ("ta", "தமிழ்"), ("te", "తెలుగు"),
    ("mr", "मराठी"), ("gu", "ગુજરાતી"), ("kn", "ಕನ್ನಡ"), ("ml", "മലയാളം"), ("pa", "ਪੰਜਾਬੀ"),
    ("ne", "नेपाली"), ("si", "සිංහල"), ("km", "ខ្មែរ"), ("lo", "ລາວ"), ("my", "မြန်မာ"),
    ("mn", "Монгол"), ("kk", "Қазақша"), ("uz", "Oʻzbekcha"), ("az", "Azərbaycanca"),
    ("ka", "ქართული"), ("hy", "Հայերեն"), ("af", "Afrikaans"), ("sw", "Kiswahili"),
    ("zu", "isiZulu"), ("am", "አማርኛ"),
];

/// Phần gốc của mã ngôn ngữ, chữ thường: "zh-TW" -> "zh".
pub fn base(code: &str) -> String {
    let s = match code.find('-') {
        Some(i) => &code[..i],
        None => code,
    };
    let b = s.to_lowercase();
    // Google đôi khi trả mã cũ/biến thể: iw = he (Hebrew), nb/nn = no (Norwegian)
    match b.as_str() {
        "iw" => "he".into(),
        "nb" | "nn" => "no".into(),
        _ => b,
    }
}

pub fn same(a: &str, b: &str) -> bool {
    base(a) == base(b)
}

/// Tên hiển thị. Khớp đúng mã trước (zh-TW không bị nhận nhầm là zh-CN), rồi mới khớp phần gốc.
pub fn name(code: &str) -> String {
    name_ref(code).map_or_else(|| code.to_uppercase(), str::to_string)
}

/// Như `name` nhưng trả về tham chiếu tĩnh (None nếu mã lạ): dùng ở chỗ vẽ lại liên tục để khỏi cấp phát chuỗi.
pub fn name_ref(code: &str) -> Option<&'static str> {
    if let Some((_, n)) = ALL.iter().find(|(c, _)| c.eq_ignore_ascii_case(code)) {
        return Some(*n);
    }
    let b = base(code);
    ALL.iter().find(|(c, _)| base(c) == b).map(|(_, n)| *n)
}

/// Chữ cái gốc và các dạng có dấu của nó (chữ thường): Latin-1, Latin mở rộng và đủ bộ dấu tiếng Việt.
/// Tự viết thay cho thư viện chuẩn hoá Unicode vì bảng dữ liệu của thư viện đó làm exe phình thêm ~110 KB.
const FOLD: &[(char, &str)] = &[
    ('a', "àáâãäåāăąǎạảấầẩẫậắằẳẵặ"),
    ('c', "çćĉċč"),
    ('d', "ďđ"),
    ('e', "èéêëēĕėęěẹẻẽếềểễệ"),
    ('g', "ĝğġģ"),
    ('h', "ĥħ"),
    ('i', "ìíîïĩīĭįıǐỉị"),
    ('j', "ĵ"),
    ('k', "ķ"),
    ('l', "ĺļľŀł"),
    ('n', "ñńņňŉ"),
    ('o', "òóôõöøōŏőơǒọỏốồổỗộớờởỡợ"),
    ('r', "ŕŗř"),
    ('s', "śŝşš"),
    ('t', "ţťŧ"),
    ('u', "ùúûüũūŭůűųưǔụủứừửữự"),
    ('w', "ŵ"),
    ('y', "ýÿŷỳỵỷỹ"),
    ('z', "źżž"),
];

fn fold(c: char) -> char {
    if c.is_ascii() {
        return c;
    }
    FOLD.iter().find(|(_, vs)| vs.contains(c)).map_or(c, |(b, _)| *b)
}

/// Bỏ dấu + chữ thường để tìm kiếm không phân biệt dấu.
pub fn plain(text: &str) -> String {
    text.to_lowercase().chars().map(fold).filter(|c| !is_nonspacing_mark(*c)).collect()
}

/// Dải dấu kết hợp (Mn) hay gặp: bỏ luôn dấu rời nếu chữ được gõ ở dạng phân rã (e + ◌́).
fn is_nonspacing_mark(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Từ khoá phụ (không dấu) để tìm ngôn ngữ trong hộp chọn: gõ "tieng anh", "japanese", "han quoc"...
pub fn aliases(code: &str) -> &'static str {
    match code {
        "vi" => "vietnamese viet nam",
        "en" => "tieng anh english anh",
        "ja" => "tieng nhat japanese nhat",
        "ko" => "tieng han korean han quoc",
        "zh-CN" => "tieng trung chinese simplified gian the trung quoc",
        "zh-TW" => "tieng trung chinese traditional phon the dai loan",
        "fr" => "tieng phap french phap",
        "de" => "tieng duc german duc",
        "es" => "tieng tay ban nha spanish",
        "pt" => "tieng bo dao nha portuguese",
        "it" => "tieng y italian",
        "ru" => "tieng nga russian nga",
        "th" => "tieng thai thai lan thai",
        "id" => "tieng indonesia indonesian",
        "ar" => "tieng a rap arabic a rap",
        "hi" => "tieng hindi an do hindi",
        "tr" => "tieng tho nhi ky turkish tho nhi ky",
        "nl" => "tieng ha lan dutch ha lan netherlands",
        "pl" => "tieng ba lan polish ba lan",
        "uk" => "tieng ukraina ukrainian ukraina",
        "sv" => "tieng thuy dien swedish thuy dien",
        "ms" => "tieng malay malaysia malay",
        "tl" => "tieng philippines filipino tagalog phi",
        "el" => "tieng hy lap greek hy lap",
        "cs" => "tieng sec czech cong hoa sec",
        "he" => "tieng do thai hebrew israel",
        "ro" => "tieng romania romanian ru ma ni",
        "hu" => "tieng hungary hungarian hung ga ri",
        "da" => "tieng dan mach danish",
        "no" => "tieng na uy norwegian",
        "fi" => "tieng phan lan finnish",
        "bg" => "tieng bulgaria bulgarian bun ga ri",
        "hr" => "tieng croatia croatian",
        "sr" => "tieng serbia serbian",
        "sk" => "tieng slovakia slovak",
        "sl" => "tieng slovenia slovenian",
        "lt" => "tieng litva lithuanian lithuania",
        "lv" => "tieng latvia latvian",
        "et" => "tieng estonia estonian",
        "be" => "tieng belarus belarusian bach nga",
        "mk" => "tieng macedonia bac macedonia macedonian",
        "bs" => "tieng bosnia bosnian",
        "sq" => "tieng albania albanian",
        "ca" => "tieng catalan catalunya",
        "eu" => "tieng basque xu basque",
        "gl" => "tieng galicia galician",
        "is" => "tieng iceland icelandic ai len",
        "ga" => "tieng ireland irish ai len",
        "cy" => "tieng wales welsh",
        "la" => "tieng latinh latin",
        "eo" => "tieng quoc te ngu esperanto",
        "fa" => "tieng ba tu persian farsi iran",
        "ur" => "tieng urdu pakistan",
        "bn" => "tieng bengal bengali bangladesh",
        "ta" => "tieng tamil an do",
        "te" => "tieng telugu an do",
        "mr" => "tieng marathi an do",
        "gu" => "tieng gujarati an do",
        "kn" => "tieng kannada an do",
        "ml" => "tieng malayalam an do",
        "pa" => "tieng punjabi an do pakistan",
        "ne" => "tieng nepal nepali",
        "si" => "tieng sinhala sri lanka",
        "km" => "tieng khmer campuchia cambodia",
        "lo" => "tieng lao lao",
        "my" => "tieng myanmar mien dien burmese",
        "mn" => "tieng mong co mongolian",
        "kk" => "tieng kazakhstan kazakh",
        "uz" => "tieng uzbekistan uzbek",
        "az" => "tieng azerbaijan",
        "ka" => "tieng gruzia georgia georgian",
        "hy" => "tieng armenia armenian",
        "af" => "tieng afrikaans nam phi",
        "sw" => "tieng swahili kenya tanzania",
        "zu" => "tieng zulu nam phi",
        "am" => "tieng amharic ethiopia",
        _ => "",
    }
}
