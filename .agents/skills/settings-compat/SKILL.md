---
name: settings-compat
description: Dùng khi thêm, đổi hoặc di trú khoá trong settings.json, sửa SettingsData hay struct Settings, đổi phím tắt (hotkey.rs, định dạng "<ctrl>+<alt>+t"), sửa Ghi chú (vocab.json, xuất CSV), hoặc đụng tới thư mục dữ liệu %APPDATA%\SngTrans. Mục tiêu là không làm mất dữ liệu của người dùng đang dùng bản cũ.
---

# Cài đặt và dữ liệu người dùng (`src/settings.rs`, `src/hotkey.rs`)

Dữ liệu nằm ở `%APPDATA%\SngTrans\` (`settings.json`, `vocab.json`, `sngtrans.log`, tuỳ chọn `update-repo.txt`).
**Cùng định dạng với bản Python và bản C# cũ**: người dùng nâng cấp từ bản cũ phải giữ nguyên cài đặt, ghi chú, phím tắt.
Nếu thư mục `MiniTranslate` rất cũ còn đó, `data_dir()` đổi tên nó thành `SngTrans`.

## Quy tắc cứng

- **Không đổi tên, không xoá khoá cũ.** Kể cả khoá đã bỏ tính năng (`blocked_apps` vẫn đọc/ghi dù không còn áp dụng; `card_light` vẫn được đọc để suy ra `card_theme`).
- **Đọc chịu lỗi**: thiếu khoá, `null`, sai kiểu → giá trị mặc định (xem `get_str`, `get_bool`). File không phải JSON → dùng mặc định, không panic.
  Có test cho cả ba trường hợp này; giữ cho chúng xanh.
- **Ghi atomic** qua `write_atomic` (ghi `.tmp` rồi `rename`). Đừng `fs::write` thẳng vào `settings.json` hay `vocab.json`.
- `to_json` phải xuất đủ mọi khoá (kể cả khoá không dùng nữa) để bản cũ mở lại không mất gì.
- `Settings` có `Mutex` bên trong. Đọc từng trường bằng accessor (`s.native()`, `s.hotkey()`...) chứ đừng `data()` (sao chép cả struct, gồm danh sách app).

## Thêm một khoá cài đặt mới (đủ 6 bước)

1. `SettingsData`: thêm trường, kèm doc comment tiếng Việt nói rõ giá trị hợp lệ.
2. `impl Default`: đặt mặc định. Mặc định phải **giữ hành vi cũ** cho người đang dùng (ví dụ `ui_lang` mặc định `"vi"`).
3. `from_json`: đọc bằng `get_str/get_bool/...`; chuẩn hoá giá trị lạ (xem `ui_lang` qua `i18n::normalize`, `card_theme` bị chặn `min(3)`).
4. `to_json`: thêm khoá vào `json!({ ... })`.
5. `impl Settings`: thêm accessor `pub fn x(&self) -> T { self.read(|d| d.x.clone()) }`.
6. Test trong `tests/core.rs` (`settings_roundtrip_and_migration`, `card_theme_default_and_legacy`): file cũ không có khoá → mặc định;
   giá trị lạ/`null` → mặc định; ghi rồi đọc lại khớp; `accessor khớp data()`. Nếu khoá liên quan ngôn ngữ giao diện, thêm vào `tests/i18n.rs`.

Nếu có công tắc/ô chọn trong Cài đặt, xem thêm skill `win32-ui-drawing` và `i18n-ui-text`.

## Di trú theo phiên bản (`ver`)

`ver` hiện là **3**. `from_json` trả về `(dữ liệu, cần_ghi_lại)`; `Settings::new` ghi ngay khi cần di trú.
Chỉ tăng `ver` khi phải **đổi ý nghĩa** dữ liệu cũ (ví dụ `ver < 2` tắt `ibeam_only`, `ver < 3` đưa phím tắt về mặc định).
Thêm khoá mới có mặc định hợp lý thì **không** cần tăng `ver`. Tăng `ver` là quyết định hỏi người dùng trước, vì nó ghi đè lựa chọn của họ.

## Ghi đè chậm và ghi ngay

- `update(f)`: đổi rồi ghi file ngay. Hộp Cài đặt (`settings_ui.rs`) dùng cái này cho mọi lựa chọn (ngôn ngữ, giao diện thẻ, công tắc...).
- `update_deferred(f)`: đổi trong bộ nhớ ngay, ghi đĩa sau ~0,4 s và gộp các lần bấm dồn. Hiện chỉ `toggle_auto` (phím tắt bật/tắt tự dịch, `win/app.rs`) dùng: phím tắt có thể bị bấm dồn.
- `flush()` phải được gọi trước khi thoát app (`quit`, `force_quit`) để không mất thay đổi đang chờ.

## Ghi chú (`vocab.json`)

- Mỗi mục: `text`, `translation`, `source`, `ts` (mili giây). Mục mới chèn lên **đầu** danh sách. Xoá theo `ts`.
- Đọc bằng `VocabList` theo kiểu **stream từng mục** (không dựng cây `Value` cho cả file). Giữ cách này: file ghi chú có thể lớn, và Cài đặt đọc lại nhiều lần.
- Mục không phải đối tượng bị bỏ qua, khoá chữ sai kiểu coi là rỗng. File có BOM UTF-8 (có thể lặp) vẫn đọc được.
- `export_csv` ghi **có BOM** để Excel đọc đúng tiếng Việt, xuống dòng `\r\n`, thoát dấu phẩy và nháy kép (`csv()`).
- `vocab_stamp()` (giờ ghi + dung lượng) để biết file có đổi không mà khỏi đọc lại.

## Phím tắt (`hotkey.rs`)

Chuỗi dạng `"<ctrl>+<alt>+t"`, `"<alt>+1"`, `"<ctrl>+<alt>+<shift>+q"`, phím đặc biệt `"<space>"`, `"<enter>"`, `"<left>"`...
`hotkey::try_parse` trả `Option<(mod, vk)>`; sai hoặc thiếu phím chính → `None`. Mặc định: `DEFAULT_HOTKEY = "<alt>+1"` (dịch ngay),
`DEFAULT_TOGGLE_HOTKEY = "<alt>+2"` (bật/tắt tự dịch). `FORCE_QUIT = "<ctrl>+<alt>+<shift>+q"` luôn đăng ký, không đổi được.
Thêm phím đặc biệt mới: thêm vào `named()` và thêm ca vào test `hotkey_spec`.
Đăng ký thật nằm ở `win/app.rs` (`register_hotkeys`); xem skill `selection-watcher`.
