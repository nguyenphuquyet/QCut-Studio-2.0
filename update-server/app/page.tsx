import Link from 'next/link';
import { latestRelease } from '@/lib/store';

export const dynamic = 'force-dynamic';

export default async function HomePage() {
  let latest = null;
  let error = '';
  try {
    latest = await latestRelease();
  } catch (e) {
    error = e instanceof Error ? e.message : 'Không đọc được dữ liệu';
  }
  return (
    <main className="page">
      <div className="hero">
        <div>
          <h1>QCut Studio Updates</h1>
          <p>Máy chủ phát hành cập nhật cho ứng dụng QCut Studio.</p>
        </div>
        <Link href="/admin" className="pill">
          Trang quản trị
        </Link>
      </div>
      <div className="card">
        <h2>Bản phát hành mới nhất</h2>
        {error ? (
          <div className="alert err">{error}</div>
        ) : latest ? (
          <>
            <p className="sub">
              Phiên bản <strong>v{latest.version}</strong>
              {latest.publishedAt ? ` · ${new Date(latest.publishedAt).toLocaleString('vi-VN')}` : ''}
            </p>
            {latest.notes ? <div className="release-notes">{latest.notes}</div> : null}
            <div className="release-meta">
              Tệp: {latest.fileName || '(không rõ)'}
              <br />
              API: <span className="mono">/api/latest</span>
            </div>
          </>
        ) : (
          <p className="sub">Chưa có bản phát hành nào. Đăng nhập trang quản trị để phát hành bản mới.</p>
        )}
      </div>
    </main>
  );
}
