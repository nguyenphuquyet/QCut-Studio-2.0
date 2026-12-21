import { NextResponse } from 'next/server';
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
    return NextResponse.json(releaseJson(release, publicOrigin(request)), {
      headers: CORS_HEADERS,
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Lỗi máy chủ';
    return NextResponse.json({ error: message }, { status: 500, headers: CORS_HEADERS });
  }
}
