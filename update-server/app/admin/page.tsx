'use client';

import { useCallback, useEffect, useState } from 'react';
import { upload } from '@vercel/blob/client';

interface Release {
  id: string;
  version: string;
  notes: string;
  downloadUrl: string;
  fileName: string;
  sha256: string;
  mandatory: boolean;
  publishedAt: string;
}

interface SessionInfo {
  authenticated: boolean;
  username: string | null;
  credentialsConfigured: boolean;
  blobEnabled: boolean;
}

async function sha256Hex(file: File): Promise<string | null> {
  if (!globalThis.crypto?.subtle) return null;
  if (file.size > 256 * 1024 * 1024) return null;
  try {
    const buf = await file.arrayBuffer();
    const digest = await crypto.subtle.digest('SHA-256', buf);
    return Array.from(new Uint8Array(digest))
      .map((b) => b.toString(16).padStart(2, '0'))
      .join('');
  } catch {
    return null;
  }
}

function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  return `${value.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

export default function AdminPage() {
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [loadingSession, setLoadingSession] = useState(true);

  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [loggingIn, setLoggingIn] = useState(false);

  const [releases, setReleases] = useState<Release[]>([]);
  const [loadingReleases, setLoadingReleases] = useState(false);

  const [version, setVersion] = useState('');
  const [notes, setNotes] = useState('');
  const [downloadUrl, setDownloadUrl] = useState('');
  const [fileName, setFileName] = useState('');
  const [sha256, setSha256] = useState('');
  const [mandatory, setMandatory] = useState(false);
  const [publishing, setPublishing] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [uploadPercent, setUploadPercent] = useState(0);
  const [uploadedName, setUploadedName] = useState('');

  const [error, setError] = useState('');
  const [message, setMessage] = useState('');
  const [apiUrl, setApiUrl] = useState('/api/latest');
  const [copied, setCopied] = useState(false);

  const loadSession = useCallback(async () => {
    setLoadingSession(true);
    try {
      const res = await fetch('/api/admin/session', { cache: 'no-store' });
      const data = (await res.json()) as SessionInfo;
      setSession(data);
      if (data.authenticated) {
        setUsername(data.username ?? '');
      }
    } catch {
      setError('Không kết nối được máy chủ');
    } finally {
      setLoadingSession(false);
    }
  }, []);

  const loadReleases = useCallback(async () => {
    setLoadingReleases(true);
    try {
      const res = await fetch('/api/admin/releases', { cache: 'no-store' });
      if (res.status === 401) {
        await loadSession();
        return;
      }
      const data = (await res.json()) as { releases?: Release[]; error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không tải được danh sách');
      setReleases(data.releases ?? []);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không tải được danh sách bản phát hành');
    } finally {
      setLoadingReleases(false);
    }
  }, [loadSession]);

  useEffect(() => {
    setApiUrl(`${window.location.origin}/api/latest`);
    void loadSession();
  }, [loadSession]);

  useEffect(() => {
    if (session?.authenticated) {
      void loadReleases();
    }
  }, [session?.authenticated, loadReleases]);

  async function handleLogin(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setMessage('');
    setLoggingIn(true);
    try {
      const res = await fetch('/api/admin/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username, password }),
      });
      const data = (await res.json()) as { ok?: boolean; error?: string; username?: string };
      if (!res.ok) throw new Error(data.error ?? 'Đăng nhập thất bại');
      setPassword('');
      setSession((prev) => ({
        authenticated: true,
        username: data.username ?? username,
        credentialsConfigured: prev?.credentialsConfigured ?? true,
        blobEnabled: prev?.blobEnabled ?? false,
      }));
      await loadSession();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Đăng nhập thất bại');
    } finally {
      setLoggingIn(false);
    }
  }

  async function handleLogout() {
    try {
      await fetch('/api/admin/logout', { method: 'POST' });
    } catch {
      // ignore
    }
    setReleases([]);
    setSession((prev) =>
      prev
        ? { ...prev, authenticated: false, username: null }
        : { authenticated: false, username: null, credentialsConfigured: true, blobEnabled: false }
    );
  }

  async function handleFileSelected(file: File | null) {
    if (!file) return;
    setError('');
    setMessage('');
    if (!session?.blobEnabled) {
      setError('Vercel Blob chưa được cấu hình. Hãy dán URL tải xuống hoặc bật Blob store trên Vercel.');
      return;
    }
    setUploading(true);
    setUploadPercent(0);
    setUploadedName('');
    try {
      const safeName = file.name.replace(/[^A-Za-z0-9._-]/g, '_');
      const pathname = `qcut-updates/files/${Date.now()}-${safeName}`;
      const blob = await upload(pathname, file, {
        access: 'public',
        handleUploadUrl: '/api/upload',
        onUploadProgress: (event) => {
          if (typeof event.percentage === 'number') {
            setUploadPercent(Math.round(event.percentage));
          }
        },
      });
      setDownloadUrl(blob.url);
      setFileName(file.name);
      setUploadPercent(100);
      setUploadedName(file.name);
      const hash = await sha256Hex(file);
      if (hash) setSha256(hash);
      setMessage(
        `Đã tải lên ${file.name} (${formatSize(file.size)}).${hash ? ' Đã tự tính SHA-256.' : ''}`
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Upload file thất bại');
    } finally {
      setUploading(false);
    }
  }

  async function handlePublish(e: React.FormEvent) {
    e.preventDefault();
    setError('');
    setMessage('');
    setPublishing(true);
    try {
      const res = await fetch('/api/admin/releases', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          version,
          notes,
          downloadUrl,
          fileName,
          sha256,
          mandatory,
        }),
      });
      const data = (await res.json()) as { ok?: boolean; error?: string; release?: Release };
      if (!res.ok) throw new Error(data.error ?? 'Không phát hành được');
      setMessage(`Đã phát hành phiên bản v${data.release?.version ?? version}.`);
      setVersion('');
      setNotes('');
      setDownloadUrl('');
      setFileName('');
      setSha256('');
      setMandatory(false);
      setUploadedName('');
      setUploadPercent(0);
      await loadReleases();
    } catch (e2) {
      setError(e2 instanceof Error ? e2.message : 'Không phát hành được');
    } finally {
      setPublishing(false);
    }
  }

  async function handleDelete(release: Release) {
    if (!window.confirm(`Xóa bản phát hành v${release.version}?`)) return;
    setError('');
    setMessage('');
    try {
      const res = await fetch(`/api/admin/releases/${release.id}`, { method: 'DELETE' });
      const data = (await res.json()) as { ok?: boolean; error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không xóa được');
      setMessage(`Đã xóa phiên bản v${release.version}.`);
      await loadReleases();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không xóa được');
    }
  }

  async function handleCopyApi() {
    try {
      await navigator.clipboard.writeText(apiUrl);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      setError('Không sao chép được URL');
    }
  }

  if (loadingSession) {
    return (
      <main className="center-page">
        <div className="card login-card">
          <p className="sub">Đang tải...</p>
        </div>
      </main>
    );
  }

  if (!session?.authenticated) {
    return (
      <main className="center-page">
        <form className="card login-card" onSubmit={handleLogin}>
          <h2>Quản trị cập nhật</h2>
          <p className="sub">Đăng nhập để phát hành phiên bản mới cho QCut Studio.</p>
          {!session?.credentialsConfigured ? (
            <div className="alert err">
              Máy chủ chưa cấu hình tài khoản admin. Hãy đặt biến môi trường{' '}
              <span className="mono">ADMIN_USERNAME</span> và{' '}
              <span className="mono">ADMIN_PASSWORD</span> trên Vercel.
            </div>
          ) : null}
          {error ? <div className="alert err">{error}</div> : null}
          <div className="field">
            <label htmlFor="admin-user">Tài khoản</label>
            <input
              id="admin-user"
              type="text"
              autoComplete="username"
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              required
            />
          </div>
          <div className="field">
            <label htmlFor="admin-pass">Mật khẩu</label>
            <input
              id="admin-pass"
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              required
            />
          </div>
          <div className="row tight">
            <button className="btn primary" type="submit" disabled={loggingIn}>
              {loggingIn ? 'Đang đăng nhập...' : 'Đăng nhập'}
            </button>
            <a href="/">Về trang chủ</a>
          </div>
        </form>
      </main>
    );
  }

  const latestId = releases[0]?.id;

  return (
    <main className="page">
      <div className="hero">
        <div>
          <h1>Quản trị cập nhật</h1>
          <p>
            Xin chào <strong>{session.username}</strong> · Phiên bản mới nhất tự động được trả về tại{' '}
            <span className="mono">/api/latest</span>
          </p>
        </div>
        <div className="row tight">
          <span className={`pill ${session.blobEnabled ? 'ok' : 'warn'}`}>
            {session.blobEnabled ? 'Vercel Blob: sẵn sàng' : 'Vercel Blob: chưa bật'}
          </span>
          <button className="btn small" onClick={handleLogout} type="button">
            Đăng xuất
          </button>
        </div>
      </div>

      {error ? <div className="alert err">{error}</div> : null}
      {message ? <div className="alert ok">{message}</div> : null}

      <div className="grid">
        <form className="card" onSubmit={handlePublish}>
          <h2>Phát hành phiên bản mới</h2>
          <p className="sub">
            Nhập phiên bản và tải lên file cài đặt (khi bật Vercel Blob) hoặc dán URL tải xuống bên
            ngoài (GitHub Releases, Google Drive...).
          </p>

          <div className="row">
            <div className="field">
              <label htmlFor="rel-version">Phiên bản</label>
              <input
                id="rel-version"
                type="text"
                placeholder="2.4.0"
                value={version}
                onChange={(e) => setVersion(e.target.value)}
                required
              />
            </div>
            <div className="field">
              <label htmlFor="rel-file">Tên file (tùy chọn)</label>
              <input
                id="rel-file"
                type="text"
                placeholder="QCut-Studio-2.4.0-win-x64.msi"
                value={fileName}
                onChange={(e) => setFileName(e.target.value)}
              />
            </div>
          </div>

          <div className="field">
            <label>File cài đặt</label>
            <div className={`upload-zone ${session.blobEnabled ? '' : 'disabled'}`}>
              {session.blobEnabled ? (
                <>
                  <input
                    type="file"
                    disabled={uploading}
                    onChange={(e) => {
                      const file = e.target.files?.[0] ?? null;
                      void handleFileSelected(file);
                      e.target.value = '';
                    }}
                  />
                  <div className="hint mt-12">
                    File tối đa 1 GB, được tải trực tiếp lên Vercel Blob. SHA-256 được tự tính cho file
                    dưới 256 MB.
                  </div>
                  {uploading ? (
                    <>
                      <div className="progress">
                        <div style={{ width: `${uploadPercent}%` }} />
                      </div>
                      <div className="hint mt-12">Đang tải lên... {uploadPercent}%</div>
                    </>
                  ) : null}
                  {uploadedName ? (
                    <div className="hint mt-12">Đã tải lên: {uploadedName}</div>
                  ) : null}
                </>
              ) : (
                <div className="hint">
                  Chưa cấu hình Vercel Blob. Hãy bật Blob store trong project Vercel để upload file
                  trực tiếp, hoặc dán URL tải xuống bên dưới.
                </div>
              )}
            </div>
          </div>

          <div className="field">
            <label htmlFor="rel-url">URL tải xuống</label>
            <input
              id="rel-url"
              type="url"
              placeholder="https://..."
              value={downloadUrl}
              onChange={(e) => setDownloadUrl(e.target.value)}
              required
            />
            <span className="hint">
              Ứng dụng dùng URL này cho nút “Tải xuống” và nút “Cập nhật”.
            </span>
          </div>

          <div className="field">
            <label htmlFor="rel-notes">Mô tả thay đổi</label>
            <textarea
              id="rel-notes"
              placeholder="Các tính năng mới, sửa lỗi..."
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
            />
          </div>

          <div className="field">
            <label htmlFor="rel-sha">SHA-256 (tùy chọn)</label>
            <input
              id="rel-sha"
              type="text"
              className="mono"
              placeholder="64 ký tự hex"
              value={sha256}
              onChange={(e) => setSha256(e.target.value)}
            />
            <span className="hint">
              Nếu có, ứng dụng sẽ kiểm tra mã băm sau khi tải và hủy nếu không khớp.
            </span>
          </div>

          <label className="checkbox">
            <input
              type="checkbox"
              checked={mandatory}
              onChange={(e) => setMandatory(e.target.checked)}
            />
            Bắt buộc cập nhật
          </label>

          <button
            className="btn primary"
            type="submit"
            disabled={publishing || uploading || !downloadUrl || !version}
          >
            {publishing ? 'Đang phát hành...' : 'Phát hành'}
          </button>
        </form>

        <div className="card">
          <h2>Đã phát hành</h2>
          <p className="sub">
            Ứng dụng tự so sánh phiên bản với phiên bản cao nhất trong danh sách.
          </p>
          <div className="field">
            <label>URL kiểm tra cập nhật</label>
            <div className="row tight">
              <input
                type="text"
                readOnly
                className="mono"
                value={apiUrl}
                style={{ flex: '1 1 220px' }}
              />
              <button className="btn small" type="button" onClick={handleCopyApi}>
                {copied ? 'Đã sao chép' : 'Sao chép'}
              </button>
            </div>
          </div>

          {loadingReleases ? <p className="sub">Đang tải danh sách...</p> : null}
          {!loadingReleases && releases.length === 0 ? (
            <p className="sub">Chưa có bản phát hành nào.</p>
          ) : null}

          <div className="release-list">
            {releases.map((release) => (
              <div className="release-item" key={release.id}>
                <div className="release-head">
                  <strong>v{release.version}</strong>
                  {release.id === latestId ? <span className="pill ok">Mới nhất</span> : null}
                  {release.mandatory ? <span className="pill warn">Bắt buộc</span> : null}
                </div>
                <div className="release-meta">
                  {release.fileName || '(không rõ tên file)'}
                  {release.publishedAt
                    ? ` · ${new Date(release.publishedAt).toLocaleString('vi-VN')}`
                    : ''}
                </div>
                {release.notes ? <div className="release-notes">{release.notes}</div> : null}
                <div className="release-meta mono">{release.downloadUrl}</div>
                {release.sha256 ? (
                  <div className="release-meta mono">SHA-256: {release.sha256}</div>
                ) : null}
                <div className="release-actions">
                  <a
                    className="btn small"
                    href={release.downloadUrl}
                    target="_blank"
                    rel="noreferrer"
                    style={{ textDecoration: 'none' }}
                  >
                    Mở link
                  </a>
                  <button
                    className="btn small danger"
                    type="button"
                    onClick={() => handleDelete(release)}
                  >
                    Xóa
                  </button>
                </div>
              </div>
            ))}
          </div>
          <div className="footer-note">
            QCut Studio gọi <span className="mono">GET /api/latest</span> khi khởi động và hiển thị
            hộp thoại cập nhật ở giữa màn hình nếu phiên bản máy chủ cao hơn phiên bản ứng dụng.
          </div>
        </div>
      </div>
    </main>
  );
}
