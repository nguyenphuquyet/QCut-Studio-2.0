import { NextResponse } from 'next/server';
import {
  createSessionCookie,
  credentialsConfigured,
  verifyCredentials,
} from '@/lib/auth';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(request: Request) {
  if (!credentialsConfigured()) {
    return NextResponse.json(
      {
        error:
          'Máy chủ chưa cấu hình ADMIN_USERNAME và ADMIN_PASSWORD. Hãy đặt biến môi trường trên Vercel.',
      },
      { status: 503 }
    );
  }
  let body: { username?: unknown; password?: unknown };
  try {
    body = (await request.json()) as { username?: unknown; password?: unknown };
  } catch {
    return NextResponse.json({ error: 'Dữ liệu đăng nhập không hợp lệ' }, { status: 400 });
  }
  const username = String(body.username ?? '');
  const password = String(body.password ?? '');
  if (!verifyCredentials(username, password)) {
    return NextResponse.json({ error: 'Sai tài khoản hoặc mật khẩu' }, { status: 401 });
  }
  const response = NextResponse.json({ ok: true, username: username.trim() });
  response.headers.set('Set-Cookie', createSessionCookie());
  return response;
}
