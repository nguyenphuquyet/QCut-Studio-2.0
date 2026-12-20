import { NextResponse } from 'next/server';
import { isAuthenticated } from '@/lib/auth';
import { removeRelease } from '@/lib/store';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function DELETE(
  request: Request,
  context: { params: Promise<{ id: string }> }
) {
  if (!isAuthenticated(request)) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  const { id } = await context.params;
  try {
    const removed = await removeRelease(id);
    if (!removed) {
      return NextResponse.json({ error: 'Không tìm thấy bản phát hành' }, { status: 404 });
    }
    return NextResponse.json({ ok: true });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không xóa được bản phát hành';
    return NextResponse.json({ error: message }, { status: 500 });
  }
}
