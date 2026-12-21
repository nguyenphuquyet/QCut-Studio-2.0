import type { NextApiRequest, NextApiResponse } from 'next';
import { Readable } from 'node:stream';
import { isPlatformId } from '@/lib/platforms';
import { findReleaseDownload } from '@/lib/store';

// Streaming large installers through a Node API route keeps the upstream
// Content-Length header intact (App Router Response streams drop it on Vercel),
// so the desktop updater can show total size and download progress.
export const config = {
  api: {
    responseLimit: false,
  },
  maxDuration: 60,
};

function contentDisposition(fileName: string): string {
  const fallback = fileName.replace(/[^\x20-\x7E]/g, '_').replace(/["\\]/g, '_');
  return `attachment; filename="${fallback}"; filename*=UTF-8''${encodeURIComponent(fileName)}`;
}

function queryValue(value: string | string[] | undefined): string {
  if (Array.isArray(value)) return value[0] ?? '';
  return value ?? '';
}

export default async function handler(req: NextApiRequest, res: NextApiResponse) {
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.setHeader('Allow', 'GET, HEAD');
    res.status(405).json({ error: 'Phương thức không được hỗ trợ' });
    return;
  }

  const version = queryValue(req.query.version);
  const platform = queryValue(req.query.platform);
  if (!isPlatformId(platform)) {
    res.status(404).json({ error: 'Nền tảng tải xuống không hợp lệ' });
    return;
  }

  let found: Awaited<ReturnType<typeof findReleaseDownload>>;
  try {
    found = await findReleaseDownload(version, platform);
  } catch {
    res.status(500).json({ error: 'Không đọc được thông tin phát hành' });
    return;
  }
  if (!found) {
    res.status(404).json({ error: 'Không tìm thấy tệp tải xuống cho phiên bản này' });
    return;
  }

  const sourceUrl = found.download.downloadUrl.trim();
  if (!/^https?:\/\//i.test(sourceUrl)) {
    res.status(502).json({ error: 'Liên kết tải xuống không hợp lệ' });
    return;
  }

  const method = req.method === 'HEAD' ? 'HEAD' : 'GET';
  const upstreamHeaders = new Headers();
  upstreamHeaders.set('User-Agent', 'QCut-Studio-Download-Proxy/1.0');
  upstreamHeaders.set('Accept', '*/*');
  const range = req.headers.range;
  if (typeof range === 'string' && range.trim()) {
    upstreamHeaders.set('Range', range.trim());
  }

  let upstream: Response;
  try {
    upstream = await fetch(sourceUrl, {
      method,
      headers: upstreamHeaders,
      redirect: 'follow',
      cache: 'no-store',
    });
  } catch {
    res.status(502).json({ error: 'Không kết nối được máy chủ lưu trữ' });
    return;
  }

  if (upstream.status !== 200 && upstream.status !== 206 && upstream.status !== 416) {
    res.status(502).json({ error: `Máy chủ lưu trữ trả về HTTP ${upstream.status}` });
    return;
  }

  res.setHeader(
    'Content-Type',
    upstream.headers.get('content-type') || 'application/octet-stream'
  );
  res.setHeader('Content-Disposition', contentDisposition(found.download.fileName));
  res.setHeader('Accept-Ranges', upstream.headers.get('accept-ranges') || 'bytes');
  res.setHeader('X-Content-Type-Options', 'nosniff');
  // Prevent Vercel from compressing the binary stream: compression drops
  // Content-Length and makes browsers show an unknown file size.
  res.setHeader('Cache-Control', 'public, max-age=300, no-transform');
  res.setHeader('Content-Encoding', 'identity');
  for (const name of ['content-range', 'etag', 'last-modified']) {
    const value = upstream.headers.get(name);
    if (value) res.setHeader(name, value);
  }

  let length = upstream.headers.get('content-length');
  if (!length && method === 'GET' && !range) {
    // Some storages omit Content-Length on streamed GET; ask once with HEAD.
    try {
      const head = await fetch(sourceUrl, {
        method: 'HEAD',
        headers: {
          'User-Agent': 'QCut-Studio-Download-Proxy/1.0',
          Accept: '*/*',
        },
        redirect: 'follow',
        cache: 'no-store',
      });
      const headLength = head.headers.get('content-length');
      if (headLength && /^\d+$/.test(headLength.trim())) {
        length = headLength.trim();
      }
    } catch {
      // Keep streaming without a length header.
    }
  }
  if (length) res.setHeader('Content-Length', length);

  res.statusCode = upstream.status;

  if (method === 'HEAD' || upstream.status === 416 || !upstream.body) {
    res.end();
    return;
  }

  const body = Readable.fromWeb(upstream.body as never);
  body.on('error', () => {
    res.destroy();
  });
  res.on('close', () => {
    body.destroy();
  });
  body.pipe(res);
}
