import crypto from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { list, put } from '@vercel/blob';

export interface Release {
  id: string;
  version: string;
  notes: string;
  downloadUrl: string;
  fileName: string;
  sha256: string;
  mandatory: boolean;
  publishedAt: string;
}

export type StorageMode = 'blob' | 'local' | 'unconfigured';

const BLOB_PREFIX = 'qcut-updates/';
const BLOB_RELEASES_PATH = `${BLOB_PREFIX}releases.json`;
const LOCAL_FILE = path.join(process.cwd(), '.data', 'releases.json');

export function storageMode(): StorageMode {
  if ((process.env.BLOB_READ_WRITE_TOKEN ?? '').trim()) return 'blob';
  if (process.env.VERCEL) return 'unconfigured';
  return 'local';
}

export function blobEnabled(): boolean {
  return storageMode() === 'blob';
}

function parseVersion(version: string): number[] {
  const core = version
    .trim()
    .replace(/^[vV]/, '')
    .split(/[-+]/)[0];
  return core.split('.').map((p) => {
    const n = parseInt(p, 10);
    return Number.isFinite(n) ? n : 0;
  });
}

export function compareVersionsDesc(a: string, b: string): number {
  const va = parseVersion(a);
  const vb = parseVersion(b);
  const len = Math.max(va.length, vb.length);
  for (let i = 0; i < len; i += 1) {
    const av = va[i] ?? 0;
    const bv = vb[i] ?? 0;
    if (av !== bv) return bv - av;
  }
  return 0;
}

export function normalizeVersion(input: string): string {
  return input.trim().replace(/^[vV]/, '');
}

export function isValidVersion(version: string): boolean {
  return /^\d+(\.\d+){0,3}([-+][0-9A-Za-z.-]+)?$/.test(version);
}

export function sanitizeFileName(input: string): string {
  const base = input.split(/[\\/]/).pop() ?? '';
  return base
    .replace(/[^A-Za-z0-9._-]/g, '_')
    .replace(/^\.+/, '')
    .slice(0, 180);
}

function normalizeRelease(raw: Partial<Release>): Release | null {
  if (!raw || typeof raw !== 'object') return null;
  const version = normalizeVersion(String(raw.version ?? ''));
  if (!version) return null;
  return {
    id: String(raw.id ?? crypto.randomUUID()),
    version,
    notes: String(raw.notes ?? ''),
    downloadUrl: String(raw.downloadUrl ?? ''),
    fileName: String(raw.fileName ?? ''),
    sha256: String(raw.sha256 ?? '').toLowerCase(),
    mandatory: Boolean(raw.mandatory),
    publishedAt: String(raw.publishedAt ?? new Date().toISOString()),
  };
}

async function readBlobReleases(): Promise<Release[]> {
  const { blobs } = await list({ prefix: BLOB_RELEASES_PATH, limit: 1 });
  const meta =
    blobs.find((b) => b.pathname === BLOB_RELEASES_PATH) ??
    blobs.find((b) => b.pathname.endsWith('releases.json'));
  if (!meta) return [];
  // Public Blob URLs are CDN-cached; append a cache-busting query so admin
  // updates/deletes are visible immediately after writing releases.json.
  const sep = meta.url.includes('?') ? '&' : '?';
  const res = await fetch(`${meta.url}${sep}v=${Date.now()}`, {
    cache: 'no-store',
    headers: { 'Cache-Control': 'no-cache' },
  });
  if (!res.ok) return [];
  const data: unknown = await res.json();
  if (!Array.isArray(data)) return [];
  return data
    .map((item) => normalizeRelease(item as Partial<Release>))
    .filter((item): item is Release => item !== null);
}

async function writeBlobReleases(items: Release[]): Promise<void> {
  await put(BLOB_RELEASES_PATH, JSON.stringify(items, null, 2), {
    access: 'public',
    addRandomSuffix: false,
    allowOverwrite: true,
    contentType: 'application/json',
    cacheControlMaxAge: 60,
  });
}

async function readLocalReleases(): Promise<Release[]> {
  try {
    const text = await fs.readFile(LOCAL_FILE, 'utf8');
    const data: unknown = JSON.parse(text);
    if (!Array.isArray(data)) return [];
    return data
      .map((item) => normalizeRelease(item as Partial<Release>))
      .filter((item): item is Release => item !== null);
  } catch {
    return [];
  }
}

async function writeLocalReleases(items: Release[]): Promise<void> {
  await fs.mkdir(path.dirname(LOCAL_FILE), { recursive: true });
  await fs.writeFile(LOCAL_FILE, JSON.stringify(items, null, 2), 'utf8');
}

export async function readReleases(): Promise<Release[]> {
  const mode = storageMode();
  if (mode === 'blob') return readBlobReleases();
  if (mode === 'local') return readLocalReleases();
  return [];
}

export async function writeReleases(items: Release[]): Promise<void> {
  const mode = storageMode();
  if (mode === 'blob') {
    await writeBlobReleases(items);
    return;
  }
  if (mode === 'local') {
    await writeLocalReleases(items);
    return;
  }
  throw new Error(
    'Chưa cấu hình kho lưu trữ. Hãy bật Vercel Blob (BLOB_READ_WRITE_TOKEN) trong project Vercel.'
  );
}

export async function listReleases(): Promise<Release[]> {
  const items = await readReleases();
  return [...items].sort(
    (a, b) =>
      compareVersionsDesc(a.version, b.version) ||
      b.publishedAt.localeCompare(a.publishedAt)
  );
}

export async function latestRelease(): Promise<Release | null> {
  const items = await listReleases();
  return items[0] ?? null;
}

export interface ReleaseInput {
  version?: unknown;
  notes?: unknown;
  downloadUrl?: unknown;
  fileName?: unknown;
  sha256?: unknown;
  mandatory?: unknown;
}

export function buildRelease(input: ReleaseInput): Release {
  const version = normalizeVersion(String(input.version ?? ''));
  if (!version || !isValidVersion(version)) {
    throw new Error('Phiên bản không hợp lệ (ví dụ: 2.4.0)');
  }
  const downloadUrl = String(input.downloadUrl ?? '').trim();
  if (!/^https?:\/\//i.test(downloadUrl)) {
    throw new Error('URL tải xuống phải bắt đầu bằng http:// hoặc https://');
  }
  const sha256 = String(input.sha256 ?? '').trim().toLowerCase();
  if (sha256 && !/^[a-f0-9]{64}$/.test(sha256)) {
    throw new Error('SHA-256 phải gồm đúng 64 ký tự hex (hoặc để trống)');
  }
  let fileName = sanitizeFileName(String(input.fileName ?? ''));
  if (!fileName) {
    try {
      const url = new URL(downloadUrl);
      fileName = sanitizeFileName(decodeURIComponent(url.pathname.split('/').pop() ?? ''));
    } catch {
      fileName = '';
    }
  }
  if (!fileName) {
    fileName = `QCut-Studio-${version}-win-x64.msi`;
  }
  return {
    id: crypto.randomUUID(),
    version,
    notes: String(input.notes ?? '').trim(),
    downloadUrl,
    fileName,
    sha256,
    mandatory: Boolean(input.mandatory),
    publishedAt: new Date().toISOString(),
  };
}

export async function addRelease(input: ReleaseInput): Promise<Release> {
  const release = buildRelease(input);
  const existing = await readReleases();
  const next = existing.filter((r) => r.version !== release.version);
  next.push(release);
  await writeReleases(next);
  return release;
}

export async function removeRelease(id: string): Promise<boolean> {
  const existing = await readReleases();
  const next = existing.filter((r) => r.id !== id);
  if (next.length === existing.length) return false;
  await writeReleases(next);
  return true;
}

export function releaseJson(release: Release) {
  return {
    version: release.version,
    notes: release.notes,
    downloadUrl: release.downloadUrl,
    fileName: release.fileName,
    sha256: release.sha256,
    mandatory: release.mandatory,
    publishedAt: release.publishedAt,
  };
}
