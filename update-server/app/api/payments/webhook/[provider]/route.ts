import { NextResponse } from 'next/server';
import { verifyWebhook } from '@/lib/payments';
import {
  markTransactionPaid,
  PAYMENT_PROVIDER_IDS,
  updatePlatform,
  type PaymentProviderId,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(
  request: Request,
  context: { params: Promise<{ provider: string }> }
) {
  const { provider: providerRaw } = await context.params;
  const provider = providerRaw as PaymentProviderId;
  if (!PAYMENT_PROVIDER_IDS.includes(provider)) {
    return NextResponse.json({ error: 'Provider không hỗ trợ' }, { status: 404 });
  }
  const rawBody = await request.text();
  try {
    interface WebhookResult {
      ok: boolean;
      error?: string;
      transactionId?: string;
      status?: string;
    }
    const result = await updatePlatform(async (data): Promise<WebhookResult> => {
      const parsed = verifyWebhook(provider, request.headers, rawBody, data, data.config);
      if (!parsed) return { ok: false, error: 'Chữ ký hoặc nội dung webhook không hợp lệ' };
      const tx = data.transactions.find((t) => t.id === parsed.txId);
      if (!tx) return { ok: false, error: 'Không tìm thấy giao dịch' };
      if (parsed.paid) {
        await markTransactionPaid(data, parsed.txId, parsed.providerRef, parsed.raw);
      } else if (tx.status === 'pending') {
        tx.status = 'failed';
        tx.providerRef = parsed.providerRef || tx.providerRef;
      }
      return { ok: true, transactionId: tx.id, status: tx.status };
    });
    if (!result.ok) {
      return NextResponse.json({ success: false, error: result.error }, { status: 400 });
    }
    return NextResponse.json({ success: true, ...result });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Lỗi webhook';
    return NextResponse.json({ success: false, error: message }, { status: 500 });
  }
}

export async function GET(
  _request: Request,
  context: { params: Promise<{ provider: string }> }
) {
  const { provider } = await context.params;
  return NextResponse.json({ ok: true, provider, webhook: 'POST' });
}
