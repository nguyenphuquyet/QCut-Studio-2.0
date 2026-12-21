import { NextResponse } from 'next/server';
import { isAuthenticated } from '@/lib/auth';
import {
  findUserById,
  publicUser,
  readPlatform,
  updatePlatform,
  type PlatformConfig,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(request: Request) {
  if (!isAuthenticated(request)) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  try {
    const data = await readPlatform();
    return NextResponse.json({
      ok: true,
      config: data.config,
      users: data.users
        .map((u) => ({
          ...publicUser(u),
          freeTokensClaimed: u.freeTokensClaimed,
        }))
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt)),
      transactions: [...data.transactions].sort((a, b) =>
        b.createdAt.localeCompare(a.createdAt)
      ),
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không đọc được dữ liệu';
    return NextResponse.json({ error: message }, { status: 500 });
  }
}

export async function POST(request: Request) {
  if (!isAuthenticated(request)) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  let body: {
    action?: string;
    config?: PlatformConfig;
    userId?: string;
    delta?: number;
  };
  try {
    body = (await request.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: 'Dữ liệu không hợp lệ' }, { status: 400 });
  }
  try {
    if (body.action === 'adjustTokens') {
      const userId = String(body.userId ?? '');
      const delta = Number(body.delta ?? 0);
      if (!userId || !Number.isFinite(delta) || delta === 0) {
        return NextResponse.json({ error: 'Thiếu userId hoặc delta không hợp lệ' }, { status: 400 });
      }
      await updatePlatform((data) => {
        const user = findUserById(data, userId);
        if (!user) throw new Error('Không tìm thấy người dùng');
        user.tokens = Math.max(0, Math.round((user.tokens + delta) * 10000) / 10000);
        if (delta > 0) {
          user.tokensPurchased = Math.round((user.tokensPurchased + delta) * 10000) / 10000;
        }
      });
    } else if (body.config && typeof body.config === 'object') {
      await updatePlatform((data) => {
        data.config = body.config as PlatformConfig;
      });
    } else {
      return NextResponse.json({ error: 'Thiếu cấu hình cần cập nhật' }, { status: 400 });
    }
    const data = await readPlatform();
    return NextResponse.json({
      ok: true,
      config: data.config,
      users: data.users
        .map((u) => ({
          ...publicUser(u),
          freeTokensClaimed: u.freeTokensClaimed,
        }))
        .sort((a, b) => b.createdAt.localeCompare(a.createdAt)),
      transactions: [...data.transactions].sort((a, b) =>
        b.createdAt.localeCompare(a.createdAt)
      ),
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không lưu được cấu hình';
    return NextResponse.json({ error: message }, { status: 400 });
  }
}
