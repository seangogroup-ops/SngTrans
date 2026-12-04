---
name: languages-and-flags
description: Dùng khi thêm hoặc sửa một ngôn ngữ dịch trong src/langs.rs (danh sách ALL, từ khoá tìm kiếm không dấu aliases, mã như zh-TW, iw/he, nb/no), sửa hộp tìm ngôn ngữ, hoặc thêm cờ quốc gia vẽ bằng GDI+ trong src/win/flags.rs.
---

# Ngôn ngữ dịch và cờ (`src/langs.rs`, `src/win/flags.rs`)

Hiện có **76** ngôn ngữ: 26 phổ biến đứng đầu `ALL` (đến `he`), 50 mở rộng đứng sau. Thứ tự trong `ALL` chính là thứ tự hiện trong hộp chọn.

## Thêm một ngôn ngữ dịch (đủ 4 điểm chạm)

1. **`langs::ALL`** (`src/langs.rs`): thêm `("mã", "Tên gọi bằng chính ngôn ngữ đó")` vào cuối nhóm mở rộng.
   - Mã là mã Google Dịch chấp nhận (ví dụ `zh-CN`, `zh-TW`, `no`, `tl`). Mã **không được trùng** (test `langs_extended` kiểm).
   - Tên viết bằng chữ bản địa (`Română`, `日本語`), không dịch sang tiếng Việt.
2. **`langs::aliases(code)`**: thêm một nhánh trả chuỗi từ khoá để tìm bằng tiếng Việt/Anh **không dấu**, ví dụ `"ro" => "tieng romania romanian ru ma ni"`.
   Ràng buộc do test kiểm cho mọi ngôn ngữ đứng sau `he`: **không rỗng, toàn chữ thường, toàn ASCII**.
   Nên có: "tieng <tên tiếng Việt>", tên tiếng Anh, tên nước, và cách phiên âm người Việt hay gõ (như `hung ga ri`).
3. **`win/flags.rs`**: thêm mã vào `KNOWN`, rồi thêm một nhánh `"mã" => { ... }` trong `unsafe fn paint`.
   - Toạ độ trong khung **30 × 20**. Dùng các hàm của `struct P`: `rect`, `circle`, `ring`, `line`, `poly`, `pie`, `pill`; màu `0xRRGGBB`.
   - Nhiều mã dùng chung một nhánh được: `"af" | "zu" => { ... }`. Có hàm trợ giúp `stripes` (3 sọc) và `star`.
   - Không có nhánh/không có trong `KNOWN` thì hiện **quả địa cầu** (nhánh `_`). Đó là cách chấp nhận được khi chưa vẽ cờ.
   - Cờ được dựng một lần thành ảnh GDI+ rồi chép ra (`cached`), nên vẽ vector chỉ chạy khi gặp (cờ, kích thước) lần đầu. Giữ cách đó, đừng vẽ lại vector trong mỗi lần `WM_PAINT`.
4. **Test**: `tests/core.rs` → `langs_extended` tự kiểm (a) mã không trùng, (b) tên không rỗng, (c) có `aliases`. Thêm assert cho tên/từ khoá mới nếu có gì đặc biệt (`assert!(langs::aliases("hu").contains("hungary"))` là ví dụ).
   Cập nhật con số "76 ngôn ngữ" ở `README.md` nếu đổi tổng số, và ngưỡng `>= 70` trong test chỉ cần nâng khi ngưỡng cũ không còn ý nghĩa.

## Mã ngôn ngữ: những chỗ dễ sai

- So sánh hai mã bằng `langs::same(a, b)` (so phần gốc), **đừng** `==`. `zh-CN` và `zh-TW` cùng gốc `zh` nên `same` là `true`; nếu cần phân biệt thì so đúng chuỗi.
- `langs::base`: cắt sau dấu `-`, chữ thường, và chuẩn hoá mã cũ: `iw` → `he`, `nb`/`nn` → `no` (Google đôi khi trả mã cũ). Thêm bí danh tương tự thì thêm ở đây **và** ở `flags::resolve`.
- `langs::name` khớp **đúng mã trước** (để `zh-TW` không bị nhận nhầm là bản giản thể), rồi mới khớp phần gốc. Mã lạ trả về mã viết hoa (`xx` → `XX`).
- `langs::name_ref` là bản không cấp phát, dùng ở chỗ vẽ lại liên tục; đừng thay bằng `name` ở đó.

## Tìm kiếm không dấu

`langs::plain(text)`: chữ thường + bỏ dấu. Hộp chọn (`popup.rs`) đưa **truy vấn** và **tên ngôn ngữ** qua `plain`, còn `aliases(code)` thì so thẳng với truy vấn nên **phải viết sẵn dạng không dấu, chữ thường** (đó là lý do test bắt buộc ASCII). Bảng bỏ dấu `FOLD` **tự viết** (thay cho thư viện chuẩn hoá Unicode vốn làm exe to thêm ~110 KB; xem skill `size-and-memory`).
Chữ không phải Latin (Nhật, Hàn, Ả Rập...) được giữ nguyên, nên người dùng tìm chúng bằng `aliases` hoặc gõ đúng chữ gốc. Thêm chữ cái có dấu mới vào `FOLD` là được; **không** kéo thư viện vào.

## Không làm

- Không đổi mã của ngôn ngữ đang có: `native`/`foreign` của người dùng lưu đúng các mã này trong `settings.json` (xem `settings-compat`).
- Không đưa cờ bằng ảnh PNG/ICO vào exe: cờ vẽ bằng mã để exe nhỏ.
