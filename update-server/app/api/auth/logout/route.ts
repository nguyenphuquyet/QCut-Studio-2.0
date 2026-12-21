import { NextResponse } from 'next/server';
import { clearUserCookie } from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST() {
  const res = NextResponse.json({ ok: true });
  res.headers.append('Set-Cookie', clearUserCookie());
  return res;
}
