---
name: testing
description: Dùng khi viết, sửa hoặc chạy test của SngTrans trong tests/ (core.rs, endpoint_order.rs, i18n.rs), khi cần mạng giả cho translate::set_fetcher, khi test bị chạy song song làm nhau hỏng do trạng thái toàn cục, hoặc khi tách logic khỏi src/win/ để test được trên Linux/macOS.
---

# Kiểm thử

```
cargo test                          # tất cả (cả Linux/macOS/Windows)
cargo test --release                # giống CI (.github/workflows/build.yml)
cargo test --test core settings     # một file test, lọc theo tên
cargo test --test endpoint_order
cargo test --test i18n
```

Test chỉ phủ **phần lõi** (`src/*.rs` ngoài `win/`). `src/win/` không có test và không biên dịch ngoài Windows. Cách giữ thế mạnh này: logic thuần (so khớp, tính toán, phân tích) **tách ra lõi** và test ở đó
(`click.rs`, `hotkey.rs`, `tts_text.rs`, `update.rs` là kết quả của việc tách như vậy); còn `win/` chỉ giữ phần gọi hệ thống.

## Vì sao có ba file test

Mỗi file trong `tests/` là **một tiến trình riêng**; trong một file, các hàm `#[test]` chạy **song song** bằng nhiều luồng. Trạng thái toàn cục của lõi dùng chung trong một tiến trình:

| Trạng thái toàn cục | Nơi | Hệ quả |
|---|---|---|
| mạng giả `FETCHER`, bộ nhớ đệm `CACHE`, độ trễ/nghỉ endpoint `LATENCY`, `COOL_UNTIL` | `translate.rs` | mọi kiểm tra có mạng giả nằm **chung một hàm test** (`translate_with_fake_network` trong `core.rs`, `endpoints_and_chunks` trong `endpoint_order.rs`) và chạy tuần tự |
| ngôn ngữ giao diện hiện tại | `i18n.rs` | đổi sang English sẽ làm hỏng test khác đang so chữ tiếng Việt → nằm file riêng `tests/i18n.rs`, gom vào một hàm `ui_language_end_to_end` |
| biến môi trường `APPDATA` (test `read_ui_lang`) | `std::env::set_var` | cũng nằm trong hàm i18n ở trên |

**Quy tắc:** muốn thêm kiểm tra đụng trạng thái toàn cục → thêm **bước** vào hàm tuần tự sẵn có (ngăn bước bằng `translate::clear_cache()` và `translate::reset_network()`),
hoặc tạo **file test mới** nếu cần cô lập tiến trình. **Đừng** thêm một `#[test]` thứ hai dùng `set_fetcher` ở cùng file: nó sẽ chạy song song và làm cả hai hỏng một cách ngẫu nhiên.
Cuối hàm phải trả trạng thái về như cũ (`translate::set_fetcher(None)`, `i18n::set("vi")`).

## Mạng giả

```rust
use sngtrans::translate::{self, TrError};
use std::sync::Arc;

translate::set_fetcher(Some(Arc::new(|url: &str| {
    // url có dạng https://<host>/translate_a/single?...&q=<chữ đã mã hoá %XX>
    Ok(br#"[[["xin chào","hello"]],null,"en"]"#.to_vec())      // phản hồi thành công kiểu Google
    // Err(TrError::RateLimited(0.0))          // HTTP 429
    // Err(TrError::Network("dns".into()))     // đứt mạng
    // Err(TrError::Other("HTTP 403".into()))  // endpoint hỏng
})));
translate::reset_network();
translate::clear_cache();
```

- Kiểu `translate::Fetcher` = `dyn Fn(&str) -> Result<Vec<u8>, TrError> + Send + Sync`. Trả về **thân phản hồi** (bytes JSON), không phải đối tượng HTTP.
- Có sẵn hai trợ giúp đáng chép: `echo_net(&calls)` trong `endpoint_order.rs` (dội lại đúng chữ gửi đi, ghi lại mọi lần gọi, để kiểm khâu ghép khúc) cùng `unescape` (giải mã `%XX`, có ở cả hai file) và `query_param` (lấy `q=` từ URL, trong `core.rs`).
- Muốn đếm số lần gọi mạng hay host nào được thử đầu tiên: ghi vào một `Arc<Mutex<Vec<String>>>` bên trong closure (xem `host(url)`).
- **Lõi không tự gọi mạng.** Chưa `set_fetcher` thì mọi lần dịch trả `TrError::Network("không kết nối được")`; mạng thật chỉ được cắm ở `win/http.rs` lúc app khởi động. Test không thể vô tình ra Internet và **đừng thêm đường nào làm điều đó**.
- Test về thời gian (hedging 600 ms, nghỉ 20 s) dùng `std::thread::sleep` ngắn và so khớp rộng; đừng viết khẳng định mili-giây chặt, sẽ chập chờn trên máy CI chậm.

## Test dùng đĩa

Dùng thư mục tạm riêng cho từng test, tên có `std::process::id()`, dọn đầu và cuối:

```rust
let dir = std::env::temp_dir().join(format!("sngtrans_test_{}", std::process::id()));
let _ = std::fs::remove_dir_all(&dir);
std::fs::create_dir_all(&dir).unwrap();
let s = Settings::new(Some(&dir));   // truyền thư mục, không dùng %APPDATA% thật
```

`Settings::new(None)` ghi vào `%APPDATA%\SngTrans` thật của người chạy test: **đừng** dùng trong test.

## Phong cách

- Thông điệp `assert!`/`assert_eq!` viết **tiếng Việt**, nói rõ điều đang kiểm (`"ver<2 tắt ibeam_only"`), để lỗi đọc là hiểu.
- Test hành vi người dùng thấy được, không test chi tiết cài đặt. Với dữ liệu người dùng (cài đặt, ghi chú), luôn có ca: **file cũ thiếu khoá**, **giá trị `null`/sai kiểu**, **file không phải JSON**, **ghi rồi đọc lại**.
- Có chữ có dấu/đa hệ chữ trong ca thử khi sửa `translate::split`, `prepare`, `langs::plain`: tiếng Việt, 日本語, 한국어, Ả Rập.
- Sửa lỗi thì thêm test **tái hiện lỗi trước**, thấy đỏ, rồi mới sửa.

## Báo cáo kết quả

Nói đúng việc đã chạy: "`cargo test` xanh: N test đạt" nếu thật sự chạy; nếu môi trường không có `cargo` hay không phải Windows thì nói rõ **chưa chạy** và vì sao. Đừng suy ra "chắc là đạt".
