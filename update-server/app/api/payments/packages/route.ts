import { NextResponse } from 'next/server';
import { publicConfigForUsers, readPlatform } from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET() {
  const data = await readPlatform();
  return NextResponse.json({ ok: true, ...publicConfigForUsers(data.config) });
}
