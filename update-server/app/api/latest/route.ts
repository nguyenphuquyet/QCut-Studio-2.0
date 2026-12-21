import { NextResponse } from 'next/server';
import { githubFallbackDownloads } from '@/lib/github';
import { PLATFORM_IDS, type PlatformId } from '@/lib/platforms';
import { latestRelease, releaseJson } from '@/lib/store';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

const CORS_HEADERS: Record<string, string> = {
  'Access-Control-Allow-Origin': '*',
  'Access-Control-Allow-Methods': 'GET, OPTIONS',
  'Access-Control-Allow-Headers': 'Content-Type, Accept',
  'Cache-Control': 'no-store, max-age=0',
};

export async function OPTIONS() {
  return new NextResponse(null, { status: 204, headers: CORS_HEADERS });
}

function publicOrigin(request: Request): string {
  const configured = (process.env.NEXT_PUBLIC_SITE_URL ?? '').trim();
  if (/^https?:\/\//i.test(configured)) {
    return configured.replace(/\/+$/, '');
  }
  const url = new URL(request.url);
  const forwardedProto = request.headers.get('x-forwarded-proto')?.split(',')[0]?.trim();
  const forwardedHost = request.headers.get('x-forwarded-host')?.split(',')[0]?.trim();
  const proto = forwardedProto || url.protocol.replace(':', '');
  const host = forwardedHost || request.headers.get('host') || url.host;
  return `${proto}://${host}`;
}

export async function GET(request: Request) {
  try {
    const release = await latestRelease();
    if (!release) {
      return NextResponse.json(
        { error: 'Chưa có bản phát hành nào' },
        { status: 404, headers: CORS_HEADERS }
      );
    }
    const payload = releaseJson(release, publicOrigin(request));
    const have = new Set<string>(payload.downloads.map((item) => item.platform));
    const missing = PLATFORM_IDS.filter((platform) => !have.has(platform));
    if (missing.length > 0) {
      // Admin releases may only contain the Windows installer; fill the
      // remaining platforms from the matching GitHub Release so in-app
      // updates also work on macOS and Linux.
      const fallback = await githubFallbackDownloads(release.version, missing as PlatformId[]);
      for (const platform of missing) {
        const extra = fallback[platform];
        if (extra && !have.has(platform)) {
          payload.downloads.push(extra);
          have.add(platform);
        }
      }
      payload.downloads.sort(
        (a, b) =>
          PLATFORM_IDS.indexOf(a.platform) - PLATFORM_IDS.indexOf(b.platform)
      );
    }
    return NextResponse.json(payload, {
      headers: CORS_HEADERS,
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Lỗi máy chủ';
    return NextResponse.json({ error: message }, { status: 500, headers: CORS_HEADERS });
  }
}
