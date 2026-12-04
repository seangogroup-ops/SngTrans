# SngTrans cho Windows (bản Rust)

[**⬇ Tải SngTrans cho Windows**](https://github.com/seangogroup-ops/SngTrans/releases/latest/download/SngTrans.exe)
(một file `.exe` duy nhất, chạy trên Windows 10/11, không cần cài .NET hay thư viện nào)

Chạy ngầm ở khay hệ thống. Bôi đen chữ ở bất kỳ app nào (Word, PDF, trình duyệt...) là hiện thẻ dịch.
Chuyển từ bản C# .NET 10 sang Rust; **giữ nguyên** thư mục dữ liệu `%APPDATA%\SngTrans`
(cài đặt, ghi chú, phím tắt dùng tiếp được).

**Hướng dẫn sử dụng:** https://seangogroup-ops.github.io/SngTrans/huong-dan.html (nguồn trang web ở thư mục `docs/`).

## Vì sao chuyển sang Rust
| | Bản C# (WinForms, tự chứa .NET) | Bản Rust |
|---|---|---|
| Dung lượng exe | ~50–70 MB | **dưới 1 MB** (bản liên kết thử bằng MinGW: ~740 KB) |
| Cần cài thêm | .NET Desktop Runtime (nếu dùng bản nhẹ) | Không |
| Thư viện HTTP/TLS riêng | .NET | Không: dùng WinHTTP có sẵn của Windows (tự theo proxy/VPN của hệ thống) |
| Bộ gom rác | Có | Không |

Thời gian chờ bản dịch chủ yếu do mạng tới Google nên **tốc độ dịch gần như không đổi**; cái thay đổi là
dung lượng, mức dùng RAM và tốc độ mở app. (Số RAM thực tế chưa đo, hãy tự đo bằng Task Manager.)

## Tạo app (.exe)
Cách 1, build trên máy: cài **Rust** (tải `rustup-init.exe` ở https://rustup.rs, chọn mục 1, bản 1.80 trở lên). Nếu rustup báo thiếu
**Visual Studio Build Tools**, cài mục "Desktop development with C++" rồi chạy lại `rustup-init.exe`. Xong bấm đúp `build.bat`
-> ra `dist\SngTrans.exe` và tự mở. Cách 2, không cần cài gì: dùng GitHub Actions (xem phần Phát hành) rồi tải file về.
Chạy thử có nhật ký: `run.bat`. Hoặc dùng GitHub Actions (xem phần Phát hành).

## Dùng
- Lần chạy đầu app tự bật **Chạy cùng Windows**. Muốn tắt: Cài đặt > Chạy cùng Windows.
- Bôi đen (kéo chuột hoặc nhấp đúp/ba) -> thẻ dịch hiện ngay trên con trỏ.
- `Alt+1` dịch phần đang bôi đen ngay. `Alt+2` bật/tắt **Tự dịch khi bôi đen**. Đổi ở Cài đặt (Backspace = mặc định).
- `Esc` hoặc bấm ra ngoài để đóng; nút ghim để giữ thẻ; kéo vùng trống của thẻ để di chuyển; con lăn chuột cuộn nội dung dài.
- Biểu tượng khay: **Tự dịch**, **Ghi chú**, **Cài đặt**, **Cập nhật**, **Thoát**.
- **Ghi nhớ** trên thẻ lưu câu/từ kèm bản dịch (Cài đặt > Ghi chú, xuất CSV được).

## Tắt hẳn
Chuột phải biểu tượng khay > **Thoát**, hoặc `Ctrl+Alt+Shift+Q`, hoặc `Tat-SngTrans.bat`, hoặc `SngTrans.exe --quit`.
Bấm mở app (exe, shortcut, menu Start) là hiện hộp **Cài đặt** ngay, như app thường; app vẫn chạy ngầm ở khay sau khi đóng hộp. Mở lần nữa khi đang chạy thì chỉ đưa hộp Cài đặt lên trước.
Khi Windows tự mở lúc đăng nhập thì app chạy ngầm, không bật Cài đặt: mục khởi động ghi `"...\SngTrans.exe" --autostart` (máy đã bật từ bản cũ sẽ được sửa lại lần chạy đầu).
Tham số khác: `--debug` (in nhật ký ra cửa sổ lệnh), `--settings` (luôn mở Cài đặt), `--autostart` (chạy ngầm, không mở Cài đặt), `--after-update` (do chức năng tự cập nhật dùng).

## Ngôn ngữ
- 76 ngôn ngữ (26 ngôn ngữ phổ biến ở đầu danh sách, 50 ngôn ngữ mở rộng ở sau: châu Âu, Nam Á, Đông Nam Á, Trung Á, Kavkaz, châu Phi, Esperanto, Latin...). Danh sách nằm ở `langs::ALL` trong `src/langs.rs`.
- Hộp chọn có ô tìm: gõ tên gốc, mã (`ro`, `fa`) hoặc tiếng Việt/Anh không dấu (`na uy`, `ba tu`, `campuchia`, `hungary`). Thêm ngôn ngữ mới: thêm một dòng vào `ALL`, một dòng vào `aliases()` (từ khoá tìm kiếm), và nếu muốn có cờ thì thêm nhánh trong `src/win/flags.rs` (không có cờ thì hiện biểu tượng quả địa cầu). Có test `langs_extended` kiểm tra mã không trùng và mọi ngôn ngữ mới đều có từ khoá.
- Mã cũ `iw` (Hebrew) và `nb`/`nn` (Norwegian) được nhận đúng là `he` và `no`.
- **Ngôn ngữ của app** (menu, Cài đặt, thông báo, thẻ dịch): Cài đặt > Ngôn ngữ, công tắc **Tiếng Việt | English** (khoá `ui_lang` trong `settings.json`, mặc định `vi`). Khác với ngôn ngữ dịch ở hàng **Ngôn ngữ** đầu trang (hàng này nằm thứ 3, sau hàng Giao diện thẻ dịch). Mã nằm ở `src/i18n.rs`: chỗ cần chữ hiện cho người dùng thì viết `i18n::tr("tiếng Việt", "English")`. Nhật ký và lỗi nội bộ vẫn là tiếng Việt. Trang hướng dẫn trên web chưa có bản tiếng Anh.

## Giao diện thẻ dịch (Tối, Sáng, Tím, Xanh đêm)
- **Mặc định là Tím** (hằng `DEFAULT_CARD_THEME` trong `src/settings.rs`); máy đã lưu `card_theme` trong `settings.json` thì giữ lựa chọn cũ.
- **Khung chờ** (lúc đang dịch) theo ảnh mẫu 825 x 305: hai viên ở trên, một thanh vừa, hai dòng mảnh, rộng bằng thẻ thật (`BODY_W`). Số đo khai báo ở `SK_SHAPES` đầu `src/win/card.rs`, chỉnh tại đó.
- Chọn ở Cài đặt > Giao diện thẻ dịch (hàng thứ 2, ngay sau hàng Ngôn ngữ dịch; lưu khoá `card_theme` 0..3 trong `settings.json`, khoá cũ `card_light` vẫn được đọc; áp dụng từ lần hiện thẻ kế tiếp). Các bảng màu `DARK` / `LIGHT` / `PURPLE` / `NAVY` nằm ở đầu `src/win/card.rs`.
- Giao diện tối: nền xám than `#1c1c1e`; giao diện sáng: nền trắng. Câu gốc chữ xám nhỏ, bản dịch chữ trắng thường, cỡ gần bằng câu gốc, nút tròn xám với biểu tượng xanh dương, nút **+** (Ghi nhớ) xanh `#0a84ff`. Hộp chọn ngôn ngữ dùng cùng bảng màu (màu khai báo ở đầu `src/win/card.rs` và `Theme DARK` trong `src/win/popup.rs`).
- Tỉ lệ thẻ theo ảnh mẫu (thẻ ngoài 931 x 486 px, rộng:cao khoảng 1,9:1; mọi hằng số `BODY_W`, `PAD`, `BTN`, `GAP`, `SECTION`, `CARD_R`... ở đầu `card.rs`, quy từ ảnh ra đơn vị thẻ rộng 360 bằng cách nhân 0,387): lề đều 14 quanh thẻ, mọi nút tròn đường kính 32, khoảng cách giữa các nút 6, giữa các hàng 16, bo góc thẻ 8. Hàng trên là câu gốc + loa + ghim; đường kẻ; bản dịch (cỡ 14–16, chữ thường); hàng dưới là khung ngôn ngữ (ô nguồn nổi lên, mũi tên, ô đích) + loa + sao chép + nút **+**. Muốn thẻ to bằng ảnh mẫu thì đặt `SHRINK = 1.0`.
- Thẻ không còn nút đóng: đóng bằng `Esc` hoặc bấm ra ngoài.
- **Nhấp đúp vào dòng câu gốc** để sao chép câu gốc (chữ chuyển xanh lá ~1,3 giây báo đã chép).
- Hộp **Cài đặt** có thanh bên: Cài đặt, Ghi chú, **Thông tin** (tên + phiên bản lấy từ `Cargo.toml`, email hỗ trợ có nút sao chép, liên kết mở trang hướng dẫn, bản quyền) và Hướng dẫn. Đã bỏ nút **Tắt app** ở đáy thanh bên; muốn tắt hẳn dùng menu khay > Thoát, `Ctrl+Alt+Shift+Q`, `Tat-SngTrans.bat` hoặc `SngTrans.exe --quit`.
- Đã bỏ tính năng "Không dịch app này" và trang **Chặn app** trong Cài đặt. Danh sách `blocked_apps` cũ trong `settings.json` vẫn được giữ nguyên nhưng không còn áp dụng (cửa sổ dòng lệnh/thanh tác vụ vẫn bị bỏ qua như trước).

## Khác với bản C#
- Giao diện vẽ tay giống bản cũ: hộp Cài đặt (thanh bên, thẻ trắng bo góc, công tắc), thẻ dịch (viên ngôn ngữ có cờ, khung chờ có vệt sáng,
  chú thích khi rê chuột), hộp chọn ngôn ngữ (ô tìm, cờ, mã, điều khiển bằng bàn phím) và menu khay nền trắng.
- Màn **hướng dẫn lần đầu** (`src/win/welcome.rs`) là MỘT thẻ trắng bo góc, khoảng 660 x 350 px ở 100%: hai cột phím tắt (số 1 = dịch ngay, số 2 = bật/tắt tự dịch; phím hiện đúng theo phím người dùng đã đặt) và nút **Tiếp tục**. Hiện một lần cho mỗi phiên bản (lần đầu tải về hoặc sau khi cập nhật); đóng thẻ xong mới mở Cài đặt. **Muốn xem lại:** thoát app, mở `%APPDATA%\SngTrans\settings.json`, đặt `"seen_guide": ""`, rồi mở lại app. Lưu ý: nếu một bản SngTrans khác còn chạy ở khay, mở file `.exe` mới chỉ đưa hộp Cài đặt của bản đó lên (không hiện hướng dẫn); hãy **Thoát** bản cũ trước. Nếu thẻ không dựng được, lý do nằm trong `%APPDATA%\SngTrans\sngtrans.log` (dòng `không tạo được cửa sổ hướng dẫn`) và lần mở sau app sẽ thử lại. Enter, Space hoặc Esc cũng đóng thẻ, kéo vùng trống để di chuyển. Số đo khai báo ở đầu file, chỉnh tại đó.
- Thẻ dịch chưa hỗ trợ bôi đen/chép từng đoạn chữ bên trong thẻ. Cách chép: nút Sao chép (bản dịch) hoặc **nhấp đúp vào dòng câu gốc** ở đầu thẻ (chép câu gốc, chữ đổi sang xanh lá ~1,3 giây để báo đã chép).
- Dịch, ghi chú, đọc to, cập nhật, phím tắt, khôi phục clipboard: giữ nguyên hành vi.

## Tối ưu
- Exe nhỏ (~740 KB): bỏ thư viện chuẩn hoá Unicode (−110 KB, thay bằng bảng bỏ dấu gọn có test), LTO, `opt-level = "z"`, `panic = "abort"`.
- RAM lúc nhàn rỗi thấp: GDI+ và cửa sổ tooltip chỉ dựng ở lần hiện thẻ đầu tiên; giọng đọc, WinHTTP, bộ cập nhật tải khi cần; thu gọn Working Set định kỳ.
- Móc chuột/phím chạy ở luồng riêng và chỉ xử lý đúng sự kiện cần.
- Endpoint dịch bị lỗi (đứt kết nối, 403/5xx, trang chặn) được hạ xuống cuối hàng chờ thay vì bị thử đầu tiên ở mọi lần dịch; 429 vẫn do cơ chế tạm nghỉ riêng lo.
- Cờ quốc gia dựng một lần thành ảnh GDI+ (theo cờ + kích thước) rồi chỉ chép ra ở các lần vẽ sau, nên rê chuột trong hộp chọn ngôn ngữ không phải vẽ lại hình vector; phông chữ tra bằng khoá `&'static str` (không cấp phát); `gfx::paint_buffered` là chỗ vẽ đệm kép duy nhất cho thẻ dịch, hộp chọn ngôn ngữ, menu khay và hộp Cài đặt.
- Dịch đoạn dài: các khúc được chia cho tối đa 4 luồng (một luồng là chính luồng gọi) thay vì mở một luồng cho mỗi khúc; cổng chung vẫn giữ trần 4 khúc chạy cùng lúc cho cả app.
- Bộ nhớ đệm bản dịch là LRU (câu vừa tra lại không bị loại trước câu cũ hơn), khoá chỉ lưu một lần và dựng đúng dung lượng, không qua `format!`.
- Mã hoá URL (`translate::escape`) ghi thẳng vào bộ đệm, nhanh hơn 5–7 lần so với `format!` cho từng byte; các hàm đọc cài đặt (`native()`, `hotkey()`, `blocked_apps()`...) chỉ sao chép đúng trường cần.

## Phát hành và tự cập nhật
Workflow `.github/workflows/build.yml`: **Actions > Build Windows exe > Run workflow** > gõ số phiên bản (vd `2.1.0`).
Release gồm `SngTrans.exe` + `SngTrans.exe.sha256` (và `SngTrans-nhe.exe` + `.sha256`, cùng nội dung, để máy đang chạy bản C#
loại "nhẹ" cũng tìm thấy). Bộ cập nhật của bản C# từ chối file < 1.000.000 byte nên workflow độn thêm phần đuôi cho đủ 1 MB
(Windows bỏ qua phần đuôi; bỏ bước này khi không còn ai dùng bản C#). App kiểm tra bản mới sau 20 giây khi mở rồi 6 giờ một lần,
chỉ cài khi mã SHA256 khớp. Kho cập nhật mặc định `seangogroup-ops/SngTrans` (đổi trong `src/update.rs`, hoặc file `update-repo.txt` ở thư mục dữ liệu).

## Kiểm thử
`cargo test` (chạy được cả trên Linux/macOS vì phần lõi không phụ thuộc Windows): phân tích phản hồi Google, đoán ngôn ngữ,
chia đoạn theo hệ chữ, đảo chiều tự động, dự phòng khi bị giới hạn tần suất, đọc/ghi cài đặt kiểu cũ, chia khúc đọc to,
kiểm SHA256/phiên bản/chọn file cập nhật, thứ tự endpoint khi một endpoint hỏng, dịch nhiều khúc song song (không quá 4 khúc cùng lúc), bộ nhớ đệm LRU, câu lẫn Việt-Anh khi nguồn trùng đích (gom câu, dịch vòng song song, cả hai chiều)... (bản này kiểm thử cả hai chiều "tự đảo chiều" mà bản C# chưa có).

## Cấu trúc mã
- `src/` (lõi, không phụ thuộc Windows): `translate.rs`, `settings.rs`, `langs.rs`, `i18n.rs`, `hotkey.rs`, `click.rs`, `tts_text.rs`, `update.rs`, `log.rs`
- `src/win/` (chỉ biên dịch trên Windows): `native.rs` (clipboard, Ctrl+C, đăng ký khởi động...), `watcher.rs` (hook chuột/phím),
  `http.rs` (WinHTTP), `gfx.rs` (vẽ GDI/GDI+), `flags.rs` (cờ quốc gia), `popup.rs` (hộp chọn ngôn ngữ, menu khay), `tips.rs` (chú thích), `card.rs` (thẻ dịch), `settings_ui.rs` (hộp Cài đặt), `tts.rs`, `updater.rs`, `app.rs` (khay, phím tắt, nối mọi thứ)
