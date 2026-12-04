# CLAUDE.md

@AGENTS.md

Mọi quy tắc của dự án nằm trong `AGENTS.md` ở trên (một nguồn duy nhất cho mọi công cụ). File này chỉ thêm phần riêng cho Claude Code.

## Cách dùng skill của dự án

Skill nằm ở `.agents/skills/<tên>/SKILL.md`. Trước khi sửa trong một mảng, **đọc SKILL.md của mảng đó** (bảng ở cuối `AGENTS.md`
cho biết mảng nào dùng skill nào). Một thay đổi thường chạm nhiều mảng, ví dụ thêm một công tắc cài đặt cần đọc cả
`settings-compat` lẫn `i18n-ui-text` và `win32-ui-drawing`.

Claude Code tự phát hiện skill ở `.claude/skills/`. Nếu muốn nó tự nạp mà không cần nhắc, tạo liên kết thư mục một lần
(Windows, không cần quyền Admin; chạy ở thư mục gốc dự án):

```bat
mkdir .claude
mklink /J .claude\skills .agents\skills
```

Không muốn tạo liên kết thì cứ để vậy: quy tắc ở trên đã bảo Claude tự đọc đúng file khi cần.

## Cách làm việc ở dự án này

- Trả lời và viết comment bằng **tiếng Việt**, cùng giọng với mã hiện có. Tên biến, tên hàm dùng tiếng Anh/ASCII như mã đang có.
- Sửa nhỏ, đúng chỗ. Đừng định dạng lại cả file hay đổi tên hàng loạt: các file như `card.rs`, `settings_ui.rs` rất dài và nhiều hằng số bố cục đã chỉnh tay.
- Môi trường chạy lệnh của bạn có thể không phải Windows: kiểm tra `cargo --version` và hệ điều hành trước. Nếu không phải Windows,
  chỉ `cargo test` được; với thay đổi trong `src/win/` hãy nói thẳng là chưa chạy thử.
- Đừng bịa số đo hiệu năng hay dung lượng exe. README ghi rõ RAM thực tế "chưa đo"; muốn nêu con số thì phải có cách người dùng tự đo.
- Việc có rủi ro cao (thêm crate, thêm `features` của `windows`, đổi định dạng `settings.json`, đổi workflow phát hành, đổi `DEFAULT_REPO`)
  thì hỏi lại trước khi làm.
