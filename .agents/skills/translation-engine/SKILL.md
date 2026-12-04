---
name: translation-engine
description: Dùng khi sửa hoặc gỡ lỗi việc dịch trong src/translate.rs, gồm endpoint Google, gửi dự phòng (hedging), chia khúc theo hệ chữ, bộ nhớ đệm LRU, đoán và tự đảo chiều ngôn ngữ (smart), câu lẫn Việt-Anh, thông báo lỗi mạng và 429. Cũng dùng khi thêm hay đổi hằng số như HEDGE, CHUNK, COOLDOWN, CACHE_MAX.
---

# Lõi dịch (`src/translate.rs`)

Phần này **không phụ thuộc Windows**. Không `use windows::...` ở đây. Lớp mạng được cắm từ ngoài.

## Luồng một lần dịch

```
translate(text, native, foreign, smart, manual)
  -> prepare()            chuẩn hoá chữ, nối dòng bị ngắt giữa câu
  -> guess_native()       đoán nhanh bằng dấu tiếng Việt (chỉ khi native là vi); đoán đúng thì chỉ 1 lần gọi mạng
  -> gt(text, sl, tl, fix)        tra cache LRU (khoá gồm sl, tl, cờ fix, text)
       -> gt_uncached()
            -> split()            tách theo hệ chữ (Latin / Hán / Hàn...), cắt khúc ~CHUNK (450) ký tự
            -> gt_chunks()        khúc giống nhau chỉ gọi mạng một lần; dịch song song qua par_map
            -> gt_one()/gt_raw()  dựng URL (escape() tự viết), race() qua các endpoint
            -> parse_response() / parse_lite()
            -> fix_mixed()        sửa câu lẫn hai thứ tiếng (nếu fix = true)
            -> join_parts()
```

`manual = Some((nguồn, đích))` là khi người dùng tự chọn ngôn ngữ trên thẻ: bỏ qua đoán/đảo chiều.
`smart` + `foreign != native` cho phép **tự đảo chiều**: nhận ra chữ đã là tiếng mẹ đẻ thì dịch sang `foreign` và ngược lại.
Lần dò đầu của chế độ đảo chiều gọi `gt(..., fix = !can_flip)` vì nguồn trùng đích sẽ bị dịch lại ngay sang chiều kia.

## Mạng và dự phòng

- `ENDPOINTS` (3 host Google) + `LITE_ENDPOINT` (quota riêng, chỉ có bản dịch, parse bằng `parse_lite`).
- `order()` sắp endpoint theo độ trễ đã đo (`LATENCY`). `race()` gửi endpoint đầu; sau `HEDGE` (600 ms) chưa xong thì gửi thêm sang endpoint kế, lấy kết quả nào về trước.
- Lỗi **429** → `TrError::RateLimited`, endpoint bị nghỉ `COOLDOWN` (20 s). Lỗi khác (đứt mạng, 403/5xx, trang chặn) → ghi `FAIL_LATENCY` (3 s) "phạt" để endpoint tụt xuống cuối hàng thay vì bị thử đầu tiên mãi. Hai cơ chế này **độc lập**, đừng gộp.
- Mạng thật không nằm ở đây: `win/http.rs` gọi `set_fetcher`, `set_head_fn`, `set_reset_fn` lúc khởi động. Test thì cắm mạng giả (xem skill `testing`).

## Hằng số quan trọng (đầu file)

| Hằng | Giá trị | Ý nghĩa |
|---|---|---|
| `LONG` | 60 | từ ngần này ký tự trở lên chỉ lấy bản dịch, bỏ nghĩa/ví dụ cho nhẹ |
| `CHUNK` | 450 | độ dài một khúc khi cắt đoạn dài |
| `CHUNK_PARALLEL` | 4 | trần số khúc chạy cùng lúc **cho cả app** (`CHUNK_GATE`, là một semaphore) |
| `CACHE_MAX` | 200 | số mục tối đa của cache |
| `CACHE_TEXT_MAX` | 2000 byte | văn bản dài hơn thì không lưu đệm (tránh giữ hàng chục MB) |

## Bẫy hay gặp

1. **Chuỗi lỗi bên trong là tiếng Việt và được so khớp bằng chữ** (`looks_offline`, `localize_detail`). Đổi chuỗi
   như `"phản hồi rỗng"` hay `"quá thời gian chờ"` thì phải đổi cả chỗ so khớp, và test trong `tests/i18n.rs`
   (kiểm bản tiếng Anh không còn dấu tiếng Việt).
2. **Trạng thái toàn cục** (`CACHE`, `LATENCY`, `COOL_UNTIL`, `FETCHER`): test dùng chung nên phải `clear_cache()` / `reset_network()`
   giữa các bước, và đặt `set_fetcher(None)` khi xong.
3. Khoá cache dựng một lần bằng `String::with_capacity` + `push_str` (cố ý không dùng `format!`). Giữ nguyên cách này khi thêm trường vào khoá.
4. `escape()` mã hoá URL tự viết, có test so với bản tham chiếu (`escape_matches_reference`). Đổi thì chạy lại test đó.
5. Tiếng Trung/Nhật/Hàn: có xử lý riêng (`is_cjk`, `fix_hangul_punct`, cắt câu theo dấu `。`). Sửa `split`/`cut_point` phải thử với văn bản lẫn hệ chữ
   (xem `split_by_script` trong `tests/core.rs`).
6. Đừng tăng `CHUNK_PARALLEL` hay bỏ cổng chung để "cho nhanh": Google sẽ trả 429 và cả app bị nghỉ endpoint. Thời gian chờ chủ yếu do mạng, không do mã.
7. Không thêm trường vào `TranslationResult` mà không cập nhật `Default` và mọi nơi dựng struct (`parse_response`, `parse_lite`, `gt_uncached`, `card.rs`).

## Khi sửa xong

- Thêm test: hành vi mạng → `tests/endpoint_order.rs` hoặc `translate_with_fake_network` trong `tests/core.rs`; hàm thuần → test riêng trong `tests/core.rs`.
- Chạy `cargo test`. Đây là phần chạy được trọn vẹn trên Linux/macOS.
- Đừng tuyên bố "nhanh hơn" nếu chưa có số đo; README nói rõ tốc độ dịch gần như không đổi so với bản C#.
