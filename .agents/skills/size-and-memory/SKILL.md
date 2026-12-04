---
name: size-and-memory
description: Dùng khi một thay đổi có thể làm exe to hơn hoặc app tốn RAM hơn khi nhàn rỗi - thêm crate, thêm features của crate windows, sửa profile release trong Cargo.toml, thêm bộ nhớ đệm hoặc khởi tạo mới lúc khởi động, dùng format!/clone trong đường nóng, hoặc khi người dùng nói "tối ưu", "nhẹ hơn", "ít RAM hơn", "exe nhỏ hơn".
---

# Giữ app nhỏ và nhẹ

Lý do dự án tồn tại ở dạng Rust là **exe nhỏ (~740 KB bản thử liên kết bằng MinGW, README ghi "dưới 1 MB"), không cần runtime, RAM nhàn rỗi thấp**.
Một tính năng làm hỏng ba điều này thì phải được hỏi lại người dùng, dù nó chạy đúng.

## Đừng bịa số đo

- README ghi rõ **số RAM thực tế chưa đo** và "tốc độ dịch gần như không đổi" so với bản C# (thời gian chờ chủ yếu do mạng tới Google).
- Bạn thường **không đo được** dung lượng exe hay RAM (đặc biệt ngoài Windows). Đừng viết "đã giảm 20%" hay "nhanh hơn". Nói điều bạn biết chắc (đã bỏ gì, bỏ bao nhiêu dòng/crate, chỗ nào hết cấp phát) và cách người dùng tự đo:
  kích thước `target\release\SngTrans.exe`, và cột Working Set / Private Bytes của `SngTrans.exe` trong Task Manager sau khi app nhàn rỗi vài phút.

## Cấu hình sẵn có (đừng nới lỏng khi chưa hỏi)

`Cargo.toml` → `[profile.release]`: `opt-level = "z"` (ưu tiên nhỏ), `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.
`.cargo/config.toml`: bản MSVC liên kết CRT tĩnh (`+crt-static`) để máy sạch không cần "Visual C++ Redistributable". Đổi sang `opt-level = 3` hay bỏ `panic = "abort"` là làm exe to hơn; đừng làm để "cho nhanh".

## Số đo thật đã có (build MinGW `x86_64-pc-windows-gnu`, rustc 1.100.1; số tuyệt đối khác bản MSVC của CI, chỉ so sánh tương đối)

| Thử | Kích thước `SngTrans.exe` |
|---|---|
| `opt-level = "z"` (đang dùng) | 833.536 byte |
| `opt-level = "s"` | 905.216 byte (+8,6%) |
| `opt-level = 3` | 1.104.896 byte (+32,5%) |
| thay `std::process::Command` bằng `CreateProcessW` trực tiếp (`updater::spawn_after_update`) | 785.920 byte (**−47.616 byte, −5,7%**) |

- **Giữ `opt-level = "z"`**: đã đo, là mức nhỏ nhất.
- **Đừng dùng `std::process::Command`** (hay `std::net`, `std::fs::read_dir` đệ quy... những API "tiện" kéo cả bộ máy lớn) cho việc app chỉ làm một lần. Bộ máy của `Command` riêng đã tốn ~47 KB. Cách kiểm: `cargo build --release` rồi so kích thước trước/sau, hoặc build với `CARGO_PROFILE_RELEASE_STRIP=false` và `x86_64-w64-mingw32-nm -S --size-sort -C SngTrans.exe`. Chú ý: cột kích thước của `nm` cho **ký hiệu dữ liệu** (`static`, bảng tra) không đáng tin; chỉ tin cột của hàm (loại `T`).
- **Còn lại (chưa xử lý được trên Rust ổn định)**: mã in backtrace của thư viện chuẩn (`gimli`, `addr2line`, `rustc_demangle`, `DisplayBacktrace`) chiếm khoảng 70–80 KB dù đã `panic = "abort"` và có `panic::set_hook`. Chỉ loại được bằng `-Zbuild-std` với `panic_immediate_abort` (cần Rust nightly, sửa workflow). Mình chưa thử nên chưa có số đo.
- `clippy` (`cargo clippy --target x86_64-pc-windows-gnu`) hiện báo 24 cảnh báo ở thư viện, đều về kiểu cách (hàm nhiều tham số `too_many_arguments`, kiểu phức tạp, `PCWSTR(1 as *const u16)` cố ý cho `MAKEINTRESOURCE`); **không có cảnh báo nhóm `perf`**.

## Phụ thuộc

Hiện có đúng: `serde`, `serde_json`, `sha2`, `windows` (chỉ trên Windows, với danh sách `features` khai báo tay), và `embed-resource` (chỉ lúc build).

- **Thêm crate = cần hỏi trước.** Trả lời kèm: nó thêm bao nhiêu (ước lượng), có cách làm bằng vài chục dòng không, có crate nào đã có làm được không.
  Tiền lệ trong mã: bỏ thư viện chuẩn hoá Unicode (−110 KB) bằng bảng bỏ dấu `FOLD` tự viết trong `langs.rs`; tự viết `translate::escape` (mã hoá URL) thay vì `format!` từng byte (nhanh hơn 5–7 lần theo README); dùng **WinHTTP có sẵn của Windows** thay vì thư viện HTTP/TLS riêng.
- **Thêm `features` cho crate `windows` cũng làm exe to hơn.** Chỉ thêm đúng feature module chứa hàm bạn gọi. Khi thêm, nói rõ trong câu trả lời, và nhớ danh sách này nằm trong `Cargo.toml` (không có `features = ["full"]`; đừng đổi sang đó).
- `serde` khai báo riêng chỉ để đọc/ghi ghi chú từng mục (`settings.rs`), không thêm `derive`.
- `Cargo.lock` được commit; thêm/nâng crate thì cập nhật nó cùng lúc.

## RAM nhàn rỗi

Những cơ chế đang có; **giữ nguyên tinh thần** khi thêm tính năng:

1. **Khởi tạo lười.** GDI+ (`gfx::init_gdiplus`, `Once`), cửa sổ chú thích, giọng đọc (`tts.rs`), WinHTTP session, bộ cập nhật: chỉ dựng ở lần dùng đầu. Đừng thêm khởi tạo nặng vào `run_app` (lúc khởi động).
2. **Thu hồi bộ nhớ định kỳ** (`native::trim_memory`, hai bước: `HeapOptimizeResources` rồi thu gọn Working Set): lần đầu 30 s sau khi mở (`T_TRIM`), 4 s sau khi đóng thẻ/Cài đặt, rồi mỗi 90 s khi không dùng (`T_IDLE`, bỏ qua nếu thẻ/Cài đặt đang mở). Tính năng mới tạo nhiều bộ nhớ tạm thì gọi `trim_memory()` sau khi xong (như `tts.rs`).
3. **Cache có trần**: bản dịch LRU 200 mục (`CACHE_MAX`), văn bản > 2000 byte không đệm (`CACHE_TEXT_MAX`) vì đệm 200 đoạn dài có thể giữ hàng chục MB. Cache mới nào cũng phải có **trần cứng** cả về số mục lẫn kích thước mỗi mục.
4. **Đọc từng mục, không dựng cây**: ghi chú (`VocabList` visitor) đọc/ghi thẳng, không tạo `serde_json::Value` cho cả file (cây nặng gấp mấy lần file). Dùng cách này cho mọi file dữ liệu có thể lớn lên.
5. **Hạn chế cấp phát ở đường nóng** (vẽ lại liên tục, hook): tra phông bằng khoá `&'static str`; `langs::name_ref` không cấp phát; cờ vẽ một lần thành ảnh rồi chép (`flags::cached`); khoá cache dựng một lần đúng dung lượng, không `format!`; accessor của `Settings` chỉ sao chép đúng trường cần, không `data()`.
6. **Luồng**: dịch đoạn dài chia cho tối đa 4 luồng (`CHUNK_PARALLEL`, một luồng là chính luồng gọi) và có cổng chung `CHUNK_GATE`. Đừng `thread::spawn` một luồng mỗi khúc/mỗi sự kiện chuột. Hiện chỉ có hai luồng thường trực (luồng hook `SngTrans.Hooks`, và luồng chờ sự kiện "mở Cài đặt" khi bản thứ hai được bấm mở, ở `app.rs`); các luồng còn lại là luồng ngắn rồi tự kết thúc. Thêm luồng thường trực mới phải có lý do.

## Số đo RAM của phần lõi (bộ cấp phát có đếm byte, Linux, bản release)

| Tình huống | Giữ lại | Đỉnh tạm thời |
|---|---|---|
| đọc ghi chú: 300 / 2.000 / 10.000 mục | 70 KB / 361 KB / 2,3 MB | 123 KB / 720 KB / 4,1 MB (= nội dung file + danh sách đã phân tích) |
| 150 mục hiển thị ở trang Ghi chú | 27 KB | |
| bộ nhớ đệm dịch đầy 200 mục, mỗi mục ~1,8 KB | 556 KB | 585 KB |

- Kết luận (suy luận, chưa đo trên Windows): phần RAM do mã app tự quản lý là nhỏ. Con số Task Manager lúc nhàn rỗi chủ yếu đến từ DLL hệ thống, TLS/WinHTTP, GDI+; những thứ đó chỉ giảm được bằng khởi tạo lười và `trim_memory` như đã có.
- Đã làm theo số đo: hộp Cài đặt (`settings_ui.rs`) **chỉ giữ `vocab_total` + tối đa 150 mục đang hiển thị**, không giữ cả danh sách (tiết kiệm tới 2,3 MB khi có 10.000 ghi chú và hộp còn mở), và **không đọc file ghi chú khi mở trang khác** (trước đó mở Cài đặt ở trang nào cũng phân tích cả file, ở trang Ghi chú còn phân tích hai lần).
- Cách đo: file test tạm có `#[global_allocator]` bọc `System` đếm `alloc/dealloc/realloc` (giữ lại = hiệu số trước/sau; đỉnh = `fetch_max`). **Đừng commit** file này: `add_vocab` ghi lại cả file mỗi lần gọi nên nạp 10.000 mục mất ~2 phút.
- Đã cân nhắc và **không** làm: giảm `MAX_BACKUP` (24 MB) của clipboard (nhỏ đi thì clipboard lớn không còn được khôi phục, mất dữ liệu người dùng); giảm `CACHE_MAX` (chỉ ~556 KB ở mức đầy, đổi lấy dịch lại chậm hơn); gọi `GdiplusShutdown` khi rảnh (rủi ro cao, chưa đo lợi ích).

## Danh sách kiểm khi thay đổi

- [ ] Có thêm crate hoặc feature `windows` không? Nếu có: đã nói rõ và hỏi?
- [ ] Có khởi tạo mới ở khởi động không? Có thể làm lười được không?
- [ ] Cấu trúc dữ liệu mới có trần kích thước không? Có thể tăng không giới hạn theo thời gian chạy (log, cache, danh sách)? Nhật ký đã xoay vòng ở 200 KB (`log.rs`); bám theo mẫu đó.
- [ ] Có clone `String`/`Vec` lớn hoặc `format!` trong vòng lặp/đường nóng không?
- [ ] Có giữ handle/bitmap GDI sau khi dùng xong không? (xem `win32-ui-drawing`)
- [ ] Câu trả lời không có số đo nào mà bạn chưa đo.
