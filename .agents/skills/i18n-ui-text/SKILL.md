---
name: i18n-ui-text
description: Dùng khi thêm hoặc sửa bất kỳ chữ nào hiện ra cho người dùng (menu khay, hộp Cài đặt, thẻ dịch, bóng thông báo, hộp thoại lỗi, màn hướng dẫn), khi dùng i18n::tr, hoặc khi muốn thêm một ngôn ngữ giao diện mới ngoài Tiếng Việt và English. Khác với ngôn ngữ dịch (xem languages-and-flags).
---

# Chữ giao diện hai thứ tiếng (`src/i18n.rs`)

App có **hai khái niệm "ngôn ngữ" khác nhau**, đừng nhầm:

| | Khoá `settings.json` | Ý nghĩa | Nằm ở |
|---|---|---|---|
| Ngôn ngữ **dịch** | `native`, `foreign` | chữ bôi đen dịch từ/sang thứ tiếng nào | `langs.rs` (76 ngôn ngữ) |
| Ngôn ngữ **giao diện** | `ui_lang` | menu, Cài đặt, thông báo của app hiện bằng tiếng gì | `i18n.rs` (`vi`, `en`) |

## Cách viết chữ hiện ra

```rust
use crate::i18n::tr;

balloon("SngTrans", tr("Bạn đang dùng bản mới nhất.", "You're on the latest version."), false);
```

- `tr(vi, en)` nhận `&'static str`, tức **chỉ nhận chuỗi hằng**. Chữ có tham số thì có hai cách đã dùng trong mã, đừng `format!` rồi mới `tr`:
  - Ghép phần hằng bên ngoài: `format!("{} ({})", tr("Không dịch được", "Translation failed"), chi_tiet)` (`translate::friendly_error`).
  - Cả câu có tham số, thứ tự từ hai thứ tiếng khác nhau: `if i18n::is_en() { format!("The shortcut {} is in use...", k) } else { format!("Phím tắt {} đang bị...", k) }`
    (`register_hotkeys` trong `app.rs`). Ưu tiên cách này khi câu dài, để câu tiếng Anh không bị gượng theo trật tự tiếng Việt.
- Luôn viết **cả hai bản cùng lúc**. Bản tiếng Việt viết có dấu đầy đủ; bản tiếng Anh ngắn, tự nhiên, không còn dấu tiếng Việt nào.
- Ngôn ngữ hiện tại là biến toàn cục (`AtomicU8`). `i18n::set()` được gọi lúc khởi động (`app.rs`, hai chỗ: đọc nhanh `read_ui_lang()` trước khi nạp cài đặt, rồi `settings.ui_lang()`)
  và ngay khi người dùng đổi trong Cài đặt (`settings_ui.rs`). Vì vậy chữ vẽ ở lần vẽ kế tiếp đã là ngôn ngữ mới; **đừng cache chuỗi đã dịch** trong biến tĩnh.

## Cái gì KHÔNG dịch

- Nhật ký `log::info/error` và thông điệp lỗi nội bộ: giữ **tiếng Việt** (chữ cho người làm app đọc).
- Chuỗi lỗi mà mã so khớp bằng chữ (`translate::looks_offline`, `localize_detail`): bên trong vẫn tiếng Việt cố định; chỉ phần hiện ra màn hình mới được dịch qua `friendly_error`.
  Thêm lỗi nội bộ mới có thể hiện cho người dùng thì thêm một nhánh vào `localize_detail`.
- Tên ngôn ngữ trong hộp chọn (`langs::name`): luôn viết bằng chính ngôn ngữ đó (`日本語`, `Français`...), không đi qua `tr`.
- `docs/huong-dan.html` hiện **chưa có bản tiếng Anh** (README ghi rõ). Đừng giả vờ là đã dịch.

## Danh sách việc khi thêm chữ mới

1. Tìm `tr(` gần đó để theo đúng giọng văn (xưng hô, dấu câu, chữ hoa).
2. Chữ có thể dài hơn trong một thứ tiếng: kiểm tra chỗ chứa chữ (nút, hàng Cài đặt, thẻ) có đủ rộng cho **cả hai bản**. Hàm đo: `gfx::measure`, `gfx::fit_lines`.
3. Nếu là thông báo lỗi người dùng thấy, thêm ca vào `tests/i18n.rs` (nó kiểm bản tiếng Anh không lẫn ký tự tiếng Việt có dấu).
4. `tests/i18n.rs` đổi ngôn ngữ toàn cục nên nằm file riêng và gom vào **một** hàm test; thêm kiểm tra vào hàm `ui_language_end_to_end`, đừng tạo hàm `#[test]` song song.

## Thêm một ngôn ngữ giao diện mới (ví dụ `fr`)

Việc này **lớn hơn** vẻ ngoài, hãy hỏi lại người dùng trước. Tóm tắt các điểm chạm (từ doc comment đầu `i18n.rs`):

1. Thêm biến thể vào `enum Ui`, dòng vào `ALL`, sửa `code()` và `from_code()`.
2. `tr(vi, en)` chỉ có hai tham số: phải đổi sang dạng bảng tra hoặc thêm tham số ở **mọi chỗ gọi** (hiện có khoảng 90 chỗ gọi `tr("..."`, phần lớn ở `settings_ui.rs`).
3. `AtomicU8` + `as u8` giả định ít biến thể; kiểm tra lại.
4. Cập nhật công tắc "Tiếng Việt | English" ở `settings_ui.rs` (đang là công tắc hai trạng thái, không phải danh sách).
5. Cập nhật `tests/i18n.rs` (có assert `i18n::ALL` đúng bằng `["vi", "en"]`).
