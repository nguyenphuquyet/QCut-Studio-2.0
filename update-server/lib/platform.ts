import crypto from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { list, put } from '@vercel/blob';
import { storageMode } from './store';

export type PaymentProviderId = 'sepay' | 'gpmpay' | 'payos' | 'tinopay';

export const PAYMENT_PROVIDER_IDS: PaymentProviderId[] = [
  'sepay',
  'gpmpay',
  'payos',
  'tinopay',
];

export const PAYMENT_PROVIDER_LABELS: Record<PaymentProviderId, string> = {
  sepay: 'SePay (chuyển khoản / VietQR)',
  gpmpay: 'GPMPay',
  payos: 'PayOS',
  tinopay: 'TinoPay',
};

export interface Pricing {
  /** VND charged per 1,000,000 upstream input tokens (1 token credit = 1 VND). */
  inputVndPer1m: number;
  /** VND charged per 1,000,000 upstream output tokens (1 token credit = 1 VND). */
  outputVndPer1m: number;
  /** Free token credit (VND) granted on signup. */
  freeTokensOnSignup: number;
}

export interface TokenPackage {
  id: string;
  name: string;
  tokens: number;
  bonusTokens: number;
  priceVnd: number;
}

export interface AiModelConfig {
  id: string;
  name: string;
  model: string;
  enabled: boolean;
}

export interface AiProviderConfig {
  id: string;
  name: string;
  baseUrl: string;
  apiKey: string;
  enabled: boolean;
  /** Ordered model fallback list inside this provider. */
  models: AiModelConfig[];
}

export interface PaymentProviderConfig {
  enabled: boolean;
  merchantId: string;
  secretKey: string;
  apiKey: string;
  clientId: string;
  checksumKey: string;
  webhookSecret: string;
  endpoint: string;
  bankId: string;
  bankAccount: string;
  accountName: string;
  returnUrl: string;
}

export interface PlatformConfig {
  pricing: Pricing;
  packages: TokenPackage[];
  /** Ordered fallback list: when the first provider/model fails or runs out, the next is used. */
  aiProviders: AiProviderConfig[];
  payments: Record<PaymentProviderId, PaymentProviderConfig>;
}

export interface PlatformUser {
  id: string;
  email: string;
  name: string;
  passwordSalt: string;
  passwordHash: string;
  tokens: number;
  freeTokensClaimed: boolean;
  totalInputTokens: number;
  totalOutputTokens: number;
  tokensSpent: number;
  tokensPurchased: number;
  createdAt: string;
}

export interface Transaction {
  id: string;
  userId: string;
  provider: PaymentProviderId;
  packageId: string;
  amountVnd: number;
  tokens: number;
  status: 'pending' | 'paid' | 'failed' | 'cancelled';
  createdAt: string;
  paidAt: string;
  providerRef: string;
  checkoutUrl: string;
  qrCode: string;
  meta: Record<string, unknown>;
}

export interface PlatformData {
  users: PlatformUser[];
  transactions: Transaction[];
  config: PlatformConfig;
}

export interface PublicUser {
  id: string;
  email: string;
  name: string;
  tokens: number;
  balanceVnd: number;
  usagePercent: number;
  remainingPercent: number;
  totalInputTokens: number;
  totalOutputTokens: number;
  tokensSpent: number;
  tokensSpentVnd: number;
  tokensPurchased: number;
  tokensPurchasedVnd: number;
  createdAt: string;
}

const BLOB_PLATFORM_PATH = 'qcut-updates/platform-data.json';
const LOCAL_PLATFORM_FILE = path.join(process.cwd(), '.data', 'platform.json');
const USER_COOKIE = 'qcut_session';
const USER_SESSION_TTL = 60 * 60 * 24 * 30;

function paymentDefaults(): PaymentProviderConfig {
  return {
    enabled: false,
    merchantId: '',
    secretKey: '',
    apiKey: '',
    clientId: '',
    checksumKey: '',
    webhookSecret: '',
    endpoint: '',
    bankId: '',
    bankAccount: '',
    accountName: '',
    returnUrl: '',
  };
}

export function defaultConfig(): PlatformConfig {
  return {
    pricing: {
      inputVndPer1m: 10_000,
      outputVndPer1m: 30_000,
      freeTokensOnSignup: 20_000,
    },
    packages: [
      { id: 'starter', name: 'Gói khởi đầu', tokens: 20_000, bonusTokens: 0, priceVnd: 20_000 },
      { id: 'pro', name: 'Gói chuyên nghiệp', tokens: 90_000, bonusTokens: 5_000, priceVnd: 90_000 },
      { id: 'studio', name: 'Gói studio', tokens: 170_000, bonusTokens: 15_000, priceVnd: 170_000 },
    ],
    aiProviders: [],
    payments: {
      sepay: paymentDefaults(),
      gpmpay: paymentDefaults(),
      payos: paymentDefaults(),
      tinopay: paymentDefaults(),
    },
  };
}

function defaultData(): PlatformData {
  return { users: [], transactions: [], config: defaultConfig() };
}

function num(value: unknown, fallback: number): number {
  const n = typeof value === 'number' ? value : Number(value);
  return Number.isFinite(n) ? n : fallback;
}

function str(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function normalizePrice(value: unknown, fallback: number): number {
  return Math.max(0, num(value, fallback));
}

function normalizeConfig(raw: unknown): PlatformConfig {
  const def = defaultConfig();
  if (!raw || typeof raw !== 'object') return def;
  const r = raw as Record<string, unknown>;
  const pricingRaw = (r.pricing ?? {}) as Record<string, unknown>;
  const aiRaw = (r.ai ?? {}) as Record<string, unknown>;
  const aiProvidersRaw = Array.isArray(r.aiProviders) ? r.aiProviders : [];
  const packagesRaw = Array.isArray(r.packages) ? r.packages : [];
  const packages: TokenPackage[] = packagesRaw
    .map((item) => {
      if (!item || typeof item !== 'object') return null;
      const x = item as Record<string, unknown>;
      const id = str(x.id).trim();
      if (!id) return null;
      return {
        id,
        name: str(x.name, id).trim() || id,
        tokens: Math.max(0, Math.round(num(x.tokens, 0))),
        bonusTokens: Math.max(0, Math.round(num(x.bonusTokens, 0))),
        priceVnd: Math.max(0, Math.round(num(x.priceVnd, 0))),
      };
    })
    .filter((p): p is TokenPackage => p !== null);
  const paymentsRaw = (r.payments ?? {}) as Record<string, unknown>;
  const payments = {} as Record<PaymentProviderId, PaymentProviderConfig>;
  for (const id of PAYMENT_PROVIDER_IDS) {
    const base = paymentDefaults();
    const src = (paymentsRaw[id] ?? {}) as Record<string, unknown>;
    payments[id] = {
      enabled: Boolean(src.enabled),
      merchantId: str(src.merchantId),
      secretKey: str(src.secretKey),
      apiKey: str(src.apiKey),
      clientId: str(src.clientId),
      checksumKey: str(src.checksumKey),
      webhookSecret: str(src.webhookSecret),
      endpoint: str(src.endpoint),
      bankId: str(src.bankId),
      bankAccount: str(src.bankAccount),
      accountName: str(src.accountName),
      returnUrl: str(src.returnUrl || base.returnUrl),
    };
  }
  let aiProviders: AiProviderConfig[] = aiProvidersRaw
    .map((item, index) => {
      if (!item || typeof item !== 'object') return null;
      const x = item as Record<string, unknown>;
      const baseUrl = str(x.baseUrl).trim();
      const modelsRaw = Array.isArray(x.models) ? x.models : [];
      let models: AiModelConfig[] = modelsRaw
        .map((m, mi) => {
          if (!m || typeof m !== 'object') return null;
          const y = m as Record<string, unknown>;
          const model = str(y.model).trim();
          if (!model && !str(y.name)) return null;
          return {
            id: str(y.id).trim() || `model-${index + 1}-${mi + 1}`,
            name: str(y.name).trim() || model || `Model ${mi + 1}`,
            model,
            enabled: y.enabled === undefined ? true : Boolean(y.enabled),
          };
        })
        .filter((m): m is AiModelConfig => m !== null);
      // Migrate single-model provider entries from the previous schema.
      const legacyModel = str(x.model).trim();
      if (models.length === 0 && legacyModel) {
        models = [
          {
            id: `model-${index + 1}-1`,
            name: legacyModel,
            model: legacyModel,
            enabled: true,
          },
        ];
      }
      if (!baseUrl && !str(x.apiKey) && !str(x.name) && models.length === 0) return null;
      return {
        id: str(x.id).trim() || `ai-${index + 1}`,
        name: str(x.name).trim() || models[0]?.model || baseUrl || `Provider ${index + 1}`,
        baseUrl,
        apiKey: str(x.apiKey),
        enabled: x.enabled === undefined ? true : Boolean(x.enabled),
        models,
      };
    })
    .filter((p): p is AiProviderConfig => p !== null);
  if (aiProviders.length === 0 && (str(aiRaw.baseUrl).trim() || str(aiRaw.model).trim())) {
    const legacyModel = str(aiRaw.model).trim();
    aiProviders = [
      {
        id: 'legacy-ai',
        name: 'AI mặc định',
        baseUrl: str(aiRaw.baseUrl).trim(),
        apiKey: str(aiRaw.apiKey),
        enabled: true,
        models: legacyModel
          ? [
              {
                id: 'legacy-model',
                name: legacyModel,
                model: legacyModel,
                enabled: true,
              },
            ]
          : [],
      },
    ];
  }
  return {
    pricing: {
      inputVndPer1m: normalizePrice(
        pricingRaw.inputVndPer1m ??
          (pricingRaw.inputVndPer1k !== undefined
            ? num(pricingRaw.inputVndPer1k, 0) * 1000
            : pricingRaw.inputTokensPer1k !== undefined
              ? num(pricingRaw.inputTokensPer1k, 0) * 1000
              : undefined),
        def.pricing.inputVndPer1m
      ),
      outputVndPer1m: normalizePrice(
        pricingRaw.outputVndPer1m ??
          (pricingRaw.outputVndPer1k !== undefined
            ? num(pricingRaw.outputVndPer1k, 0) * 1000
            : pricingRaw.outputTokensPer1k !== undefined
              ? num(pricingRaw.outputTokensPer1k, 0) * 1000
              : undefined),
        def.pricing.outputVndPer1m
      ),
      freeTokensOnSignup: Math.max(
        0,
        Math.round(num(pricingRaw.freeTokensOnSignup, def.pricing.freeTokensOnSignup))
      ),
    },
    packages: packages.length > 0 ? packages : def.packages,
    aiProviders,
    payments,
  };
}

function baseSecret(): string {
  return (
    (process.env.PLATFORM_DATA_SECRET ?? '').trim() ||
    (process.env.ADMIN_SESSION_SECRET ?? '').trim() ||
    process.env.ADMIN_PASSWORD ||
    'qcut-platform-dev-secret'
  );
}

function encKey(): Buffer {
  return crypto.createHash('sha256').update(`qcut-platform-enc:${baseSecret()}`).digest();
}

function encryptText(plain: string): string {
  if (!plain) return '';
  if (plain.startsWith('enc:')) return plain;
  try {
    const iv = crypto.randomBytes(12);
    const cipher = crypto.createCipheriv('aes-256-gcm', encKey(), iv);
    const ct = Buffer.concat([cipher.update(plain, 'utf8'), cipher.final()]);
    const tag = cipher.getAuthTag();
    return `enc:${Buffer.concat([iv, tag, ct]).toString('base64url')}`;
  } catch {
    return plain;
  }
}

function decryptText(value: string): string {
  if (!value) return '';
  if (!value.startsWith('enc:')) return value;
  try {
    const raw = Buffer.from(value.slice(4), 'base64url');
    if (raw.length < 28) return '';
    const iv = raw.subarray(0, 12);
    const tag = raw.subarray(12, 28);
    const ct = raw.subarray(28);
    const decipher = crypto.createDecipheriv('aes-256-gcm', encKey(), iv);
    decipher.setAuthTag(tag);
    return Buffer.concat([decipher.update(ct), decipher.final()]).toString('utf8');
  } catch {
    return '';
  }
}

const SECRET_FIELDS = [
  'secretKey',
  'apiKey',
  'clientId',
  'checksumKey',
  'webhookSecret',
] as const;

function hideSecrets(config: PlatformConfig): PlatformConfig {
  const next = normalizeConfig(JSON.parse(JSON.stringify(config)));
  for (const provider of next.aiProviders) {
    provider.apiKey = encryptText(provider.apiKey);
  }
  for (const id of PAYMENT_PROVIDER_IDS) {
    const cfg = next.payments[id];
    for (const field of SECRET_FIELDS) {
      const value = cfg[field];
      if (typeof value === 'string') cfg[field] = encryptText(value);
    }
  }
  return next;
}

function revealSecrets(config: PlatformConfig): PlatformConfig {
  const next = normalizeConfig(JSON.parse(JSON.stringify(config)));
  for (const provider of next.aiProviders) {
    provider.apiKey = decryptText(provider.apiKey);
  }
  for (const id of PAYMENT_PROVIDER_IDS) {
    const cfg = next.payments[id];
    for (const field of SECRET_FIELDS) {
      const value = cfg[field];
      if (typeof value === 'string') cfg[field] = decryptText(value);
    }
  }
  return next;
}

function normalizeData(raw: unknown): PlatformData {
  if (!raw || typeof raw !== 'object') return defaultData();
  const r = raw as Record<string, unknown>;
  const usersRaw = Array.isArray(r.users) ? r.users : [];
  const users: PlatformUser[] = usersRaw
    .map((item) => {
      if (!item || typeof item !== 'object') return null;
      const x = item as Record<string, unknown>;
      const id = str(x.id);
      const email = str(x.email).toLowerCase();
      if (!id || !email) return null;
      return {
        id,
        email,
        name: str(x.name),
        passwordSalt: str(x.passwordSalt),
        passwordHash: str(x.passwordHash),
        tokens: Math.max(0, num(x.tokens, 0)),
        freeTokensClaimed: Boolean(x.freeTokensClaimed),
        totalInputTokens: Math.max(0, num(x.totalInputTokens, 0)),
        totalOutputTokens: Math.max(0, num(x.totalOutputTokens, 0)),
        tokensSpent: Math.max(0, num(x.tokensSpent, 0)),
        tokensPurchased: Math.max(0, num(x.tokensPurchased, 0)),
        createdAt: str(x.createdAt, new Date().toISOString()),
      };
    })
    .filter((u): u is PlatformUser => u !== null);
  const txRaw = Array.isArray(r.transactions) ? r.transactions : [];
  const transactions: Transaction[] = txRaw
    .map((item) => {
      if (!item || typeof item !== 'object') return null;
      const x = item as Record<string, unknown>;
      const id = str(x.id);
      const userId = str(x.userId);
      if (!id || !userId) return null;
      const provider = PAYMENT_PROVIDER_IDS.includes(x.provider as PaymentProviderId)
        ? (x.provider as PaymentProviderId)
        : 'sepay';
      const status = ['pending', 'paid', 'failed', 'cancelled'].includes(String(x.status))
        ? (x.status as Transaction['status'])
        : 'pending';
      return {
        id,
        userId,
        provider,
        packageId: str(x.packageId),
        amountVnd: Math.max(0, Math.round(num(x.amountVnd, 0))),
        tokens: Math.max(0, Math.round(num(x.tokens, 0))),
        status,
        createdAt: str(x.createdAt, new Date().toISOString()),
        paidAt: str(x.paidAt),
        providerRef: str(x.providerRef),
        checkoutUrl: str(x.checkoutUrl),
        qrCode: str(x.qrCode),
        meta: x.meta && typeof x.meta === 'object' ? (x.meta as Record<string, unknown>) : {},
      };
    })
    .filter((t): t is Transaction => t !== null);
  return {
    users,
    transactions,
    config: revealSecrets(normalizeConfig(r.config)),
  };
}

async function readBlobPlatform(): Promise<PlatformData> {
  const { blobs } = await list({ prefix: BLOB_PLATFORM_PATH, limit: 1 });
  const meta = blobs.find((b) => b.pathname === BLOB_PLATFORM_PATH);
  if (!meta) return defaultData();
  const sep = meta.url.includes('?') ? '&' : '?';
  const res = await fetch(`${meta.url}${sep}v=${Date.now()}`, {
    cache: 'no-store',
    headers: { 'Cache-Control': 'no-cache' },
  });
  if (!res.ok) return defaultData();
  return normalizeData(await res.json());
}

async function writeBlobPlatform(data: PlatformData): Promise<void> {
  const safe: PlatformData = {
    users: data.users,
    transactions: data.transactions,
    config: hideSecrets(data.config),
  };
  await put(BLOB_PLATFORM_PATH, JSON.stringify(safe, null, 2), {
    access: 'public',
    addRandomSuffix: false,
    allowOverwrite: true,
    contentType: 'application/json',
    cacheControlMaxAge: 60,
  });
}

async function readLocalPlatform(): Promise<PlatformData> {
  try {
    const text = await fs.readFile(LOCAL_PLATFORM_FILE, 'utf8');
    return normalizeData(JSON.parse(text));
  } catch {
    return defaultData();
  }
}

async function writeLocalPlatform(data: PlatformData): Promise<void> {
  await fs.mkdir(path.dirname(LOCAL_PLATFORM_FILE), { recursive: true });
  const safe: PlatformData = {
    users: data.users,
    transactions: data.transactions,
    config: hideSecrets(data.config),
  };
  await fs.writeFile(LOCAL_PLATFORM_FILE, JSON.stringify(safe, null, 2), 'utf8');
}

export async function readPlatform(): Promise<PlatformData> {
  const mode = storageMode();
  if (mode === 'blob') return readBlobPlatform();
  if (mode === 'local') return readLocalPlatform();
  return defaultData();
}

export async function writePlatform(data: PlatformData): Promise<void> {
  const mode = storageMode();
  if (mode === 'blob') {
    await writeBlobPlatform(data);
    return;
  }
  if (mode === 'local') {
    await writeLocalPlatform(data);
    return;
  }
  throw new Error('Chưa cấu hình kho lưu trữ (Vercel Blob) cho máy chủ QCut AI.');
}

let platformQueue: Promise<unknown> = Promise.resolve();

export function updatePlatform<T>(mutator: (data: PlatformData) => T | Promise<T>): Promise<T> {
  const task = platformQueue.then(async () => {
    const data = await readPlatform();
    const result = await mutator(data);
    await writePlatform(data);
    return result;
  });
  platformQueue = task.then(
    () => undefined,
    () => undefined
  );
  return task;
}

export function hashPassword(password: string, salt?: string): { salt: string; hash: string } {
  const useSalt = salt ?? crypto.randomBytes(16).toString('hex');
  const hash = crypto.scryptSync(password, useSalt, 64).toString('hex');
  return { salt: useSalt, hash };
}

export function verifyPassword(password: string, salt: string, expected: string): boolean {
  if (!salt || !expected) return false;
  try {
    const actual = crypto.scryptSync(password, salt, 64);
    const wanted = Buffer.from(expected, 'hex');
    return actual.length === wanted.length && crypto.timingSafeEqual(actual, wanted);
  } catch {
    return false;
  }
}

function sessionSecret(): string {
  return (
    (process.env.USER_SESSION_SECRET ?? '').trim() ||
    (process.env.ADMIN_SESSION_SECRET ?? '').trim() ||
    `qcut-user-session:${process.env.ADMIN_PASSWORD ?? 'dev'}`
  );
}

function signPayload(payload: string): string {
  return crypto.createHmac('sha256', sessionSecret()).update(payload).digest('base64url');
}

export function createUserToken(userId: string): string {
  const payload = Buffer.from(
    JSON.stringify({ uid: userId, exp: Math.floor(Date.now() / 1000) + USER_SESSION_TTL }),
    'utf8'
  ).toString('base64url');
  return `${payload}.${signPayload(payload)}`;
}

export function verifyUserToken(token: string): string | null {
  if (!token) return null;
  const dot = token.lastIndexOf('.');
  if (dot <= 0) return null;
  const payload = token.slice(0, dot);
  const signature = token.slice(dot + 1);
  if (signature !== signPayload(payload)) return null;
  try {
    const data = JSON.parse(Buffer.from(payload, 'base64url').toString('utf8')) as {
      uid?: string;
      exp?: number;
    };
    if (!data.uid || !data.exp || data.exp < Math.floor(Date.now() / 1000)) return null;
    return data.uid;
  } catch {
    return null;
  }
}

export function createUserCookie(token: string): string {
  const secure = process.env.NODE_ENV === 'production' ? '; Secure' : '';
  return `${USER_COOKIE}=${token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${USER_SESSION_TTL}${secure}`;
}

export function clearUserCookie(): string {
  const secure = process.env.NODE_ENV === 'production' ? '; Secure' : '';
  return `${USER_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0${secure}`;
}

export function requestToken(request: Request): string {
  const auth = request.headers.get('authorization') ?? '';
  if (auth.toLowerCase().startsWith('bearer ')) {
    return auth.slice(7).trim();
  }
  const cookie = request.headers.get('cookie') ?? '';
  for (const part of cookie.split(';')) {
    const idx = part.indexOf('=');
    if (idx === -1) continue;
    if (part.slice(0, idx).trim() === USER_COOKIE) {
      return decodeURIComponent(part.slice(idx + 1).trim());
    }
  }
  return '';
}

export function requestUserId(request: Request): string | null {
  return verifyUserToken(requestToken(request));
}

export function publicUser(user: PlatformUser): PublicUser {
  const spent = Math.max(0, user.tokensSpent);
  const remaining = Math.max(0, user.tokens);
  const total = spent + remaining;
  const usagePercent = total > 0 ? (spent / total) * 100 : 0;
  const round2 = (n: number) => Math.round(n * 100) / 100;
  return {
    id: user.id,
    email: user.email,
    name: user.name,
    // Wallet balance in VND (1 token credit = 1 VND, priced per 1M AI tokens).
    tokens: round2(remaining),
    balanceVnd: round2(remaining),
    usagePercent: round2(usagePercent),
    remainingPercent: round2(100 - usagePercent),
    totalInputTokens: user.totalInputTokens,
    totalOutputTokens: user.totalOutputTokens,
    tokensSpent: round2(spent),
    tokensSpentVnd: round2(spent),
    tokensPurchased: round2(user.tokensPurchased),
    tokensPurchasedVnd: round2(user.tokensPurchased),
    createdAt: user.createdAt,
  };
}

export function normalizeEmail(email: string): string {
  return email.trim().toLowerCase();
}

export function isValidEmail(email: string): boolean {
  return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email);
}

export function findUserByEmail(data: PlatformData, email: string): PlatformUser | undefined {
  const normalized = normalizeEmail(email);
  return data.users.find((u) => u.email === normalized);
}

export function findUserById(data: PlatformData, id: string): PlatformUser | undefined {
  return data.users.find((u) => u.id === id);
}

export function publicConfigForUsers(config: PlatformConfig): {
  pricing: Pricing;
  packages: TokenPackage[];
  providers: { id: PaymentProviderId; label: string; enabled: boolean }[];
} {
  return {
    pricing: config.pricing,
    packages: config.packages,
    providers: PAYMENT_PROVIDER_IDS.map((id) => ({
      id,
      label: PAYMENT_PROVIDER_LABELS[id],
      enabled: Boolean(config.payments[id]?.enabled),
    })),
  };
}

export function createTransactionId(): string {
  const stamp = Date.now().toString(36).toUpperCase();
  const rand = crypto.randomBytes(3).toString('hex').toUpperCase();
  return `QCUT${stamp}${rand}`;
}

export function computeTokenCost(
  pricing: Pricing,
  inputTokens: number,
  outputTokens: number
): number {
  const cost =
    (Math.max(0, inputTokens) / 1_000_000) * Math.max(0, pricing.inputVndPer1m) +
    (Math.max(0, outputTokens) / 1_000_000) * Math.max(0, pricing.outputVndPer1m);
  return Math.round(cost * 10000) / 10000;
}

export function creditUserTokens(user: PlatformUser, tokens: number, purchased: boolean): void {
  const amount = Math.max(0, tokens);
  user.tokens = Math.round((user.tokens + amount) * 100) / 100;
  if (purchased) {
    user.tokensPurchased = Math.round((user.tokensPurchased + amount) * 100) / 100;
  }
}

export async function markTransactionPaid(
  data: PlatformData,
  transactionId: string,
  providerRef: string,
  raw?: Record<string, unknown>
): Promise<Transaction | null> {
  const tx = data.transactions.find((t) => t.id === transactionId);
  if (!tx) return null;
  if (tx.status === 'paid') return tx;
  tx.status = 'paid';
  tx.paidAt = new Date().toISOString();
  if (providerRef) tx.providerRef = providerRef;
  if (raw) tx.meta = { ...tx.meta, webhook: raw };
  const user = findUserById(data, tx.userId);
  if (user) {
    creditUserTokens(user, tx.tokens, true);
  }
  return tx;
}
