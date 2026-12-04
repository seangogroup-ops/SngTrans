# AGENTS.md — SngTrans (bản Rust)

Hướng dẫn cho coding agent (Claude Code, Codex, Cursor, Copilot...). Đọc hết file này trước khi sửa code.
Chi tiết theo từng mảng nằm ở `.agents/skills/` (xem bảng ở cuối).

## Dự án là gì

App Windows chạy ngầm ở khay hệ thống: bôi đen chữ ở bất kỳ app nào thì hiện thẻ dịch (Google Translate,
endpoint miễn phí). Một file `.exe` duy nhất, không cần runtime. Chuyển từ bản C# .NET sang Rust nên
**dung lượng exe và RAM lúc nhàn rỗi là giá trị cốt lõi** (README ghi dưới 1 MB, khoảng 740 KB ở bản thử liên kết bằng MinGW).

- Chỉ chạy trên Windows 10/11. Trên Linux/macOS chỉ biên dịch và test được phần lõi.
- Rust tối thiểu 1.80 (mã dùng `LazyLock`). Edition 2021.
- Comment, tài liệu, nhật ký trong mã đều **bằng tiếng Việt**. Viết tiếp theo cùng phong cách.

## Lệnh

| Việc | Lệnh |
|---|---|
| Chạy toàn bộ test (chạy được trên Linux/macOS/Windows) | `cargo test` (CI dùng `cargo test --release`) |
| Chạy một test | `cargo test --test core <tên_test>` (các file: `core`, `endpoint_order`, `i18n`) |
| Build exe (Windows) | `cargo build --release` hoặc bấm đúp `build.bat` → `dist\SngTrans.exe` |
| Chạy có nhật ký (Windows) | `run.bat` (tương đương `SngTrans.exe --debug`) |
| Tắt app đang chạy | `Tat-SngTrans.bat` hoặc `SngTrans.exe --quit` |

Tham số dòng lệnh của exe: `--debug`, `--settings`, `--autostart`, `--after-update`, `--quit`.
Nhật ký ghi ở `%APPDATA%\SngTrans\sngtrans.log` (xoay vòng khi quá 200 KB).

**Giới hạn môi trường của agent:** nếu bạn chạy trên Linux/macOS, `src/win/` **không biên dịch được** (bị `#[cfg(windows)]`).
`cargo test` chỉ chứng minh phần lõi. Khi sửa `src/win/`, báo rõ trong câu trả lời là "chưa build/chạy thử trên Windows",
đừng nói là đã kiểm tra xong.
Nếu cài được target Windows (`rustup target add x86_64-pc-windows-gnu`), chạy thêm `cargo check --target x86_64-pc-windows-gnu`: nó **kiểm biên dịch** cả `src/win/` ngay trên Linux/macOS
(đã thử: bắt được lỗi kiểu cố ý chèn vào `welcome.rs`). Nó chỉ chứng minh mã biên dịch được, **không** chứng minh giao diện chạy đúng.

## Kiến trúc

```
src/
  lib.rs, main.rs     main.rs chỉ gọi win::app::run() (Windows) hoặc in thông báo (nền tảng khác)
  translate.rs        LÕI: chuẩn hoá chữ, chia khúc theo hệ chữ, gọi Google (hedging), cache LRU, đoán ngôn ngữ
  settings.rs         LÕI: settings.json + vocab.json (Ghi chú) trong %APPDATA%\SngTrans
  langs.rs            LÕI: danh sách 76 ngôn ngữ, từ khoá tìm kiếm không dấu
  i18n.rs             LÕI: ngôn ngữ giao diện app (vi/en), hàm tr(vi, en)
  hotkey.rs click.rs tts_text.rs update.rs log.rs    LÕI: phần thuần, test được
  win/                CHỈ WINDOWS: mọi lời gọi hệ thống và giao diện vẽ tay
    app.rs            khay, phím tắt, nối mọi thứ, vòng lặp tin nhắn
    watcher.rs        hook chuột/phím toàn hệ thống (luồng riêng)
    native.rs         clipboard, Ctrl+C giả, registry, DPI, DWM
    http.rs           WinHTTP (TLS/proxy của hệ thống); cắm vào translate::set_fetcher
    card.rs           thẻ dịch nổi        settings_ui.rs  hộp Cài đặt     welcome.rs  màn hướng dẫn lần đầu
    popup.rs          hộp chọn ngôn ngữ, menu khay      gfx.rs  GDI/GDI+      flags.rs  cờ quốc gia vẽ bằng GDI+
    tts.rs            đọc to              updater.rs      tự cập nhật     anim.rs tips.rs ui.rs
tests/                core.rs, endpoint_order.rs, i18n.rs (mỗi file = một tiến trình riêng, xem skill testing)
docs/                 trang GitHub Pages (huong-dan.html là hướng dẫn người dùng, tiếng Việt)
.github/workflows/    build.yml: test + build + phát hành
```

Nguyên tắc tách lớp: **lõi không được `use windows::...`**. Cái gì test được trên mọi nền tảng thì để ở lõi;
lõi nhận lớp mạng qua `translate::set_fetcher` để test bằng mạng giả.

## Quy tắc bắt buộc

1. **Không thêm crate mới nếu chưa hỏi.** Hiện chỉ có `serde`, `serde_json`, `sha2`, `windows`, `embed-resource` (build).
   Từng có chuyện bỏ thư viện chuẩn hoá Unicode để giảm 110 KB. Thêm `features` cho crate `windows` cũng làm exe to ra:
   chỉ thêm khi thật cần và nói rõ lý do.
2. **Chữ hiện cho người dùng phải qua `i18n::tr("tiếng Việt", "English")`.** Không viết chữ cứng ra giao diện.
   Nhật ký (`log::info/error`) và lỗi nội bộ giữ tiếng Việt. Cẩn thận: có chuỗi lỗi bên trong được so khớp bằng chữ
   (`translate::looks_offline`, `localize_detail`); đổi chuỗi thì đổi cả chỗ so khớp.
3. **Giữ tương thích dữ liệu người dùng.** `settings.json` / `vocab.json` dùng chung định dạng với bản Python và C# cũ.
   Không đổi tên hay xoá khoá cũ; khoá thiếu hoặc sai kiểu phải về giá trị mặc định chứ không được làm hỏng cả file;
   ghi file kiểu atomic (`write_atomic`). Thêm khoá mới: xem skill `settings-compat`.
4. **Luồng và khoá.** Callback của hook (`watcher.rs`) chạy trên luồng nền: **không** vẽ/đụng cửa sổ trực tiếp,
   gọi `ui::post(...)` để chuyển về luồng giao diện. Không chặn luồng hook (chuột sẽ giật toàn hệ thống).
   Không giữ `Mutex` khi gọi mạng hoặc gọi hàm giao diện.
5. **`panic = "abort"` ở bản release**: một panic là app chết im lặng khỏi khay. Với dữ liệu từ ngoài (mạng, JSON,
   clipboard, registry, tên file) đừng `unwrap()/expect()/chỉ số mảng` trần; trả `Option/Result` hoặc dùng giá trị mặc định.
6. **`unsafe` chỉ nằm trong `src/win/`.** Mọi handle/đối tượng GDI, GDI+, WinHTTP phải được giải phóng (xem `Drop` ở `http.rs`,
   cặp `Create*/Delete*` ở `gfx.rs`, `flags.rs`). Rò handle ở app chạy cả ngày là lỗi thật.
7. **Clipboard của người dùng phải được trả về như cũ** sau khi giả Ctrl+C (`native::copy_selection`). Đừng viết đường tắt bỏ bước này.
8. **Test không được gọi mạng thật.** Dùng `translate::set_fetcher(Some(...))` với mạng giả.
9. **Không tự đổi số phiên bản.** CI ghi phiên bản vào `Cargo.toml` và `app.rc` lúc phát hành (xem skill `release-and-update`).
10. Hằng số bố cục (`BODY_W`, `PAD`, `SHRINK`, bảng màu...) nằm ở đầu từng file giao diện: sửa tại đó, đừng rải số cứng trong hàm vẽ.

## Trước khi báo "xong"

- [ ] `cargo test` xanh (nếu chạy được môi trường của bạn). Sửa lõi thì **thêm hoặc sửa test** trong `tests/`.
- [ ] Chữ mới cho người dùng đã có cả bản Việt lẫn Anh.
- [ ] Đổi hành vi người dùng thấy được thì cập nhật `README.md` và `docs/huong-dan.html` nếu có nhắc tới.
- [ ] Nếu đụng `src/win/`: nói rõ chưa chạy thử trên Windows, và liệt kê cách tự kiểm (thao tác gì, thấy gì).
- [ ] Không có crate/feature mới ngoài ý muốn; không có `target/`, `dist/`, `*.new`, `*.old` lọt vào thay đổi.

## Điều dễ nhầm

- `blocked_apps` vẫn được đọc/ghi trong `settings.json` nhưng **không còn áp dụng** (tính năng "Không dịch app này" đã bỏ). Đừng xoá khoá này.
- Mở file `.exe` thứ hai khi một bản đang chạy ở khay thì bản mới **thoát ngay**, bản cũ chỉ mở hộp Cài đặt (không hiện hướng dẫn). Màn hướng dẫn chỉ hiện khi `seen_guide` khác số phiên bản (`release-and-update`).
- Cài đặt có hai loại "ngôn ngữ" khác nhau: `native`/`foreign` (ngôn ngữ **dịch**) và `ui_lang` (ngôn ngữ **giao diện app**).
- Workflow `build.yml` còn độn exe lên 1 MB và đăng thêm `SngTrans-nhe.exe` cho bản C# cũ tự cập nhật. Đừng "dọn" nếu chưa hỏi.
- Hai mã tin nhắn `WM_APP + 1` (`ui::WM_RUN`) và `WM_APP + 2` (`WM_TRAY` trong `app.rs`) đã được dùng; chọn số khác khi thêm tin nhắn riêng.

## Skill theo mảng (đọc `SKILL.md` tương ứng trước khi làm việc trong mảng đó)

| Skill | Dùng khi |
|---|---|
| `.agents/skills/translation-engine/` | Sửa dịch: endpoint, chia khúc, cache, đoán/đảo chiều ngôn ngữ, lỗi mạng |
| `.agents/skills/settings-compat/` | Thêm/sửa khoá cài đặt, phím tắt, ghi chú (vocab), di trú dữ liệu |
| `.agents/skills/i18n-ui-text/` | Thêm/sửa chữ hiện ra giao diện, thêm ngôn ngữ giao diện |
| `.agents/skills/languages-and-flags/` | Thêm ngôn ngữ dịch, từ khoá tìm kiếm, cờ quốc gia |
| `.agents/skills/win32-ui-drawing/` | Sửa thẻ dịch, Cài đặt, popup, welcome: vẽ GDI/GDI+, DPI, màu, bố cục |
| `.agents/skills/selection-watcher/` | Sửa hook chuột/phím, bắt chữ bôi đen, clipboard, phím tắt toàn cục, luồng |
| `.agents/skills/testing/` | Viết/sửa test, mạng giả, trạng thái toàn cục, chạy trên Linux |
| `.agents/skills/size-and-memory/` | Bất kỳ thay đổi nào có thể làm exe to hoặc tốn RAM: crate, feature, cache, khởi tạo |
| `.agents/skills/release-and-update/` | CI, phát hành, số phiên bản, tự cập nhật, SHA256 |
