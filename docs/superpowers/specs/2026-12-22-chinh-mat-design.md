# Thiết kế: chỉnh mặt trong RapidRAW Studio

Trạng thái: đã duyệt. Bước 1 và 2 đã xong, tiếp theo là bước 3.

## Mục đích

Sửa ảnh chân dung ngay trong cùng app với chỉnh màu: da, dáng mặt, má, môi, mắt, răng. Hai cách dùng cho cùng một kết quả:

- Kéo thanh trượt trong app.
- Nói với AI ("da mịn hơn chút nhưng vẫn thấy lỗ chân lông", "môi hồng đất"), AI kéo đúng những thanh đó qua MCP.

## Người dùng thấy gì

Một mục **Khuôn mặt** ở cột bên phải. Ảnh nhiều người thì chọn từng mặt hoặc tất cả.

```
Khuôn mặt   [Mặt 1] [Mặt 2] [Tất cả]
Da     Mịn da ----o------ 35     Giữ vân da -------o-- 70
Dáng   Thon má --o-- 10   Cằm --o-- 0   Mũi --o-- 0   Mắt to --o-- 8
Màu    Má hồng   Quầng mắt   Màu môi   Trắng răng   Sáng mắt
```

AI có thêm bốn công cụ MCP:

| Công cụ | Việc |
|---|---|
| `list_faces` | Trả về các mặt trong ảnh, vị trí và cỡ |
| `set_face` | Đặt các thanh trượt ở trên cho một mặt hoặc tất cả |
| `set_body` | Mịn, sáng và đều màu da cổ, tay, chân của mọi người trong ảnh |
| `heal_spots` | Tìm mụn, vết thâm nhỏ trên da và xoá, kèm danh sách để bỏ bớt |

## Cách làm

Đã cân nhắc ba cách:

1. **AI tự vẽ nét cọ** bằng Retouch và Liquify có sẵn. Nhanh có nhất, nhưng nét cọ dễ lem vào mắt, môi, và muốn đổi mức thì phải vẽ lại.
2. **Lớp "khuôn mặt" riêng**, chạy trên bộ xử lý Retouch và Liquify có sẵn. Vùng da lấy từ mặt nạ mặt, độ méo tính từ 478 điểm trên mặt. Kéo thanh trượt là thấy ngay và sửa lại lúc nào cũng được. **Đề xuất cách này.**
3. **AI tạo sinh vẽ lại mặt.** Không chọn: dễ đổi nét mặt, chậm, và mỗi lần ra một kết quả khác nhau.

Theo cách 2:

- **Da:** dùng bộ làm mịn của Retouch, thay nét cọ bằng mặt nạ `faceSkin`. Mặt nạ này đã trừ mắt, lông mày và môi. "Giữ vân da" điều khiển phần chi tiết nhỏ được trộn lại.
- **Dáng:** tính độ dịch chuyển từ các điểm trên mặt rồi đưa vào bộ Liquify. Độ dịch giảm dần về 0 ở ngoài mặt.
- **Màu:** dùng mặt nạ và các thanh màu có sẵn. Chỉ thêm hai vùng mới là `cheeks` và `underEyes`.
- **Mụn:** tìm đốm nhỏ khác màu trong vùng da rồi tạo nét Heal có sẵn.

## Giới hạn

- Mức 100 của phần dáng vẫn là mức nhẹ: má và cằm dịch tối đa khoảng 4% bề ngang mặt, mắt to thêm tối đa khoảng 8%. Đây là số mình tự đặt, sẽ chỉnh lại khi thử trên ảnh thật.
- Mặt quay nghiêng nhiều thì khoá phần dáng, các phần khác vẫn dùng được.
- Không tự xoá nốt ruồi: `heal_spots` chỉ nhận đốm nhỏ và luôn trả danh sách để giữ lại.
- Không làm ở bản đầu: trang điểm mắt, đổi kiểu tóc, chỉnh dáng người.

## Thứ tự làm

Mỗi bước dùng được ngay và xem trên ảnh thật trước khi sang bước sau.

1. Mịn da và `list_faces`, `set_face`.
2. Má, quầng mắt, môi, răng, mắt (phần màu).
3. Thon má, cằm, mũi, mắt to.
4. Xoá mụn.

## Thế nào là đạt

- Phóng 100% vẫn thấy lỗ chân lông ở mức mịn da 35, mắt, môi và lông mày không bị mờ.
- Chỉnh dáng ở mức 100 không làm cong đường thẳng ở nền ngay sau mặt đến mức nhìn ra.
- Ảnh xuất ra giống ảnh xem trong app.
- Kéo mọi thanh về 0 thì ảnh trở lại y như ban đầu.

## Cần từ bạn

Một đến ba ảnh RAW có mặt người để thử, tốt nhất có một ảnh cận mặt và một ảnh hai người trở lên. Ảnh không đưa vào repo.
