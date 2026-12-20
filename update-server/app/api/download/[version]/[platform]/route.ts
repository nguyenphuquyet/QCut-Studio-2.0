import { NextResponse } from 'next/server';
import { isPlatformId } from '@/lib/platforms';
import { findReleaseDownload } from '@/lib/store';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';
export const maxDuration = 60;

type DownloadContext = {
  params: Promise<{ version: string; platform: string }>;
};

function contentDisposition(fileName: string): string {
  const fallback = fileName.replace(/[^\x20-\x7E]/g, '_').replace(/["\\]/g, '_');
  return `attachment; filename="${fallback}"; filename*=UTF-8''${encodeURIComponent(fileName)}`;
}

async function proxyDownload(
  request: Request,
  context: DownloadContext,
  method: 'GET' | 'HEAD'
): Promise<Response> {
  const { version, platform } = await context.params;
  if (!isPlatformId(platform)) {
    return NextResponse.json({ error: 'Nền tảng tải xuống không hợp lệ' }, { status: 404 });
  }

  let found: Awaited<ReturnType<typeof findReleaseDownload>>;
  try {
    found = await findReleaseDownload(version, platform);
  } catch {
    return NextResponse.json({ error: 'Không đọc được thông tin phát hành' }, { status: 500 });
  }
  if (!found) {
    return NextResponse.json(
      { error: 'Không tìm thấy tệp tải xuống cho phiên bản này' },
      { status: 404 }
    );
  }

  const sourceUrl = found.download.downloadUrl.trim();
  if (!/^https?:\/\//i.test(sourceUrl)) {
    return NextResponse.json({ error: 'Liên kết tải xuống không hợp lệ' }, { status: 502 });
  }

  const upstreamHeaders = new Headers();
  upstreamHeaders.set('User-Agent', 'QCut-Studio-Download-Proxy/1.0');
  upstreamHeaders.set('Accept', '*/*');
  const range = request.headers.get('range');
  if (range) upstreamHeaders.set('Range', range);

  let upstream: Response;
  try {
    upstream = await fetch(sourceUrl, {
      method,
      headers: upstreamHeaders,
      redirect: 'follow',
      cache: 'no-store',
    });
  } catch {
    return NextResponse.json({ error: 'Không kết nối được máy chủ lưu trữ' }, { status: 502 });
  }

  if (upstream.status !== 200 && upstream.status !== 206 && upstream.status !== 416) {
    return NextResponse.json(
      { error: `Máy chủ lưu trữ trả về HTTP ${upstream.status}` },
      { status: 502 }
    );
  }

  const headers = new Headers();
  headers.set('Content-Type', upstream.headers.get('content-type') || 'application/octet-stream');
  headers.set('Content-Disposition', contentDisposition(found.download.fileName));
  headers.set('Accept-Ranges', upstream.headers.get('accept-ranges') || 'bytes');
  headers.set('X-Content-Type-Options', 'nosniff');
  headers.set('Cache-Control', 'public, max-age=300');
  for (const name of ['content-length', 'content-range', 'etag', 'last-modified']) {
    const value = upstream.headers.get(name);
    if (value) headers.set(name, value);
  }

  if (method === 'HEAD' || upstream.status === 416) {
    return new Response(null, { status: upstream.status, headers });
  }
  return new Response(upstream.body, { status: upstream.status, headers });
}

export async function GET(request: Request, context: DownloadContext) {
  return proxyDownload(request, context, 'GET');
}

export async function HEAD(request: Request, context: DownloadContext) {
  return proxyDownload(request, context, 'HEAD');
}
