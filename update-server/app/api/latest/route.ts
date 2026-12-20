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

export async function GET() {
  try {
    const release = await latestRelease();
    if (!release) {
      return NextResponse.json(
        { error: 'Chưa có bản phát hành nào' },
        { status: 404, headers: CORS_HEADERS }
      );
    }
    return NextResponse.json(releaseJson(release), { headers: CORS_HEADERS });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Lỗi máy chủ';
    return NextResponse.json({ error: message }, { status: 500, headers: CORS_HEADERS });
  }
}
