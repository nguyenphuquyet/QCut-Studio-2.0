import { NextResponse } from 'next/server';
import { findUserById, publicUser, readPlatform, requestUserId } from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(request: Request, context: { params: Promise<{ id: string }> }) {
  const userId = requestUserId(request);
  if (!userId) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  const { id } = await context.params;
  const data = await readPlatform();
  const tx = data.transactions.find((t) => t.id === id && t.userId === userId);
  if (!tx) {
    return NextResponse.json({ error: 'Không tìm thấy giao dịch' }, { status: 404 });
  }
  const user = findUserById(data, userId);
  return NextResponse.json({
    ok: true,
    transaction: tx,
    user: user ? publicUser(user) : null,
  });
}
