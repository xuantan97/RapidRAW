# Mịn da (chỉnh mặt, bước 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mịn da theo từng mặt, chỉnh được bằng thanh trượt trong app và bằng AI qua MCP.

**Architecture:** Mỗi mặt là một mục trong `adjustments.aiPatches`, gồm hai sub-mask: `retouch` (mang thông số) và `ai-face` (vùng `faceSkin` của riêng mặt đó). Bộ xử lý Retouch có sẵn trong `live.rs` ghép sub-mask thành vùng tác động, nên không cần shader mới. Các bước 2, 3 và 4 của thiết kế có kế hoạch riêng, viết sau khi xem bước này trên ảnh thật.

**Tech Stack:** Rust, wgpu, ONNX Runtime, React, TypeScript, Zustand, rmcp.

**Spec:** `docs/superpowers/specs/2026-12-22-chinh-mat-design.md`

## Global Constraints

- Theo `AGENTS.md`: sửa ít nhất có thể, không chú thích trong code, không thêm thư viện, không thêm bộ test vào app. Kiểm tra bằng cách render trước và sau. Crate `mcp/` đã có test nên vẫn giữ test ở đó.
- Chuỗi hiển thị đi qua i18next, có trong mọi file `src/i18n/locales/*.json`.
- Nét Retouch vẽ tay cũ phải ra ảnh y như trước.
- Mặc định: mịn da 35, giữ vân da 70. Khoảng 0–100. Mịn da 0 thì ảnh y như ban đầu.
- Không commit hay push khi chưa được người dùng đồng ý. Ảnh cá nhân không vào repo.

## Review Focus

1. Ảnh không có mặt: báo "không thấy mặt", không tạo mục rỗng. (Task 1, 3)
2. Ảnh nhiều mặt: chỉnh mặt 1 không ảnh hưởng mặt 2. (Task 1, 3)
3. Xoay, lật hoặc cắt ảnh sau khi mịn da: vùng da vẫn nằm đúng trên mặt. (Task 2)
4. Xem trong app và ảnh xuất ra khớp nhau ở các kích thước khác nhau. (Task 2)
5. Đóng app mở lại: thông số và vùng da còn nguyên. (Task 3)

---

### Task 1: Danh sách mặt và mặt nạ của từng mặt

**Files:** Modify `src-tauri/src/masks/face.rs`, `src-tauri/src/ai/commands.rs`, `src-tauri/src/lib.rs`, `src/types/invokes.ts`

**Interfaces — Produces:**
- `#[serde(rename_all = "camelCase")] pub struct FaceInfo { index: usize, center: [f32; 2], size: f32, angle: f32 }`, đơn vị là pixel của ảnh đã xoay đúng chiều.
- `FaceAnalysis::infos(&self) -> Vec<FaceInfo>`, xếp từ trái sang phải. `index` là vị trí gốc trong `FaceAnalysis.faces`.
- Lệnh `detect_ai_faces(js_adjustments, path, orientation_steps, task_id) -> Vec<FaceInfo>`, `Invokes.DetectAiFaces`. Không có mặt thì trả danh sách rỗng.
- `generate_ai_face_mask` nhận thêm `face_index: Option<usize>`. Để trống thì chạy như cũ.

- [ ] Viết `infos`, tham số `faces: Option<usize>` cho `compose_face_mask`, rồi nối hai lệnh. Dùng lại `cached_face_analysis`.
- [ ] Chạy `cargo clippy --all-targets -- -D warnings`. Kết quả cần có: không có cảnh báo mới.

### Task 2: Retouch chạy trên vùng da

**Files:** Modify `src-tauri/src/retouch/live.rs` (hàm `Op::retouch`)

**Interfaces — Consumes:** sub-mask `retouch` có thêm hai thông số tuỳ chọn `faceSize: number` (pixel) và `texture: number` (0–100).

- [ ] Khi có `faceSize`: vùng làm việc là cả khung ảnh, bán kính là `faceSize * (0.008 + 0.012 * strength)`, giới hạn trong 2–48, `Tone.texture = texture / 100`. Khi không có: giữ nguyên công thức cũ.
- [ ] Render bằng CLI một nét Retouch vẽ tay, trước và sau khi sửa. Kết quả cần có: hai file TIFF 16 bit giống hệt nhau.
- [ ] Render chân dung ở mức 0, 35 và 100. Kết quả cần có: mức 0 giống ảnh gốc; mức 35 còn lỗ chân lông khi phóng 100%; mắt, môi và lông mày không đổi.
- [ ] Render lại với ảnh xoay 90°, lật ngang và cắt. Kết quả cần có: vùng da vẫn đúng chỗ.

### Task 3: Thao tác chung cho giao diện và AI

**Files:** Create `src/hooks/useFaceEdits.ts`; modify `src/hooks/useMcpBridge.ts`, `mcp/src/main.rs`, `mcp/src/wire.rs`

**Interfaces — Produces:**
- `interface FaceSettings { smooth: number; texture: number }`
- `listFaces(): Promise<Array<FaceInfo & { settings: FaceSettings | null }>>`
- `setFace(faces: number[] | 'all', patch: Partial<FaceSettings>): Promise<void>`. Mục đã có thì sửa thông số, chưa có thì tạo mới, `smooth` về 0 thì gỡ mục.
- Sub-mask `retouch` lưu `faceIndex` để tìm lại mục của từng mặt.
- MCP: `list_faces {path}` và `set_face {path, faces?, smooth?, texture?, preview?}`. Không truyền `faces` là tất cả các mặt.

- [ ] Trong `mcp/tests/server.rs`, thêm kiểm tra danh sách công cụ có `list_faces` và `set_face`. Chạy để thấy test hỏng.
- [ ] Thêm hai công cụ và hai mục trong `OPS`, chạy `cargo test`. Kết quả cần có: qua hết.
- [ ] Gọi `list_faces` trên `DSC00088.ARW`, ảnh không có người. Kết quả cần có: danh sách rỗng. `set_face` báo lỗi rõ ràng và không tạo mục nào.
- [ ] Gọi `set_face` cho một mặt trong ảnh hai người. Kết quả cần có: chỉ mặt đó đổi. Mở lại app, thông số còn nguyên.

### Task 4: Mục "Khuôn mặt" trong app

**Files:** Create `src/components/adjustments/Face.tsx`; modify `src/components/panel/right/ControlsPanel.tsx`, `src/i18n/locales/*.json`

**Interfaces — Consumes:** `listFaces`, `setFace` của Task 3.

- [ ] Mục thu gọn, tìm mặt khi mở lần đầu. Nút chọn từng mặt hoặc tất cả, và hai thanh `Slider` có sẵn: mịn da và giữ vân da.
- [ ] Chạy `npm run typecheck`, `npm run lint`, `npm run i18n:check`. Kết quả cần có: không có lỗi mới.
- [ ] Kéo thanh trượt trong app trên ảnh chân dung. Kết quả cần có: ảnh đổi theo ngay, không phải tìm lại mặt.
