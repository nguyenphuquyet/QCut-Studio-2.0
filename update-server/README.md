# QCut Studio Update Server

Máy chủ Next.js (App Router) triển khai trên Vercel để phát hành bản cập nhật cho ứng dụng QCut Studio.

## Chức năng

- `/` — trang giới thiệu (landing page) giao diện sáng dùng Ant Design: giới thiệu tính năng, quy trình làm việc, ghi chú phát hành và nút tải bản mới nhất. Không hiển thị liên kết quản trị công khai.
- `GET /api/latest` — API công khai (CORS `*`, `no-store`) trả về bản phát hành cao nhất:
  ```json
  {
    "version": "2.4.0",
    "notes": "Nội dung cập nhật...",
    "downloadUrl": "https://...",
    "fileName": "QCut-Studio-2.4.0-win-x64.msi",
    "sha256": "...",
    "mandatory": false,
    "publishedAt": "2026-12-20T07:00:00.000Z"
  }
  ```
- `/admin` — trang quản trị (Ant Design, giao diện sáng) để đăng nhập, phát hành bản mới, tải file cài đặt lên Vercel Blob hoặc dán URL tải xuống bên ngoài, và xóa bản phát hành.
- `POST /api/admin/login`, `POST /api/admin/logout`, `GET /api/admin/session`
- `GET /api/admin/releases`, `POST /api/admin/releases`, `DELETE /api/admin/releases/[id]`
- `POST /api/upload` — cấp token upload trực tiếp lên Vercel Blob (chỉ khi đã đăng nhập admin).

Ứng dụng QCut Studio gọi `/api/latest` khi khởi động (và khi bấm **Kiểm tra cập nhật** trong Cài đặt → Giao diện). Nếu phiên bản máy chủ cao hơn phiên bản ứng dụng, một hộp thoại căn giữa màn hình hiện ra với nút **Tải xuống** (mở link tải) và **Cập nhật** (tải trong ứng dụng, kiểm tra SHA-256 nếu có rồi mở bộ cài đặt).

## Lưu trữ

- **Khuyến nghị:** bật **Vercel Blob** cho project Vercel (Storage → Blob). Vercel tự thêm biến `BLOB_READ_WRITE_TOKEN`; khi đó admin có thể upload file cài đặt trực tiếp (tối đa 1 GB) và metadata được lưu tại `qcut-updates/releases.json` trên Blob.
- Nếu chưa bật Blob, admin vẫn có thể phát hành bằng cách dán URL tải xuống bên ngoài (CDN, máy chủ lưu trữ riêng...), nhưng trên Vercel metadata chưa lưu được nếu không có Blob.
- Khi chạy local (`npm run dev`) và không có Blob token, dữ liệu được lưu tạm tại `update-server/.data/releases.json`.

## Biến môi trường

Xem `env.example`. Không lưu mật khẩu thật trong mã nguồn; hãy đặt trên Vercel hoặc trong `.env.local` (đã được git bỏ qua).

| Biến | Bắt buộc | Mô tả |
| --- | --- | --- |
| `ADMIN_USERNAME` | Có | Tài khoản quản trị `/admin` |
| `ADMIN_PASSWORD` | Có | Mật khẩu quản trị `/admin` |
| `ADMIN_SESSION_SECRET` | Không | Khóa ký cookie phiên (mặc định dẫn xuất từ `ADMIN_PASSWORD`) |
| `BLOB_READ_WRITE_TOKEN` | Không* | Token Vercel Blob; *cần để upload file trực tiếp và lưu metadata trên Vercel |

## Chạy thử local

```powershell
cd update-server
npm install
Copy-Item env.example .env.local
# Sửa ADMIN_USERNAME / ADMIN_PASSWORD trong .env.local
npm run dev
```

Mở `http://localhost:3000/admin`. Để ứng dụng desktop kiểm tra server local, vào **Cài đặt → Giao diện → URL máy chủ cập nhật** và nhập `http://localhost:3000/api/latest`.

## Triển khai lên Vercel

```powershell
cd update-server
npm install
npm run build
npm install -g vercel
vercel login
vercel link --project qcut-studio-update
vercel env add ADMIN_USERNAME production
vercel env add ADMIN_PASSWORD production
vercel env add ADMIN_SESSION_SECRET production
vercel --prod
```

- Khi được hỏi giá trị `ADMIN_USERNAME`, nhập tài khoản admin bạn muốn dùng (ví dụ `quyetguic`).
- Khi được hỏi `ADMIN_PASSWORD`, nhập mật khẩu admin mạnh (không ghi vào repo).
- Sau khi deploy, vào Vercel Dashboard → project → Storage → tạo Blob store (hoặc chạy `vercel env pull` nếu đã tạo) để bật upload file. Biến `BLOB_READ_WRITE_TOKEN` sẽ tự có trong môi trường Production/Preview/Development.
- Bản production hiện tại: `https://qcut-studio-update.vercel.app` — trang quản trị tại `https://qcut-studio-update.vercel.app/admin`.
- Thư mục `vercel.json` đặt `"framework": "nextjs"` để Vercel nhận diện đúng project Next.js khi deploy bằng CLI.

Nếu project được deploy với tên miền khác `qcut-studio-update.vercel.app`, cập nhật URL kiểm tra mặc định bằng một trong các cách sau:

1. Sửa `DEFAULT_UPDATE_URL` trong `src/update.rs` (và build lại), hoặc
2. Build ứng dụng với biến `QCUT_UPDATE_URL=https://<domain>/api/latest`, hoặc
3. Trong ứng dụng: **Cài đặt → Giao diện → URL máy chủ cập nhật** rồi bấm **Lưu**.

## Quy trình phát hành bản mới

1. Tăng `version` trong `Cargo.toml`, build và tạo gói cài đặt (ví dụ `QCut-Studio-2.4.0-win-x64.msi`).
2. Vào `/admin`, nhập phiên bản (ví dụ `2.4.0`), mô tả thay đổi.
3. Tải file cài đặt lên (nếu bật Vercel Blob) hoặc dán URL tải xuống.
4. Kiểm tra SHA-256 (tự tính khi upload file dưới 256 MB, hoặc dán thủ công).
5. Bấm **Phát hành**. Ứng dụng sẽ tự hiển thị thông báo cập nhật ở lần mở kế tiếp.

## Bảo mật

- Mật khẩu admin chỉ nằm trong biến môi trường, không được commit vào repo.
- Cookie phiên `qcut_admin` có `HttpOnly`, `SameSite=Lax`, `Secure` ở production, ký HMAC-SHA256 và hết hạn sau 7 ngày.
- API `/api/latest` chỉ đọc dữ liệu công khai; mọi API `/api/admin/*` và `/api/upload` đều kiểm tra phiên đăng nhập.
