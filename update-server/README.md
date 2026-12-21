# QCut Studio Update Server

Máy chủ Next.js (App Router) triển khai trên Vercel để phát hành bản cập nhật cho ứng dụng QCut Studio.

## Chức năng

- `/` — trang giới thiệu (landing page) giao diện sáng dùng Ant Design: giới thiệu tính năng, quy trình làm việc, ghi chú phát hành và mục **Chọn nền tảng** với 4 lựa chọn: Windows x64, Linux x64, macOS arm64 (Apple Silicon), macOS Intel x86_64. Không hiển thị liên kết quản trị công khai.
- `GET /api/latest` — API công khai (CORS `*`, `no-store`) trả về bản phát hành cao nhất. `downloadUrl` / `downloads[].downloadUrl` là đường dẫn proxy của máy chủ (không trả về link gốc):
  ```json
  {
    "version": "1.0.0",
    "notes": "Nội dung cập nhật...",
    "downloadUrl": "https://qcut-studio-update.vercel.app/api/download/1.0.0/windows-x64",
    "fileName": "QCut-Studio-1.0.0-win-x64.msi",
    "sha256": "...",
    "mandatory": false,
    "publishedAt": "2026-12-20T07:00:00.000Z",
    "downloads": [
      {
        "platform": "windows-x64",
        "downloadUrl": "https://qcut-studio-update.vercel.app/api/download/1.0.0/windows-x64",
        "fileName": "QCut-Studio-1.0.0-win-x64.msi",
        "sha256": "..."
      }
    ]
  }
  ```
  Các giá trị `platform`: `windows-x64`, `linux-x64`, `macos-arm64`, `macos-x86_64`. Trường `downloadUrl` cấp cao nhất là bản Windows x64 (hoặc nền tảng đầu tiên có sẵn) để tương thích với ứng dụng cũ.
- `GET /api/download/[version]/[platform]` — proxy tải xuống. Route tra cứu bản phát hành và URL nguồn trong kho lưu trữ phía máy chủ rồi tải/stream tệp từ link gốc về trình duyệt hoặc ứng dụng (hỗ trợ `Range` và `HEAD`). Người dùng chỉ thấy link proxy; URL gốc không xuất hiện trong HTML landing hay JSON công khai, và đây không phải open proxy vì chỉ tải các URL đã được admin lưu cho đúng phiên bản + nền tảng.
- `/admin` — trang quản trị (Ant Design, giao diện sáng) để đăng nhập, phát hành bản mới, tải file cài đặt lên Vercel Blob hoặc dán URL nguồn riêng cho từng nền tảng, xem link proxy và xóa bản phát hành.
- `POST /api/admin/login`, `POST /api/admin/logout`, `GET /api/admin/session`
- `GET /api/admin/releases`, `POST /api/admin/releases`, `DELETE /api/admin/releases/[id]`
- `POST /api/upload` — cấp token upload trực tiếp lên Vercel Blob (chỉ khi đã đăng nhập admin).

Ứng dụng QCut Studio gọi `/api/latest` khi khởi động (và khi bấm **Kiểm tra cập nhật** trong Cài đặt → Giao diện). Nếu phiên bản máy chủ cao hơn phiên bản ứng dụng, một hộp thoại căn giữa màn hình hiện ra với nút **Tải xuống** (mở link proxy) và **Cập nhật** (tải qua proxy trong ứng dụng, chọn đúng tệp theo hệ điều hành/kiến trúc, kiểm tra SHA-256 nếu có rồi mở bộ cài đặt).

## QCut AI: tài khoản, token, proxy AI & thanh toán

Máy chủ này cũng là backend cho QCut AI (dùng chung Vercel Blob/local `.data/platform.json`):

- **Tài khoản người dùng:** `POST /api/auth/register` (email, password, name) tặng token miễn phí theo cấu hình; `POST /api/auth/login`, `POST /api/auth/logout`, `GET /api/auth/me` (trả token còn lại, `usagePercent`, tổng token input/output, giá token, gói nạp, provider thanh toán). App lưu token đăng nhập trong `<data>/account.json` và gửi `Authorization: Bearer <token>`.
- **Proxy AI nền tảng:** `POST /api/ai/chat/completions` (OpenAI-compatible) yêu cầu đăng nhập; server thử lần lượt danh sách `aiProviders` (mỗi nhà cung cấp có nhiều `models`, sắp theo thứ tự ưu tiên) — model/provider lỗi/hết quota/bị rate limit sẽ tự chuyển sang model kế tiếp rồi sang nhà cung cấp kế tiếp và tạm cooldown — rồi trừ chi phí theo bảng giá VND/1M token vào/ra (`inputVndPer1m`/`outputVndPer1m`), cộng dồn thống kê input/output và trả thêm `qcutProvider` + `qcutUsage`. App chọn "Dùng model AI của nền tảng QCut AI" trong tab Dịch để gọi route này.
- **Thanh toán mua token:** `GET /api/payments/packages`, `POST /api/payments/create` (packageId, provider), `GET /api/payments/status/[id]`, webhook `POST /api/payments/webhook/[provider]` cho `sepay`, `gpmpay`, `payos`, `tinopay`. SePay dùng VietQR + webhook chuyển khoản; PayOS dùng API v2 + chữ ký HMAC; GPMPay/TinoPay dùng endpoint + secret cấu hình trong admin (payload `{orderCode, amount, description, returnUrl, signature}`, webhook xác thực secret và cộng token khi giao dịch thành công).
- **Trang quản trị:** `/admin/platform` (cần đăng nhập admin) cấu hình giá token đầu vào/đầu ra, token tặng đăng ký, các gói token, API AI upstream (baseUrl/apiKey/model), bật/tắt và cấu hình 4 cổng thanh toán, xem người dùng/giao dịch và cộng/trừ token thủ công. API tương ứng: `GET/POST /api/admin/platform`.
- **Mã hóa:** mật khẩu người dùng băm scrypt; API key AI và secret thanh toán được mã hóa AES-256-GCM trước khi ghi vào kho lưu trữ. Đặt `USER_SESSION_SECRET` và `PLATFORM_DATA_SECRET` (hoặc `ADMIN_SESSION_SECRET`) trên Vercel.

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
| `NEXT_PUBLIC_SITE_URL` | Không | URL công khai của site (ví dụ `https://qcut-studio-update.vercel.app`) dùng để dựng link proxy tuyệt đối trong `/api/latest`; nếu bỏ trống sẽ lấy theo request |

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

1. Tăng `version` trong `Cargo.toml`, build và tạo các gói cài đặt cho từng nền tảng (ví dụ `QCut-Studio-1.0.0-win-x64.msi`, `QCut-Studio-1.0.0-linux-x64.tar.gz`, `QCut-Studio-1.0.0-macos-arm64.zip`, `QCut-Studio-1.0.0-macos-x86_64.zip`).
2. Vào `/admin`, nhập phiên bản (ví dụ `1.0.0`) và mô tả thay đổi.
3. Với từng nền tảng cần phát hành: tải file cài đặt lên Vercel Blob hoặc dán URL nguồn lưu trữ. Có thể phát hành một hoặc nhiều nền tảng trong cùng phiên bản.
4. Kiểm tra SHA-256 (tự tính khi upload file dưới 256 MB, hoặc dán thủ công).
5. Bấm **Phát hành**. Trang giới thiệu và `/api/latest` sẽ trả về link proxy `/api/download/<version>/<platform>` cho từng nền tảng; ứng dụng tự hiển thị thông báo cập nhật ở lần mở kế tiếp.

## Bảo mật

- Mật khẩu admin chỉ nằm trong biến môi trường, không được commit vào repo.
- Cookie phiên `qcut_admin` có `HttpOnly`, `SameSite=Lax`, `Secure` ở production, ký HMAC-SHA256 và hết hạn sau 7 ngày.
- API `/api/latest` chỉ đọc dữ liệu công khai; mọi API `/api/admin/*` và `/api/upload` đều kiểm tra phiên đăng nhập.
