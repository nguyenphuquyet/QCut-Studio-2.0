import crypto from 'node:crypto';
import {
  PAYMENT_PROVIDER_IDS,
  type PaymentProviderId,
  type PlatformConfig,
  type TokenPackage,
  type Transaction,
} from './platform';

export interface ProviderPaymentResult {
  checkoutUrl: string;
  qrCode: string;
  providerRef: string;
  instructions: string;
  meta: Record<string, unknown>;
}

function hmacHex(secret: string, payload: string): string {
  return crypto.createHmac('sha256', secret).update(payload).digest('hex');
}

function siteUrl(returnUrl: string): string {
  if (returnUrl && /^https?:\/\//i.test(returnUrl)) return returnUrl.replace(/\/+$/, '');
  const env = (process.env.NEXT_PUBLIC_SITE_URL ?? '').trim().replace(/\/+$/, '');
  return env || 'http://localhost:3000';
}

function pickString(obj: Record<string, unknown>, keys: string[]): string {
  for (const key of keys) {
    const value = obj[key];
    if (typeof value === 'string' && value.trim()) return value.trim();
  }
  return '';
}

async function createSepay(
  tx: Transaction,
  pkg: TokenPackage,
  config: PlatformConfig
): Promise<ProviderPaymentResult> {
  const cfg = config.payments.sepay;
  if (!cfg.enabled) throw new Error('SePay chưa được bật');
  const bankId = cfg.bankId.trim();
  const bankAccount = cfg.bankAccount.trim();
  if (!bankId || !bankAccount) {
    throw new Error('SePay cần cấu hình bankId và bankAccount trong trang quản trị');
  }
  const accountName = cfg.accountName.trim();
  const qrUrl =
    `https://img.vietqr.io/image/${encodeURIComponent(bankId)}-${encodeURIComponent(bankAccount)}-compact2.png` +
    `?amount=${tx.amountVnd}&addInfo=${encodeURIComponent(tx.id)}` +
    (accountName ? `&accountName=${encodeURIComponent(accountName)}` : '');
  const instructions =
    `Chuyển khoản ${tx.amountVnd.toLocaleString('vi-VN')}đ tới ${bankId} · ${bankAccount}` +
    (accountName ? ` (${accountName})` : '') +
    ` với nội dung chính xác: ${tx.id}. Gói ${pkg.name}: ${(pkg.tokens + pkg.bonusTokens).toLocaleString('vi-VN')} token.`;
  return {
    checkoutUrl: qrUrl,
    qrCode: qrUrl,
    providerRef: tx.id,
    instructions,
    meta: { bankId, bankAccount, accountName },
  };
}

async function createPayos(
  tx: Transaction,
  pkg: TokenPackage,
  config: PlatformConfig
): Promise<ProviderPaymentResult> {
  const cfg = config.payments.payos;
  if (!cfg.enabled) throw new Error('PayOS chưa được bật');
  if (!cfg.clientId || !cfg.apiKey || !cfg.checksumKey) {
    throw new Error('PayOS cần clientId, apiKey và checksumKey');
  }
  const endpoint = (cfg.endpoint || 'https://api-merchant.payos.vn/v2/payment-requests').trim();
  const orderCode = Number(String(Date.now()).slice(-9));
  const returnUrl = cfg.returnUrl || `${siteUrl('')}/?payment=success&order=${tx.id}`;
  const cancelUrl = cfg.returnUrl || `${siteUrl('')}/?payment=cancel&order=${tx.id}`;
  const description = tx.id.slice(0, 25);
  const signature = hmacHex(
    cfg.checksumKey,
    `amount=${tx.amountVnd}&cancelUrl=${cancelUrl}&description=${description}&orderCode=${orderCode}&returnUrl=${returnUrl}`
  );
  const res = await fetch(endpoint, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'x-client-id': cfg.clientId,
      'x-api-key': cfg.apiKey,
    },
    body: JSON.stringify({
      orderCode,
      amount: tx.amountVnd,
      description,
      items: [{ name: pkg.name.slice(0, 25), quantity: 1, price: tx.amountVnd }],
      returnUrl,
      cancelUrl,
      signature,
    }),
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok || data.code === 'error' || data.code === 1) {
    const msg = pickString(data, ['desc', 'message']) || `HTTP ${res.status}`;
    throw new Error(`PayOS: ${msg}`);
  }
  const payload = (data.data && typeof data.data === 'object'
    ? (data.data as Record<string, unknown>)
    : data) as Record<string, unknown>;
  const checkoutUrl = pickString(payload, ['checkoutUrl', 'checkout_url', 'paymentLink']);
  const qrCode = pickString(payload, ['qrCode', 'qr_code']);
  const providerRef = pickString(payload, ['paymentLinkId', 'id', 'orderCode']) || String(orderCode);
  if (!checkoutUrl && !qrCode) throw new Error('PayOS không trả về link thanh toán');
  return {
    checkoutUrl,
    qrCode,
    providerRef,
    instructions: `Mở link PayOS để thanh toán ${tx.amountVnd.toLocaleString('vi-VN')}đ cho gói ${pkg.name}.`,
    meta: { orderCode, paymentLinkId: providerRef },
  };
}

async function createGeneric(
  provider: 'gpmpay' | 'tinopay',
  tx: Transaction,
  pkg: TokenPackage,
  config: PlatformConfig
): Promise<ProviderPaymentResult> {
  const cfg = config.payments[provider];
  if (!cfg.enabled) throw new Error(`${provider} chưa được bật`);
  const endpoint = cfg.endpoint.trim();
  if (!endpoint) {
    throw new Error(`${provider} cần cấu hình endpoint API trong trang quản trị`);
  }
  const secret = cfg.secretKey || cfg.webhookSecret;
  const signature = secret ? hmacHex(secret, `${tx.id}|${tx.amountVnd}`) : '';
  const returnUrl = cfg.returnUrl || `${siteUrl('')}/?payment=success&order=${tx.id}`;
  const payload: Record<string, unknown> = {
    orderCode: tx.id,
    transactionId: tx.id,
    amount: tx.amountVnd,
    description: `${pkg.name} - ${(pkg.tokens + pkg.bonusTokens).toLocaleString('vi-VN')} token`,
    returnUrl,
    cancelUrl: returnUrl,
    signature,
  };
  if (cfg.merchantId) payload.merchantId = cfg.merchantId;
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (cfg.apiKey) headers.Authorization = `Bearer ${cfg.apiKey}`;
  if (cfg.merchantId) headers['X-Merchant-Id'] = cfg.merchantId;
  if (signature) headers['X-Signature'] = signature;
  const res = await fetch(endpoint, {
    method: 'POST',
    headers,
    body: JSON.stringify(payload),
  });
  const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
  if (!res.ok) {
    const msg = pickString(data, ['message', 'error', 'desc']) || `HTTP ${res.status}`;
    throw new Error(`${provider}: ${msg}`);
  }
  const root =
    data.data && typeof data.data === 'object' ? (data.data as Record<string, unknown>) : data;
  const checkoutUrl = pickString(root, [
    'checkoutUrl',
    'checkout_url',
    'paymentUrl',
    'payment_url',
    'payUrl',
    'url',
  ]);
  const qrCode = pickString(root, ['qrCode', 'qr_code', 'qr', 'qrUrl', 'qr_url']);
  const providerRef =
    pickString(root, ['transactionId', 'transaction_id', 'orderCode', 'order_code', 'id']) || tx.id;
  if (!checkoutUrl && !qrCode) {
    throw new Error(`${provider} không trả về link thanh toán hoặc mã QR`);
  }
  return {
    checkoutUrl,
    qrCode,
    providerRef,
    instructions: `Thanh toán ${tx.amountVnd.toLocaleString('vi-VN')}đ qua ${provider.toUpperCase()} cho gói ${pkg.name}.`,
    meta: { orderCode: tx.id },
  };
}

export async function createProviderPayment(
  tx: Transaction,
  pkg: TokenPackage,
  config: PlatformConfig
): Promise<ProviderPaymentResult> {
  switch (tx.provider) {
    case 'sepay':
      return createSepay(tx, pkg, config);
    case 'payos':
      return createPayos(tx, pkg, config);
    case 'gpmpay':
    case 'tinopay': {
      const providerName = tx.provider === 'gpmpay' ? 'gpmpay' : 'tinopay';
      return createGeneric(providerName, tx, pkg, config);
    }
    default:
      throw new Error('Nhà cung cấp thanh toán không hợp lệ');
  }
}

export interface ParsedWebhook {
  txId: string;
  providerRef: string;
  paid: boolean;
  raw: Record<string, unknown>;
}

function headerValue(headers: Headers, name: string): string {
  return headers.get(name) ?? '';
}

function findTxIdInText(data: { transactions: Transaction[] }, text: string): string {
  const upper = text.toUpperCase();
  const pending = data.transactions.filter((t) => t.status === 'pending');
  const match = pending.find((t) => upper.includes(t.id.toUpperCase()));
  if (match) return match.id;
  // Fallback: any transaction (in case a webhook retries after status changed).
  const any = data.transactions.find((t) => upper.includes(t.id.toUpperCase()));
  return any?.id ?? '';
}

export function verifyWebhook(
  provider: PaymentProviderId,
  headers: Headers,
  rawBody: string,
  data: { transactions: Transaction[] },
  config: PlatformConfig
): ParsedWebhook | null {
  if (!PAYMENT_PROVIDER_IDS.includes(provider)) return null;
  let body: Record<string, unknown> = {};
  try {
    body = JSON.parse(rawBody || '{}') as Record<string, unknown>;
  } catch {
    return null;
  }
  if (provider === 'sepay') {
    const cfg = config.payments.sepay;
    const expected = cfg.webhookSecret || cfg.apiKey;
    const auth = headerValue(headers, 'authorization');
    if (expected) {
      const ok =
        auth === `Apikey ${expected}` ||
        auth === `APIKEY ${expected}` ||
        auth === `Bearer ${expected}` ||
        auth === expected;
      if (!ok) return null;
    }
    const transferType = String(body.transferType ?? body.transfer_type ?? 'in').toLowerCase();
    if (transferType && transferType !== 'in') return null;
    const content = [
      body.content,
      body.description,
      body.code,
      body.referenceCode,
      body.reference_code,
    ]
      .filter((x) => typeof x === 'string')
      .join(' ');
    const txId = findTxIdInText(data, content);
    if (!txId) return null;
    const providerRef = String(body.referenceCode ?? body.reference_code ?? body.id ?? '');
    return { txId, providerRef, paid: true, raw: body };
  }
  if (provider === 'payos') {
    const cfg = config.payments.payos;
    const payload = (body.data && typeof body.data === 'object'
      ? (body.data as Record<string, unknown>)
      : {}) as Record<string, unknown>;
    const signature = String(body.signature ?? '');
    if (cfg.checksumKey) {
      const fields = Object.keys(payload)
        .sort()
        .map((key) => {
          const value = payload[key];
          if (value === null || value === undefined) return `${key}=`;
          if (typeof value === 'object') return `${key}=${JSON.stringify(value)}`;
          return `${key}=${String(value)}`;
        })
        .join('&');
      const expected = hmacHex(cfg.checksumKey, fields);
      if (signature !== expected) return null;
    }
    const orderCode = String(payload.orderCode ?? payload.order_code ?? '');
    const tx = data.transactions.find(
      (t) => String(t.meta.orderCode ?? '') === orderCode || t.id === orderCode
    );
    if (!tx) return null;
    const paid = body.code === '00' || body.code === '0' || body.success === true;
    const providerRef = String(payload.reference ?? payload.paymentLinkId ?? orderCode);
    return { txId: tx.id, providerRef, paid, raw: body };
  }
  // gpmpay / tinopay: shared generic webhook format
  const cfg = config.payments[provider];
  const secret = cfg.webhookSecret || cfg.secretKey;
  const supplied =
    headerValue(headers, 'x-webhook-secret') ||
    headerValue(headers, 'x-api-key') ||
    headerValue(headers, 'authorization').replace(/^Bearer\s+/i, '');
  if (secret && supplied !== secret) return null;
  const text = [
    body.orderCode,
    body.order_code,
    body.transactionId,
    body.transaction_id,
    body.id,
    body.content,
    body.description,
  ]
    .filter((x) => typeof x === 'string')
    .join(' ');
  const txId = findTxIdInText(data, text);
  if (!txId) return null;
  const status = String(body.status ?? body.state ?? 'paid').toLowerCase();
  const paid = !['failed', 'cancelled', 'canceled', 'expired', 'error'].includes(status);
  const providerRef = String(
    body.transactionId ?? body.transaction_id ?? body.reference ?? body.id ?? txId
  );
  return { txId, providerRef, paid, raw: body };
}
