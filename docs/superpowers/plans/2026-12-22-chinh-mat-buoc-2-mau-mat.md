# Má, quầng mắt, môi, răng, mắt (chỉnh mặt, bước 2)

**Mục tiêu:** Chỉnh màu từng vùng trên từng mặt, bằng thanh trượt trong app và bằng `set_face` qua MCP.

**Spec:** `docs/superpowers/specs/2026-12-22-chinh-mat-design.md`

**Cách làm:** Dùng mask và thanh màu có sẵn. Mỗi vùng là một mask trong `adjustments.masks`, mỗi mặt là một sub-mask `ai-face` trong đó, và mức của thanh trượt là `opacity` của sub-mask. Nhờ vậy ảnh 8 người vẫn chỉ tốn tối đa 8 mask (giới hạn của app là 32), và mức 0 thì ảnh không đổi. Màu môi có bốn tông (hồng, đỏ, cam, đất), mỗi tông một mask.

**Giới hạn chung:** như kế hoạch bước 1. Không commit khi chưa được đồng ý.

## Việc cần làm

- [x] **Vùng mới:** `cheeks` và `underEyes`, tính từ điểm trên mặt, trừ mắt, lông mày, môi, chỉ nằm trên da. File `src-tauri/src/masks/face.rs`, `Masks.tsx`, `FacePartsIllustration.tsx`.
- [x] **Thao tác chung:** `useFaceEdits.ts` thêm `cheeks`, `underEyes`, `lips`, `lipShade`, `teeth`, `eyes`. Chỉ tạo mask khi mức lớn hơn 0.
- [x] **Giao diện:** `Face.tsx` và 20 file ngôn ngữ.
- [x] **MCP:** `useMcpBridge.ts`, `mcp/src/main.rs`.

- [x] **Cổ, tay, chân (thêm theo yêu cầu):** `set_body` và mục "Da cơ thể", gồm mịn da, giữ vân, sáng da, đều màu, áp cho mọi người trong ảnh. Vùng lấy từ mặt nạ da có sẵn, chia theo model nhận diện chữ ("neck", "arm", "hand", "leg") và vị trí khuôn mặt. Cần ít nhất một khuôn mặt trong ảnh.
- [x] **Bộ nhớ GPU:** vùng mịn da được tách thành các mảng rời trong `retouch/live.rs`, để ảnh nhiều người không hết bộ nhớ.

## Kiểm tra

1. Mọi thanh về 0: ảnh giống hệt lúc chưa chỉnh.
2. Từng vùng ở mức 100 trên ảnh cận mặt: đúng chỗ, không lem ra ngoài, không thấy viền.
3. Miệng ngậm: "Trắng răng" không đổi gì. Mắt nhắm: không lỗi.
4. Ảnh 8 người: chỉnh một mặt không ảnh hưởng mặt khác; ảnh xem được, không hết bộ nhớ.
5. Đổi tông môi: tông cũ mất hẳn, mức giữ nguyên.
6. Đóng ảnh mở lại: thông số còn nguyên.
