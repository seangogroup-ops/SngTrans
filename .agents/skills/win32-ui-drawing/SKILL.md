---
name: win32-ui-drawing
description: Dùng khi sửa giao diện vẽ tay ở src/win/ - thẻ dịch (card.rs), hộp Cài đặt (settings_ui.rs), màn hướng dẫn (welcome.rs), hộp chọn ngôn ngữ và menu khay (popup.rs), chú thích (tips.rs), hoạt ảnh (anim.rs), cùng gfx.rs (GDI/GDI+). Bao gồm bảng màu bốn giao diện, đổi bố cục/kích thước, DPI, đổ bóng đệm kép, rò handle GDI, cửa sổ không giành focus.
---

# Giao diện vẽ tay (GDI + GDI+) ở `src/win/`

Toàn bộ giao diện **không dùng control có sẵn** (trừ ô gõ tìm kiếm là `EDIT` thật). Mỗi cửa sổ tự vẽ trong `WM_PAINT`.
Lý do: khởi động tức thì, exe nhỏ, RAM nhàn rỗi thấp. Đừng thay bằng WinForms/WPF/WebView/crate GUI.
**Chỉ biên dịch trên Windows**: nếu bạn đang ở Linux/macOS, nói rõ là chưa chạy thử, và liệt kê cho người dùng cách tự xem (mở thẻ bằng cách nào, thấy gì).

## Quy ước vẽ

1. **Mọi `WM_PAINT` đi qua `gfx::paint_buffered(hwnd, |hdc, w, h| { ... })`**: vẽ vào bitmap đệm rồi `BitBlt` một lần (không nhấp nháy). Đây là chỗ đệm kép **duy nhất**; đừng viết thêm một cái nữa.
2. Chữ vẽ bằng GDI (`gfx::draw_text`, `gfx::measure`, `gfx::fit_lines`); hình bo góc khử răng cưa bằng GDI+ (`fill_round`, `stroke_round`, `fill_ellipse`, `fill_round_gradient`...). Vẽ GDI+ phải qua `with_graphics`/`paint_buffered` (có đối tượng `Graphics` dùng chung cả lượt vẽ và vùng cắt `push_clip/pop_clip`).
3. Màu viết `0xRRGGBB`. `gfx::colorref()` đổi sang `COLORREF` của GDI; `gfx::bgr()` cho DWM; `gfx::mix(a, b, t)` trộn hai màu. **Đừng** viết `COLORREF(0x...)` thẳng (GDI là BBGGRR, dễ đảo màu).
4. **Phông**: `gfx::ui(px, bold, italic)` (Segoe UI) và `gfx::icon(px)` (Segoe MDL2 Assets, các ký tự `\u{E718}`... như `G_PIN`, `G_COPY`). Phông được cache theo khoá `(&'static str, px, weight, italic)` trong thread-local: tên phông phải là `&'static str`; không tự `CreateFontW` rải rác.
5. **Rò handle là lỗi thật** (app chạy cả ngày): mỗi `CreateSolidBrush/CreateCompatibleBitmap/CreateCompatibleDC/GdipCreate*` phải có `DeleteObject/DeleteDC/GdipDelete*` tương ứng, kể cả nhánh lỗi sớm. Mẫu chuẩn: `fill_rect`, `paint_buffered`, `fill_round` trong `gfx.rs`.
6. GDI+ khởi tạo **lười** (`gfx::init_gdiplus`, `Once`) ở lần hiện thẻ đầu tiên; cửa sổ chú thích (tooltip) cũng dựng lười. Đừng khởi tạo chúng lúc khởi động (xem skill `size-and-memory`).

## DPI và kích thước

- Số đo bố cục khai báo bằng **đơn vị 96 dpi** ở đầu mỗi file (`card.rs`: `BODY_W=360`, `PAD=14`, `BTN=32`, `GAP=6`, `SECTION=16`, `CARD_R=8`, `SHRINK=0.8`...), rồi nhân tỉ lệ lúc vẽ.
  Thẻ: `scale = native::dpi_at(x, y) / 96 * SHRINK` (DPI của **màn hình nơi thẻ hiện**, không phải màn hình chính), và `c.px(v)` đổi đơn vị 96 dpi ra pixel.
- Muốn đổi cỡ/khoảng cách: **sửa hằng số ở đầu file**, không rải số cứng trong hàm vẽ. Thẻ có `SHRINK = 0.8` (nhỏ hơn mẫu 20%); đặt `1.0` để to bằng ảnh mẫu.
- Khung chờ (skeleton) lấy số đo từ ảnh mẫu 825 × 305 qua `SK_SHAPES` và `SK_K`; rộng đúng bằng `BODY_W` để khi có bản dịch thẻ không nhảy ngang. Giữ ràng buộc này.
- `app.manifest` khai báo DPI PerMonitorV2; `native::dpi_of_window` / `dpi_at` / `work_area_at` để đặt cửa sổ trong vùng làm việc của đúng màn hình.

## Bốn giao diện thẻ dịch

`card_theme`: **0 tối, 1 sáng, 2 tím (mặc định, `DEFAULT_CARD_THEME`), 3 xanh đêm**. Bảng màu `Pal` có 25 trường; bốn bản `DARK`, `LIGHT`, `PURPLE`, `NAVY` ở đầu `card.rs`, chọn bằng `pal_for(theme)`.
Thêm một màu vào `Pal` thì phải điền **cả bốn bản**. `popup.rs` (hộp chọn ngôn ngữ, menu khay) có `struct Theme` **riêng** với đủ bốn bản `DARK`, `PURPLE`, `NAVY`, `LIGHT`: đổi màu giao diện nào ở `card.rs` thì xem bản cùng tên ở `popup.rs` để hai nơi không lệch nhau. Hộp Cài đặt có nền sáng riêng (kiểu Windows 11), không theo `card_theme`.
Giao diện chỉ áp dụng từ lần hiện thẻ kế tiếp, không cần vẽ lại thẻ đang mở.

## Cửa sổ nổi không giành focus

Thẻ dịch: `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, hiện bằng `SW_SHOWNOACTIVATE`, `WM_MOUSEACTIVATE` trả `MA_NOACTIVATE` (3), đặt vị trí bằng `SWP_NOACTIVATE`.
**Đừng gọi `SetFocus`/`SetForegroundWindow`/`ShowWindow(SW_SHOW)` cho thẻ**: nó giành focus của app người dùng đang bôi đen và làm mất vùng chọn.
Cửa sổ khác (Cài đặt, màn hướng dẫn) thì được kích hoạt bình thường (`native::force_foreground`).

## Hoạt ảnh (`anim.rs`)

Mở = mờ dần + trượt nhẹ; đóng = chụp cửa sổ vào một "bóng" phân lớp rồi huỷ cửa sổ thật ngay, bóng mờ dần. Nhờ vậy mã gọi không đổi. Hoạt ảnh tính theo **thời gian thật**, `FRAME_MS = 15` (xem comment về nhịp `SetTimer`).
Tắt "Animation effects" trong Windows thì quay về hiện/đóng tức thì: giữ nhánh đó. Mọi `SetTimer` phải có `KillTimer` ở mọi đường thoát (`T_ANIM`, `T_SKEL`, `T_COPY` trong `card.rs`).

## Việc thường gặp

- **Thêm công tắc/hàng vào Cài đặt**: `settings_ui.rs` (vẽ + xử lý nhấp), khoá mới theo skill `settings-compat`, chữ theo skill `i18n-ui-text` (đủ hai ngôn ngữ, kiểm bề rộng cả hai bản).
- **Thêm nút vào thẻ**: thêm hằng số đo + ký tự biểu tượng, vào hàm bố cục và `paint_*`, vùng bấm (hit-test) và chú thích `tips.rs`. Mọi nút tròn đường kính `BTN`, cách nhau `GAP`.
- **Vẽ chậm/giật**: kiểm tra có đang tạo phông, bitmap hay đối tượng GDI+ mới trong mỗi lần vẽ không; có thì chuyển sang cache (như `flags::cached`, `FONTS`).
- Cờ quốc gia: skill `languages-and-flags`.
- Màn hướng dẫn lần đầu (`welcome.rs`): MỘT thẻ trắng bo góc ~660 × 350 px ở 100%; hiện một lần cho mỗi phiên bản (so `seen_guide` với `Version::short()`); Enter/Space/Esc đều đóng. Số đo ở đầu file.
- Cập nhật README (mục "Giao diện thẻ dịch") và `docs/huong-dan.html` khi đổi thứ người dùng nhìn thấy.
