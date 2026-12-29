# Làm bài nhạc đầu tiên với Headroom

Không cần biết nhạc lý. Làm theo từng bước, sai thì bấm **Ctrl+Z**.

## Cài

**Linux:** để các file `headroom-...` trong thư mục Tải xuống rồi chạy:

```
cd ~/Downloads && tar xzf headroom-0.2.0-linux-x86_64.tar.gz && ./headroom-0.2.0-linux-x86_64/install.sh
```

Khi có bản mới chỉ cần tải file nhỏ và chạy lại lệnh đó với số bản mới. Tiếng và bài hát của bạn giữ nguyên.

**Windows:** mở `headroom-...-windows-x64-setup.exe`, rồi mở `headroom-sounds-1-windows-setup.exe`. Windows có thể hỏi vì app chưa ký tên: bấm **More info**, rồi **Run anyway**.

## Kết nối AI cục bộ (MCP)

Mở **Cài đặt → AI / MCP → Kết nối AI** để chọn ứng dụng AI cục bộ, thư mục dự án được phép đọc/ghi và (tuỳ chọn) thư viện âm thanh chỉ đọc. Bấm kiểm tra kết nối để xác minh chương trình MCP thực sự hoạt động; sau đó xem trước và xác nhận cấu hình, hoặc mở Chi tiết cấu hình để sao chép vào ứng dụng AI. Cài đặt khác được giữ nguyên, có bản sao lưu khi cập nhật. Khởi động lại ứng dụng AI để sử dụng các công cụ Headroom. Không có máy chủ nền hoặc cổng mạng; MCP chỉ chạy khi ứng dụng AI gọi nó. Xem [MCP.md](MCP.md) để biết chi tiết.

## Bốn khu vực

| Khu | Để làm gì | Phím |
| --- | --- | --- |
| Rack | Danh sách tiếng. Bấm ô để tạo nhịp | F6 |
| Piano roll | Viết giai điệu và hợp âm | F7 |
| Playlist | Xếp các đoạn thành bài | F5 |
| Mixer | Chỉnh to nhỏ, thêm hiệu ứng | F9 |

## Bài đầu tiên, khoảng 15 phút

1. **Nhịp:** ở Rack, dòng Kick, bấm các ô 1, 5, 9, 13. Dòng Clap, bấm ô 5 và 13. Dòng Hat, bấm chuột phải vào tên rồi chọn **Cách 2 ô**. Bấm phím cách để nghe.
2. **Thêm tiếng:** ở cột trái chọn hình đàn, bấm đúp một nhạc cụ, ví dụ Grand piano.
3. **Hợp âm:** bấm F7. Những hàng sáng là nốt hợp với bài, nên đặt vào đó là khó sai. Đặt 3 nốt chồng lên nhau, cách nhau một hàng sáng.
4. **Đoạn mới:** bấm F4 để tạo pattern mới, viết đoạn khác vào đó.
5. **Xếp bài:** bấm F5, chọn pattern ở trên rồi bấm vào playlist để đặt. Lặp lại đoạn hay, bỏ trống vài chỗ cho bài thở. Chuyển nút **Pattern** thành **Bài hát** để nghe cả bài.
6. **Chỉnh:** bấm F9. Kéo thanh cho kick và giọng chính nghe rõ nhất. Đèn đỏ ở Master nghĩa là quá to.
7. **Xuất:** vào menu, chọn Xuất. MP3 để gửi bạn bè, WAV để dựng video.

## Học bằng tai

Để chuột yên trên một nút: phía dưới bảng hiện nó làm gì, kèm nút phát thử mức thấp, đang dùng và mức cao. Hiệu ứng thì có nút nghe **Không có** và **Có**. Bài của bạn không bị đổi.

Ba bài mẫu nằm trong menu. Mở ra, bấm phím cách, rồi thử tắt từng tiếng bằng chấm xanh để nghe nó góp gì cho bài.

## Độ trễ

Vào Cài đặt, bấm **Tìm độ trễ thấp nhất mà vẫn sạch** trong lúc phát bài nặng nhất. App tự thử và giữ mức tốt nhất cho máy bạn. Nghe lụp bụp thì chọn mức cao hơn một nấc.

## Plugin

App tự tìm CLAP và VST3 đã cài. Airwindows có sẵn. Surge XT có sẵn trên Linux; trên Windows thì cài bộ của Surge XT, app tự thấy. Plugin chỉ có bản Windows trên Linux thì cần Wine với yabridge, chạy được hay không tùy từng plugin. Plugin nào bị treo hay tắt ngang thì bài vẫn phát, bấm **Mở lại** là xong.

## Đàn MIDI

Cắm vào là chơi được ngay tiếng đang chọn. Bấm nút đỏ để thu. Bấm chuột phải vào một nút trong app, chọn **Nối với một nút trên đàn**, rồi vặn nút trên đàn.

## Khi app tắt ngang

App tự giữ bản nháp. Mở lại, nó hỏi có lấy lại bài không.

## Sửa code và cập nhật

`./up.sh` (Windows: `up.cmd`) gộp file cập nhật `.bundle` trong thư mục Tải xuống rồi đẩy lên GitHub, hỏi trước mỗi bước.

## Kết nối AI agent qua MCP

Từ phiên bản 0.2.1, Headroom có chương trình Rust `headroom-mcp` riêng. Chương trình không chạy nền, không mở cổng mạng hay thiết bị âm thanh; ứng dụng AI tự khởi chạy khi cần và đóng khi ngắt kết nối. Cấu hình đúng thư mục dự án và thư viện âm thanh qua `--root`/`--library`. Xem [MCP.md](MCP.md) để biết cấu hình, quy trình chỉnh sửa có undo, render, kiểm tra âm lượng và lưu an toàn.
