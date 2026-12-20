import crypto from 'node:crypto';

const COOKIE_NAME = 'qcut_admin';
const SESSION_TTL_SECONDS = 60 * 60 * 24 * 7;

function adminUsername(): string {
  return (process.env.ADMIN_USERNAME ?? '').trim();
}

function adminPassword(): string {
  return process.env.ADMIN_PASSWORD ?? '';
}

export function credentialsConfigured(): boolean {
  return adminUsername().length > 0 && adminPassword().length > 0;
}

function sessionSecret(): string {
  const explicit = (process.env.ADMIN_SESSION_SECRET ?? '').trim();
  if (explicit) return explicit;
  return `qcut-admin-session:${adminPassword()}`;
}

function sha256(input: string): Buffer {
  return crypto.createHash('sha256').update(input, 'utf8').digest();
}

function safeEqualText(a: string, b: string): boolean {
  const ha = sha256(a);
  const hb = sha256(b);
  return crypto.timingSafeEqual(ha, hb);
}

export function verifyCredentials(username: string, password: string): boolean {
  if (!credentialsConfigured()) return false;
  const userOk = safeEqualText(username.trim(), adminUsername());
  const passOk = safeEqualText(password, adminPassword());
  return userOk && passOk;
}

function sign(payload: string): string {
  return crypto
    .createHmac('sha256', sessionSecret())
    .update(payload)
    .digest('base64url');
}

function isProduction(): boolean {
  return process.env.NODE_ENV === 'production';
}

export function createSessionCookie(): string {
  const payload = Buffer.from(
    JSON.stringify({
      u: adminUsername(),
      exp: Math.floor(Date.now() / 1000) + SESSION_TTL_SECONDS,
    }),
    'utf8'
  ).toString('base64url');
  const token = `${payload}.${sign(payload)}`;
  const secure = isProduction() ? '; Secure' : '';
  return `${COOKIE_NAME}=${token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=${SESSION_TTL_SECONDS}${secure}`;
}

export function clearSessionCookie(): string {
  const secure = isProduction() ? '; Secure' : '';
  return `${COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0${secure}`;
}

function readCookie(request: Request, name: string): string {
  const header = request.headers.get('cookie') ?? '';
  for (const part of header.split(';')) {
    const idx = part.indexOf('=');
    if (idx === -1) continue;
    const key = part.slice(0, idx).trim();
    if (key === name) {
      return decodeURIComponent(part.slice(idx + 1).trim());
    }
  }
  return '';
}

export function currentAdmin(request: Request): string | null {
  if (!credentialsConfigured()) return null;
  const token = readCookie(request, COOKIE_NAME);
  if (!token) return null;
  const dot = token.lastIndexOf('.');
  if (dot <= 0) return null;
  const payload = token.slice(0, dot);
  const signature = token.slice(dot + 1);
  const expected = sign(payload);
  if (!safeEqualText(signature, expected)) return null;
  try {
    const data = JSON.parse(Buffer.from(payload, 'base64url').toString('utf8')) as {
      u?: string;
      exp?: number;
    };
    if (!data.u || data.u !== adminUsername()) return null;
    if (!data.exp || data.exp < Math.floor(Date.now() / 1000)) return null;
    return data.u;
  } catch {
    return null;
  }
}

export function isAuthenticated(request: Request): boolean {
  return currentAdmin(request) !== null;
}
