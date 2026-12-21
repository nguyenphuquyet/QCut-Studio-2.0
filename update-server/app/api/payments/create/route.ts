import { NextResponse } from 'next/server';
import { createProviderPayment } from '@/lib/payments';
import {
  createTransactionId,
  findUserById,
  PAYMENT_PROVIDER_IDS,
  readPlatform,
  requestUserId,
  updatePlatform,
  type PaymentProviderId,
  type Transaction,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';

export async function POST(request: Request) {
  const userId = requestUserId(request);
  if (!userId) {
    return NextResponse.json({ error: 'Chưa đăng nhập' }, { status: 401 });
  }
  let body: { packageId?: string; provider?: string };
  try {
    body = (await request.json()) as typeof body;
  } catch {
    return NextResponse.json({ error: 'Dữ liệu không hợp lệ' }, { status: 400 });
  }
  const packageId = String(body.packageId ?? '').trim();
  const provider = String(body.provider ?? '').trim() as PaymentProviderId;
  if (!PAYMENT_PROVIDER_IDS.includes(provider)) {
    return NextResponse.json({ error: 'Nhà cung cấp thanh toán không hợp lệ' }, { status: 400 });
  }
  const snapshot = await readPlatform();
  const pkg = snapshot.config.packages.find((p) => p.id === packageId);
  if (!pkg) {
    return NextResponse.json({ error: 'Gói token không tồn tại' }, { status: 404 });
  }
  if (!snapshot.config.payments[provider]?.enabled) {
    return NextResponse.json({ error: 'Phương thức thanh toán chưa được bật' }, { status: 400 });
  }
  if (!findUserById(snapshot, userId)) {
    return NextResponse.json({ error: 'Tài khoản không tồn tại' }, { status: 404 });
  }
  const totalTokens = pkg.tokens + pkg.bonusTokens;
  let tx: Transaction;
  try {
    tx = await updatePlatform((data) => {
      const created: Transaction = {
        id: createTransactionId(),
        userId,
        provider,
        packageId: pkg.id,
        amountVnd: pkg.priceVnd,
        tokens: totalTokens,
        status: 'pending',
        createdAt: new Date().toISOString(),
        paidAt: '',
        providerRef: '',
        checkoutUrl: '',
        qrCode: '',
        meta: {},
      };
      data.transactions.push(created);
      return created;
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không tạo được giao dịch';
    return NextResponse.json({ error: message }, { status: 500 });
  }
  try {
    const payment = await createProviderPayment(tx, pkg, snapshot.config);
    const updated = await updatePlatform((data) => {
      const current = data.transactions.find((t) => t.id === tx.id);
      if (current) {
        current.checkoutUrl = payment.checkoutUrl;
        current.qrCode = payment.qrCode;
        current.providerRef = payment.providerRef;
        current.meta = { ...current.meta, ...payment.meta };
      }
      return current ?? tx;
    });
    return NextResponse.json({
      ok: true,
      transaction: updated,
      payment: {
        checkoutUrl: payment.checkoutUrl,
        qrCode: payment.qrCode,
        instructions: payment.instructions,
        providerRef: payment.providerRef,
      },
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không tạo được thanh toán';
    await updatePlatform((data) => {
      const current = data.transactions.find((t) => t.id === tx.id);
      if (current) current.status = 'failed';
    });
    return NextResponse.json({ error: message }, { status: 502 });
  }
}
