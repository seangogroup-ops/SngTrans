---
name: release-and-update
description: Dùng khi đụng tới phát hành và tự cập nhật - workflow .github/workflows/build.yml, số phiên bản trong Cargo.toml và app.rc, tên file phát hành (SngTrans.exe, .sha256, SngTrans-nhe.exe), src/update.rs (so phiên bản, chọn asset, SHA256), src/win/updater.rs (tải, thay exe, --after-update), kho cập nhật seangogroup-ops/SngTrans, hoặc màn hướng dẫn hiện một lần cho mỗi phiên bản.
---

# Phát hành và tự cập nhật

Người dùng cuối nhận bản mới **tự động** từ GitHub Releases, và README có link tải cố định. Sai ở đây là làm hỏng máy của người dùng đang chạy, nên mọi thay đổi trong mảng này cần cẩn thận hơn mức bình thường.
**Agent không tự phát hành, không tự đổi số phiên bản, không tự đẩy tag.** Nếu người dùng yêu cầu phát hành, hướng dẫn họ chạy workflow (bên dưới) thay vì làm hộ.

## Cách phát hành (do người dùng làm)

GitHub → **Actions → Build Windows exe → Run workflow** → gõ số phiên bản. **Số phải LỚN HƠN Release mới nhất đang có** (xem mục Releases bên phải trang repo; ví dụ ảnh chụp ngày 4/12/2026 cho thấy mới nhất là `v2.1.6`, nên bản kế tiếp phải từ `2.1.7` trở lên; gõ số thấp hơn thì máy người dùng **không** cập nhật). Để trống = chỉ build thử, **không** đăng. Đẩy tag `v*` cũng được tính là phát hành.
Mọi lần `push` đều chạy `cargo test --release` và `cargo build --release` (workflow có `on: push:` không lọc nhánh), nhưng chỉ đăng Release khi có số phiên bản hoặc tag.

## Số phiên bản: CI ghi, đừng sửa tay

- Nguồn thật là `[package] version` trong `Cargo.toml` (đọc bằng `env!("CARGO_PKG_VERSION")` ở `update::Version::current()`), và `app.rc` (FILEVERSION/PRODUCTVERSION dạng `2,0,0,0` cùng chuỗi `FileVersion`/`ProductVersion`).
- Workflow **thay hai chỗ này lúc build** (regex chỉ đổi dòng `version = "..."` đầu tiên của gói), nên trong repo luôn là `2.0.0` và **không cần commit số mới** khi phát hành.
- Hệ quả cần biết: bản build trên máy (`build.bat`) luôn báo `2.0.0`, nên nó sẽ tưởng mọi bản phát hành mới hơn là "bản cập nhật". Đó là bình thường khi thử.
- Muốn đổi số mặc định trong script (`$v = "2.0.0"`), phải đồng bộ cả `Cargo.toml` và `app.rc`. Hỏi người dùng trước.
- `Version::parse` chỉ nhận **2–4 thành phần toàn chữ số** (`2.1`, `2.1.0`, `2.1.0.3`). Tag có hậu tố (`v2.1.0-beta`) **không phân tích được** nên sẽ không bao giờ được đề nghị cập nhật. Muốn thử bản tiền phát hành phải đổi `parse` và thêm test.

## Tên file phát hành là hợp đồng

Release gồm bốn file: `SngTrans.exe`, `SngTrans.exe.sha256`, `SngTrans-nhe.exe`, `SngTrans-nhe.exe.sha256`.

- Link tải trong `README.md` (`.../releases/latest/download/SngTrans.exe`) và bộ cập nhật đều dựa vào **tên asset**. Đổi tên là gãy cả hai.
- `SngTrans-nhe.exe` cùng nội dung với `SngTrans.exe`, chỉ để máy đang chạy **bản C# loại "nhẹ"** tìm thấy file. Bản C# cũ **từ chối file < 1.000.000 byte** nên workflow độn đuôi cho đủ 1 MB (`$min = 1048576`; phần thừa nằm sau file, Windows bỏ qua).
  README ghi: bỏ bước độn và file `-nhe` khi không còn ai dùng bản C#. **Việc đó là quyết định của chủ dự án, không phải của agent.**
- SHA256 tính **sau khi độn** (file đúng như người dùng tải về), ghi bằng ASCII dạng `"<hash>  <tên-file>"`. Đổi thứ tự (tính hash trước khi độn) là làm mọi bản cập nhật bị từ chối.
- `.sha256` là bắt buộc: `updater::apply` **từ chối cài** nếu release không có file này, hoặc hash không khớp. Đừng làm bước kiểm này thành tuỳ chọn, và đừng "tạm bỏ qua khi lỗi".

## Luồng tự cập nhật (phía app)

```
20 s sau khi mở, rồi mỗi 6 giờ (T_FIRST_UPD, T_UPD; hoặc người dùng bấm "Cập nhật" ở khay: manual = true)
  check_update(manual)                           app.rs, cờ CHECKING chống chạy chồng, chạy ở luồng riêng
    updater::check()   GET https://api.github.com/repos/<repo>/releases/latest    (WinHTTP, User-Agent SngTrans-updater)
    update::parse_release(json, repo, Version::current())
         tag_name (bỏ v/V) phải > bản hiện tại, nếu không -> None
         chọn asset .exe KHÔNG chứa "nhe" (không có thì lấy .exe bất kỳ); tìm "<tên>.sha256" cùng release
  updater::apply(info)
    tải .sha256 -> parse_sha256 (nhận "hash  tên", "hash *tên", hoặc chỉ "hash")
    tải exe về "<exe>.new";  < 100_000 byte -> bỏ (nghi lỗi)
    sha256_of(file) phải == hash công bố; sai -> xoá .new, báo lỗi
    đổi tên exe đang chạy -> "<exe>.old" (Windows cho phép), đổi ".new" -> exe; lỗi thì trả bản cũ lại
    mở exe mới với --after-update  -> bản mới chờ bản cũ thoát (tới 40 lần thử, ~10 s) rồi chạy ngầm
  cleanup_old(): xoá .old/.new còn sót ở lần chạy sau
```

- Kho cập nhật: `update::DEFAULT_REPO = "seangogroup-ops/SngTrans"`; người dùng ghi đè bằng file `update-repo.txt` trong `%APPDATA%\SngTrans` (nhận cả link GitHub đầy đủ, `.git`, dấu `/` cuối: `parse_repo`).
  **Không** đổi `DEFAULT_REPO` hay `GUIDE_URL` mà không có yêu cầu rõ: đó là địa chỉ máy người dùng sẽ tin và tải exe về chạy.
- Phần **thuần** (`update.rs`: `Version`, `parse_repo`, `parse_release`, `parse_sha256`, `sha256_of`) có test `updater_sha_and_release` trong `tests/core.rs`. Sửa bất kỳ hàm nào ở đây thì thêm/sửa ca thử Test hiện có phủ: SHA256 của `"abc"`, đổi 1 byte thì khác, so phiên bản, `2.0.0-beta` bị từ chối, `parse_repo`, chọn `SngTrans.exe` thay vì `-nhe`, tìm đúng `.sha256`, bản bằng nhau thì `None`. **Chưa phủ**: release thiếu asset `.exe`, thiếu `.sha256`, `.sha256` sai định dạng; thêm khi sửa gần các nhánh đó.
- Phần **gọi hệ thống** (`win/updater.rs`, `win/http.rs`) không test được ngoài Windows; nói rõ "chưa chạy thử" khi sửa.
- Thông báo cho người dùng (bóng khay, hộp thoại) phải qua `tr`/`is_en` (skill `i18n-ui-text`), nhật ký bằng tiếng Việt.

## Màn hướng dẫn theo phiên bản

`app.rs::show_guide_if_new` so `settings.seen_guide` với `Version::current().short()` (dạng `2.0.0`, 3 thành phần). Khác nhau → hiện `welcome` **một lần**, đánh dấu "đã xem" ngay lúc hiện (tắt đột ngột cũng không hiện lại). Nếu `welcome::show` trả `false` (không dựng được cửa sổ) thì **khôi phục giá trị cũ** của `seen_guide` để lần mở sau thử lại, và ghi nhật ký `không tạo được cửa sổ hướng dẫn`.
Hệ quả: **mọi bản phát hành mới đều hiện lại màn hướng dẫn** cho mọi người dùng. Ngược lại, hai tình huống dưới đây khiến người thử bản mới **không thấy** hướng dẫn dù không có lỗi nào: (1) mọi bản build đều mang số `2.0.0` (CI mặc định, repo không đổi số) nên máy đã mở một bản `2.0.0` trước đó có `seen_guide = "2.0.0"`; (2) bản cũ còn chạy ở khay: mở `.exe` mới chỉ đánh thức bản cũ (mutex `Local\SngTrans.SingleInstance` + event `Local\SngTrans.ShowSettings`) rồi thoát. Khi người dùng báo "không hiện hướng dẫn", hỏi hai điều này trước, và xin file `sngtrans.log`. Nếu thay đổi nhỏ không đáng làm phiền, đề xuất chủ dự án đừng tăng thành phần 3 số đầu một cách tuỳ tiện, và đừng đổi logic này để "đỡ phiền" khi chưa hỏi.

## Việc kèm theo khi người dùng sắp phát hành

- Cập nhật `README.md` (mục tính năng/phím tắt) và `docs/huong-dan.html` nếu hành vi người dùng thấy đã đổi. `docs/` là trang GitHub Pages (`GUIDE_URL`), hiện chỉ có tiếng Việt.
- `cargo test` xanh. `.gitignore` đã loại `/target`, `/dist`, `*.o`, `*.new`, `*.old`: đừng đưa exe hay file `.new/.old` vào repo.
- Nhắc người dùng tự kiểm một vòng trên máy Windows sạch: tải exe, chạy, thử bôi đen một câu, thử mục "Cập nhật" ở khay. Agent không làm được bước này.
