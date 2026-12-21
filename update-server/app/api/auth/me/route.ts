import { NextResponse } from 'next/server';
import {
  findUserById,
  publicConfigForUsers,
  publicUser,
  readPlatform,
  requestUserId,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(request: Request) {
  const userId = requestUserId(request);
  if (!userId) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  const data = await readPlatform();
  const user = findUserById(data, userId);
  if (!user) {
    return NextResponse.json({ error: 'Tài khoản không tồn tại' }, { status: 404 });
  }
  const pub = publicConfigForUsers(data.config);
  return NextResponse.json({
    ok: true,
    user: publicUser(user),
    pricing: pub.pricing,
    packages: pub.packages,
    providers: pub.providers,
    aiConfigured: data.config.aiProviders.some(
      (p) =>
        p.enabled &&
        p.baseUrl.trim() &&
        p.models.some((m) => m.enabled && m.model.trim())
    ),
  });
}
