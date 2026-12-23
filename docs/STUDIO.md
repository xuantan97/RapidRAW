# RapidRAW Studio: tài liệu bàn giao

Đọc file này trước khi làm tiếp ở một phiên mới. Quy ước viết code nằm ở [AGENTS.md](../AGENTS.md).

## Đây là gì

Bản fork cá nhân của [RapidRAW](https://github.com/CyberTimon/RapidRAW) (AGPL-3.0), dựa trên v1.7.4. Mục tiêu: chỉnh từng ảnh cho đẹp, cả màu lẫn mặt, dễ dùng, và AI thao tác trực tiếp được qua MCP. Chép màu từ ảnh mẫu và chạy hàng loạt là phần phụ.

- Repo: `xuantan97/RapidRAW`, công khai. Nhánh làm việc: `feature/ai-mcp`.
- `studio` là mốc v1.7.4 gốc. `main` theo RapidRAW gốc.
- Phần MCP lấy từ một nhánh đóng góp cho RapidRAW, đã sửa lại cho v1.7.4.
- Đây là project cá nhân: chỉ dùng GitHub, không dùng Plane hay GitLab.

## Không đưa vào repo

Ảnh cá nhân, ảnh mẫu, khoá API, khoá ký app. Không lấy code, model hay bộ lọc từ phần mềm thương mại khác.

## Các phần thêm vào

| Phần | Nằm ở |
|---|---|
| Vùng mặt và cơ thể (má, quầng mắt, cổ, tay, chân) | `src-tauri/src/masks/face.rs`, `src-tauri/src/ai/commands.rs` |
| Mịn da | `src-tauri/src/retouch/live.rs` |
| Dáng mặt (má, cằm, mũi, mắt) | `src-tauri/src/masks/face_shape.rs` |
| Tìm mụn, vết thâm | `src-tauri/src/masks/blemishes.rs` |
| Bộ preset màu có sẵn | `src-tauri/resources/starter_presets.json`, `src-tauri/src/library/presets.rs` |
| Thao tác chung cho thanh trượt và AI | `src/hooks/useFaceEdits.ts` |
| Mục "Khuôn mặt" và "Da cơ thể" | `src/components/adjustments/Face.tsx` |
| Nhận lệnh AI trong app | `src-tauri/src/mcp_bridge.rs`, `src/hooks/useMcpBridge.ts` |
| Server MCP | `mcp/` |
| Build bản phát hành | `.github/workflows/studio-release.yml`, `src-tauri/tauri.mcp.conf.json` |

Cách lưu chỉnh sửa:

- **Mịn da:** một mục trong `adjustments.aiPatches` cho mỗi mặt hoặc mỗi vùng cơ thể.
- **Dáng mặt:** một mục trong `adjustments.aiPatches` cho mỗi mặt, gồm bốn nét Liquify. Mức thanh trượt là `pressure` của nét. Mục này luôn xếp cuối, sau mịn da.
- **Mụn, vết thâm:** một mục trong `adjustments.aiPatches` cho mỗi mặt, mỗi đốm là một nét Heal. Thanh trượt bật các đốm có điểm đủ cao, nên kéo nhẹ chỉ xoá đốm rõ nhất. Đốm giống nốt ruồi chỉ bị xoá khi được gọi tên trong `heal_spots`. Mục này xếp đầu.
- **Màu (má, môi, răng...):** một mask cho mỗi loại trong `adjustments.masks`. Mỗi mặt là một `ai-face` bên trong, và mức thanh trượt là `opacity` của nó. Mức 0 thì ảnh giống hệt ban đầu.

AI nói chuyện với server MCP qua stdio. Server nói chuyện với app qua named pipe trên Windows, Unix socket trên macOS và Linux. Hai bên dùng chung `mcp/src/wire.rs`. Android không có phần này.

Thêm một công cụ MCP cần sửa đủ bốn chỗ: `OPS` trong `mcp/src/wire.rs`, `mcp/src/main.rs`, `useMcpBridge.ts` và `EXPECTED_TOOLS` trong `mcp/tests/common/mod.rs`.

## Preset màu

Lần đầu mở app, nếu chưa có file preset thì app chép bộ có sẵn vào `presets/presets.json` trong thư mục dữ liệu của app. Từ đó người dùng sửa, đổi tên hay xoá ngay trong app, và bản cập nhật không ghi đè.

Trong `starter_presets.json`, `base` là giá trị gốc của mọi thanh màu, mỗi preset chỉ ghi phần khác đi. Nhờ vậy đổi preset không để sót màu cũ. Preset không đụng tới độ sáng và cân bằng trắng, vì hai thứ này tuỳ từng ảnh.

## Chạy và build trên máy

```
npm ci
cargo build --release --manifest-path mcp/Cargo.toml
```

Chép `mcp/target/release/rapidraw-mcp` (trên Windows có đuôi `.exe`) thành `src-tauri/binaries/rapidraw-mcp-<target>`, ví dụ `rapidraw-mcp-x86_64-pc-windows-msvc.exe`. Sau đó:

```
npx tauri build --no-bundle --config src-tauri/tauri.mcp.conf.json
```

Sửa trong `mcp/` thì phải build và chép lại, vì lệnh build app không tự làm việc này.

Dùng với AI:

```
rapidraw-mcp --setup <thư mục ảnh AI được phép dùng>
claude mcp add rapidraw --scope user -- <đường dẫn tới rapidraw-mcp>
rapidraw-mcp --doctor
```

Thử một công cụ bằng tay: `cargo run --example call -- <tool> '<json>'` trong `mcp/`. App vừa mở có thể chưa nạp thư mục, khi đó gọi `open_folder` trước. Luôn thử trên bản sao của ảnh.

Kiểm tra trước khi commit: các lệnh trong `AGENTS.md`, thêm `cargo test` và `cargo clippy --all-targets -- -D warnings` trong `mcp/`.

## Phát hành

Đẩy một tag `studio-v*` lên. GitHub build Windows, macOS (chip Apple và Intel) và Android, rồi tạo bản phát hành ở dạng nháp.

```
git tag studio-v1.7.4-5
git push origin studio-v1.7.4-5
```

- Bản chip Apple build chéo trên máy Mac Intel, vì GitHub hay hết máy chip Apple. Workflow kiểm tra chữ ký và loại chip nhưng không mở thử được app, nên cần tự thử trên Mac chip Apple.
- Khâu đóng gói `.dmg` trên máy GitHub thỉnh thoảng lỗi `hdiutil: create failed - Resource busy`. Workflow tách khâu này riêng và tự thử lại tối đa 5 lần, không phải biên dịch lại.
- Bản Mac phải build trên máy Mac: Tauri chỉ đóng gói `.app` và `.dmg` trên macOS. Windows build trên Windows, Android build trên Linux.
- Job desktop không dùng `setup-rust-toolchain`, vì trên Mac Intel action này biên dịch `bash` bằng Homebrew và hỏng khi `ftp.gnu.org` không phản hồi. Máy GitHub đã có sẵn Rust.
- macOS chỉ ký ad-hoc, chưa có chữ ký Apple. Windows chưa ký.
- Android cần ba secret `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`, `ANDROID_KEY_BASE64`. Thiếu thì workflow tạo khoá tạm, và bản sau không cài đè được bản trước.

## Tình trạng

Đã xong: bước 1 (mịn da), bước 2 (má, quầng mắt, môi, răng, mắt), da cổ, tay, chân, bước 3 (dáng mặt), bước 4 (xoá mụn, vết thâm), bộ preset màu, AI chọn được màu film (`list_luts`, `set_lut`). Thiết kế và kế hoạch nằm trong `docs/superpowers/`.

Biết là chưa tốt:

- **Chân:** chưa thử được trên ảnh có chân trần. Trên ảnh đông người còn nhận nhầm giày màu da và bỏ sót cẳng chân.
- **Da cơ thể:** áp cho mọi người trong ảnh và cần thấy ít nhất một khuôn mặt.
- **Lần đầu chỉnh một ảnh:** khoảng 20 giây trên card 4 GB, sau đó khoảng 1 giây.
- **Vùng tô tay thêm vào mask màu:** không theo thanh trượt, và không đi theo khi đổi tông môi.

Việc tiếp theo:

1. Sửa vùng chân khi có ảnh thử phù hợp.
