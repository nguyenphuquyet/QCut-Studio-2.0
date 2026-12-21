import crypto from 'node:crypto';
import { NextResponse } from 'next/server';
import {
  createUserCookie,
  createUserToken,
  findUserByEmail,
  hashPassword,
  isValidEmail,
  normalizeEmail,
  publicUser,
  readPlatform,
  updatePlatform,
  type PlatformUser,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(request: Request) {
  let body: { email?: string; password?: string; name?: string };
  try {
    body = (await request.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: 'Dữ liệu không hợp lệ' }, { status: 400 });
  }
  const email = normalizeEmail(String(body.email ?? ''));
  const password = String(body.password ?? '');
  const name = String(body.name ?? '').trim();
  if (!isValidEmail(email)) {
    return NextResponse.json({ error: 'Email không hợp lệ' }, { status: 400 });
  }
  if (password.length < 6) {
    return NextResponse.json({ error: 'Mật khẩu phải có ít nhất 6 ký tự' }, { status: 400 });
  }
  const existing = await readPlatform();
  if (findUserByEmail(existing, email)) {
    return NextResponse.json({ error: 'Email đã được đăng ký' }, { status: 409 });
  }
  try {
    const result = await updatePlatform((data) => {
      if (findUserByEmail(data, email)) {
        throw new Error('Email đã được đăng ký');
      }
      const { salt, hash } = hashPassword(password);
      const freeTokens = Math.max(0, data.config.pricing.freeTokensOnSignup || 0);
      const user: PlatformUser = {
        id: crypto.randomUUID(),
        email,
        name: name || email.split('@')[0],
        passwordSalt: salt,
        passwordHash: hash,
        tokens: freeTokens,
        freeTokensClaimed: freeTokens > 0,
        totalInputTokens: 0,
        totalOutputTokens: 0,
        tokensSpent: 0,
        tokensPurchased: 0,
        createdAt: new Date().toISOString(),
      };
      data.users.push(user);
      return user;
    });
    const token = createUserToken(result.id);
    const res = NextResponse.json({
      ok: true,
      token,
      user: publicUser(result),
      freeTokens: Math.max(0, existing.config.pricing.freeTokensOnSignup || 0),
    });
    res.headers.append('Set-Cookie', createUserCookie(token));
    return res;
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không đăng ký được';
    const status = message.includes('đã được đăng ký') ? 409 : 500;
    return NextResponse.json({ error: message }, { status });
  }
}
