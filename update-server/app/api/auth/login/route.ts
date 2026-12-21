import { NextResponse } from 'next/server';
import {
  createUserCookie,
  createUserToken,
  findUserByEmail,
  normalizeEmail,
  publicUser,
  readPlatform,
  verifyPassword,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(request: Request) {
  let body: { email?: string; password?: string };
  try {
    body = (await request.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: 'Dữ liệu không hợp lệ' }, { status: 400 });
  }
  const email = normalizeEmail(String(body.email ?? ''));
  const password = String(body.password ?? '');
  if (!email || !password) {
    return NextResponse.json({ error: 'Nhập email và mật khẩu' }, { status: 400 });
  }
  const data = await readPlatform();
  const user = findUserByEmail(data, email);
  if (!user || !verifyPassword(password, user.passwordSalt, user.passwordHash)) {
    return NextResponse.json({ error: 'Email hoặc mật khẩu không đúng' }, { status: 401 });
  }
  const token = createUserToken(user.id);
  const res = NextResponse.json({ ok: true, token, user: publicUser(user) });
  res.headers.append('Set-Cookie', createUserCookie(token));
  return res;
}
