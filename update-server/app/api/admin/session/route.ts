import { NextResponse } from 'next/server';
import { credentialsConfigured, currentAdmin } from '@/lib/auth';
import { blobEnabled } from '@/lib/store';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function GET(request: Request) {
  const admin = currentAdmin(request);
  return NextResponse.json({
    authenticated: admin !== null,
    username: admin,
    credentialsConfigured: credentialsConfigured(),
    blobEnabled: blobEnabled(),
  });
}
