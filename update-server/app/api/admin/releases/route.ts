import { NextResponse } from 'next/server';
import { isAuthenticated } from '@/lib/auth';
import { addRelease, listReleases, type ReleaseInput } from '@/lib/store';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(request: Request) {
  if (!isAuthenticated(request)) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  try {
    const releases = await listReleases();
    return NextResponse.json({ releases });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Lỗi máy chủ';
    return NextResponse.json({ error: message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  if (!isAuthenticated(request)) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  let body: ReleaseInput;
  try {
    body = (await request.json()) as ReleaseInput;
  } catch {
    return NextResponse.json({ error: 'Dữ liệu không hợp lệ' }, { status: 400 });
  }
  try {
    const release = await addRelease(body);
    return NextResponse.json({ ok: true, release });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không lưu được bản phát hành';
    return NextResponse.json({ error: message }, { status: 400 });
  }
}
