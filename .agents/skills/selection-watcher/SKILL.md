---
name: selection-watcher
description: Dùng khi sửa cách app bắt chữ bôi đen ở app khác - hook chuột/bàn phím toàn hệ thống (src/win/watcher.rs), nhận ra kéo/nhấp đúp (src/click.rs), giả Ctrl+C và khôi phục clipboard (src/win/native.rs), phím tắt toàn cục RegisterHotKey và luồng (ui::post) trong src/win/app.rs. Đây là phần dễ làm giật chuột hoặc hỏng clipboard của người dùng nhất.
---

# Bắt chữ bôi đen (`watcher.rs`, `click.rs`, `native.rs`, `app.rs`)

Cách app biết người dùng vừa bôi đen chữ **ở app khác** mà không có API nào cho việc đó: nghe chuột, rồi giả Ctrl+C, đọc clipboard, trả clipboard về như cũ.
`src/win/*` **chỉ biên dịch trên Windows**: nếu bạn đang ở Linux/macOS, báo rõ là chưa chạy thử.

## Luồng

```
luồng "SngTrans.Hooks" (vòng lặp tin nhắn riêng)        luồng giao diện (app.rs)
  WH_MOUSE_LL  mouse_proc -> on_left()
     nhấn:  ghi press_in_card; bấm ngoài thẻ (và thẻ chưa ghim) -> cb.outside_click
     nhả:   ClickDetector.release() -> Drag | Multi | None
            có cử chỉ + không phải bấm trong thẻ + auto đang bật
            -> translate::prewarm() rồi schedule_capture("auto", 60 ms)
  WH_KEYBOARD_LL key_proc: chỉ nhận Esc -> cb.escape
                                  schedule_capture -> thread -> capture(mode)
                                     bỏ qua nếu: cửa sổ chính là app này / lớp cửa sổ console (BLOCK_CLASSES)
                                                 / ibeam_only mà con trỏ không phải chữ I / đang giữ Ctrl-Shift-Alt (chế độ auto)
                                     native::copy_selection(500)  (giả Ctrl+C, đọc, khôi phục clipboard)
                                     cắt tối đa MAX_CHARS = 1500 ký tự
                                     cb.text_selected(text, exe) ------> ui::post(...) -> on_selected -> run_translate
```

`click.rs` (**phần thuần, có test `click_detector`**): kéo ≥ 8 px là `Drag`; hai lần nhả cách ≤ 450 ms và ≤ 6 px là `Multi` (nhấp đúp/ba).

Phím tắt (`Alt+1` dịch ngay, `Alt+2` bật/tắt tự dịch, `Ctrl+Alt+Shift+Q` tắt hẳn) **không** đi qua hook: `RegisterHotKey` ở `app.rs`
(`HK_TRANSLATE=1`, `HK_TOGGLE=2`, `HK_QUIT=3`), tin nhắn `WM_HOTKEY` về luồng giao diện, rồi `watcher::trigger_hotkey()` mở một luồng gọi `capture(.., "hotkey")`.
Chế độ hotkey chờ người dùng nhả phím bổ trợ tối đa 1000 ms (`wait_modifiers_released`) thay vì bỏ qua.

## Quy tắc cho luồng hook

1. **Hàm hook phải trả về thật nhanh** rồi gọi `CallNextHookEx`. Hook mức thấp chạy trong đường nhập liệu của cả hệ thống: chậm là cả chuột/bàn phím giật, và Windows có thể tự gỡ hook nếu nó quá chậm.
   Mọi việc nặng (đợi, clipboard, mạng) làm ở luồng khác: `schedule_capture` đã `thread::spawn` cho việc đó.
2. **Chỉ xử lý đúng sự kiện cần** (hiện chỉ `WM_LBUTTONDOWN/UP` và phím `0x1B`). Đừng thêm `println!`/ghi file đồng bộ trong hàm hook; `log::info` chỉ được gọi ở chỗ đã nằm ngoài đường nóng (như trong `on_left` sau khi có cử chỉ).
3. **Callback chạy trên luồng nền.** Callback trong `Callbacks` phải tự chuyển về luồng giao diện bằng `ui::post(...)` (xem `app.rs`: `text_selected`, `outside_click`, `escape`). Không vẽ, không đụng `HWND` của thẻ/Cài đặt trực tiếp từ đó.
4. **Trạng thái dùng chung** giữa hook và giao diện (`CardProbe`: `open`, `popup`, `pinned`, `hwnd`) chỉ gồm các giá trị `Atomic*`, đọc không cần khoá. Muốn cho hook biết thêm gì thì thêm một `Atomic*` vào đó, đừng đưa `Mutex` vào đường hook.
5. **Chống chạy chồng**: `busy` (CAS) + guard `Done` (RAII) để một lần lấy chữ chưa xong thì lần sau bị bỏ; `pending` là số thứ tự: đặt lịch mới thì lịch cũ tự huỷ (bôi đen liên tiếp chỉ dịch lần cuối). Giữ cả hai cơ chế khi sửa.
6. Cài hook có thể mất vài giây lúc máy vừa đăng nhập: `watcher::start` **không chờ**. Đừng thêm bước chờ hook cài xong ở luồng giao diện.
7. Đang đổi phím tắt trong Cài đặt thì `set_hotkey_paused(true)` để ô nhận phím không kích hoạt dịch.

## Clipboard: bất khả xâm phạm

`native::copy_selection`: chụp `clipboard_snapshot()` → ghi số thứ tự (`GetClipboardSequenceNumber`) → `send_ctrl_c()` → thăm dò mỗi 10 ms đến hết `timeout_ms` →
khi số thứ tự đổi, chờ thêm 30 ms cho app ghi xong → đọc chữ → `clipboard_restore(snapshot)`.

- **Luôn thử khôi phục** clipboard cũ sau khi lấy chữ; không có đường tắt nào bỏ bước này. Phạm vi thật của bản sao lưu (đừng nói quá):
  chỉ các định dạng nằm trong bộ nhớ `HGLOBAL` (`safe_std_format`: chữ, DIB, danh sách file, ... cộng mọi định dạng đăng ký `>= 0xC000` như HTML, RTF),
  tổng tối đa `MAX_BACKUP` = 24 MB. Clipboard lớn hơn thì `clipboard_snapshot()` trả `None` và **không khôi phục được**. Đó là giới hạn hiện có; đừng làm nó tệ hơn,
  và đừng thêm định dạng dạng handle GDI (bitmap, palette) vào bản sao lưu nếu chưa có cách chép an toàn.
- `send_ctrl_c` xử lý riêng trường hợp **Alt đang giữ** (hay gặp khi bấm dồn `Alt+1`): chèn phím trống `0xE8` rồi nhả Alt giả trước khi gửi Ctrl+C. Nếu không, app nhận `Ctrl+Alt+C` (không chép được) hoặc Windows bật thanh menu của app. Đừng "đơn giản hoá" đoạn này.
- Cửa sổ dòng lệnh (`ConsoleWindowClass`, `CASCADIA_HOSTING_WINDOW_CLASS`, `mintty`, `VirtualConsoleClass`, `PuTTY`) bị bỏ qua vì Ctrl+C ở đó là **ngắt chương trình**. Thêm lớp cửa sổ cùng kiểu thì thêm vào `BLOCK_CLASSES`.
- Tính năng "Không dịch app này" / `blocked_apps` đã bị bỏ; **đừng** nối `blocked_apps` lại vào `capture` mà không hỏi.

## Gỡ lỗi

- `run.bat` hoặc `SngTrans.exe --debug` in nhật ký ra cửa sổ lệnh (`native::attach_parent_console`); file nhật ký ở `%APPDATA%\SngTrans\sngtrans.log`.
- Các dòng nhật ký chính: `phát hiện bôi đen (...)`, `bỏ qua: ...` (nói rõ lý do), `lấy chữ từ <exe>: N ký tự`. Thêm nhánh bỏ qua mới thì ghi một dòng `bỏ qua: <lý do>` cùng kiểu.
- App chạy ở `windows_subsystem = "windows"` (không có console): `println!` không hiện đâu cả. Dùng `log::info`.
- Chỉ cho phép một bản chạy (mutex `Local\SngTrans.SingleInstance`); mở lần hai thì đánh thức bản đầu qua event `Local\SngTrans.ShowSettings`.
  Khi thử bản mới phải tắt bản cũ (`Tat-SngTrans.bat`, hoặc `build.bat`/`run.bat` đã tự `taskkill`), nếu không exe bị khoá.
