import crypto from 'node:crypto';
import fs from 'node:fs/promises';
import path from 'node:path';
import { list, put } from '@vercel/blob';
import {
  PLATFORM_IDS,
  defaultFileName,
  inferPlatform,
  isPlatformId,
  isRemovedPlatformId,
  looksLikeRemovedPlatform,
  platformDownloadPath,
  type PlatformDownload,
  type PlatformId,
} from './platforms';

export interface Release {
  id: string;
  version: string;
  notes: string;
  downloadUrl: string;
  fileName: string;
  sha256: string;
  downloads: PlatformDownload[];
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

function platformRank(platform: PlatformId): number {
  return PLATFORM_IDS.indexOf(platform);
}

function sortDownloads(downloads: PlatformDownload[]): PlatformDownload[] {
  return [...downloads].sort((a, b) => platformRank(a.platform) - platformRank(b.platform));
}

function pickPrimaryDownload(downloads: PlatformDownload[]): PlatformDownload | null {
  return downloads.find((item) => item.platform === 'windows-x64') ?? downloads[0] ?? null;
}

function fileNameFromUrl(url: string): string {
  try {
    const parsed = new URL(url);
    return sanitizeFileName(decodeURIComponent(parsed.pathname.split('/').pop() ?? ''));
  } catch {
    return '';
  }
}

function normalizeDownload(
  raw: unknown,
  version: string
): PlatformDownload | null {
  if (!raw || typeof raw !== 'object') return null;
  const item = raw as Record<string, unknown>;
  const downloadUrl = String(item.downloadUrl ?? item.url ?? '').trim();
  if (!/^https?:\/\//i.test(downloadUrl)) return null;
  const rawName = String(item.fileName ?? item.filename ?? '');
  if (isRemovedPlatformId(item.platform) || looksLikeRemovedPlatform(rawName, downloadUrl)) {
    return null;
  }
  const platform = isPlatformId(item.platform)
    ? item.platform
    : inferPlatform(rawName, downloadUrl);
  const fileName =
    sanitizeFileName(rawName) ||
    fileNameFromUrl(downloadUrl) ||
    defaultFileName(version, platform);
  const rawSha = String(item.sha256 ?? '').trim().toLowerCase();
  const sha256 = /^[a-f0-9]{64}$/.test(rawSha) ? rawSha : '';
  return { platform, downloadUrl, fileName, sha256 };
}

function normalizeRelease(raw: Partial<Release>): Release | null {
  if (!raw || typeof raw !== 'object') return null;
  const version = normalizeVersion(String(raw.version ?? ''));
  if (!version) return null;
  const rawDownloads = Array.isArray(raw.downloads) ? raw.downloads : [];
  const seen = new Set<PlatformId>();
  const downloads: PlatformDownload[] = [];
  for (const item of rawDownloads) {
    const download = normalizeDownload(item, version);
    if (!download || seen.has(download.platform)) continue;
    seen.add(download.platform);
    downloads.push(download);
  }
  if (downloads.length === 0) {
    const legacyUrl = String(raw.downloadUrl ?? '').trim();
    if (/^https?:\/\//i.test(legacyUrl)) {
      const legacy = normalizeDownload(
        {
          platform: inferPlatform(String(raw.fileName ?? ''), legacyUrl),
          downloadUrl: legacyUrl,
          fileName: raw.fileName,
          sha256: raw.sha256,
        },
        version
      );
      if (legacy) downloads.push(legacy);
    }
  }
  const ordered = sortDownloads(downloads);
  const primary = pickPrimaryDownload(ordered);
  return {
    id: String(raw.id ?? crypto.randomUUID()),
    version,
    notes: String(raw.notes ?? ''),
    downloadUrl: primary?.downloadUrl ?? String(raw.downloadUrl ?? ''),
    fileName: primary?.fileName ?? String(raw.fileName ?? ''),
    sha256: primary?.sha256 ?? String(raw.sha256 ?? '').toLowerCase(),
    downloads: ordered,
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

export async function findReleaseDownload(
  version: string,
  platform: PlatformId
): Promise<{ release: Release; download: PlatformDownload } | null> {
  const wanted = normalizeVersion(version);
  const items = await readReleases();
  const release = items.find((item) => normalizeVersion(item.version) === wanted);
  if (!release) return null;
  const download = release.downloads.find((item) => item.platform === platform);
  if (!download) return null;
  return { release, download };
}

export interface ReleaseInput {
  version?: unknown;
  notes?: unknown;
  downloadUrl?: unknown;
  fileName?: unknown;
  sha256?: unknown;
  downloads?: unknown;
  mandatory?: unknown;
}

export function buildRelease(input: ReleaseInput): Release {
  const version = normalizeVersion(String(input.version ?? ''));
  if (!version || !isValidVersion(version)) {
    throw new Error('Phiên bản không hợp lệ (ví dụ: 1.0.0)');
  }

  const rawDownloads = Array.isArray(input.downloads) ? input.downloads : [];
  const downloads: PlatformDownload[] = [];
  const seen = new Set<PlatformId>();

  for (const raw of rawDownloads) {
    if (!raw || typeof raw !== 'object') continue;
    const item = raw as Record<string, unknown>;
    const rawUrl = String(item.downloadUrl ?? item.url ?? '').trim();
    const rawFileName = String(item.fileName ?? item.filename ?? '').trim();
    const rawPlatform = item.platform;
    const rawPlatformText = rawPlatform === undefined || rawPlatform === null ? '' : String(rawPlatform).trim();
    const rawSha = String(item.sha256 ?? '').trim().toLowerCase();

    // Ignore completely empty rows left by the admin form.
    if (!rawUrl && !rawFileName && !rawSha && !rawPlatformText) continue;
    if (!/^https?:\/\//i.test(rawUrl)) {
      throw new Error('URL tải xuống phải bắt đầu bằng http:// hoặc https://');
    }
    if (isRemovedPlatformId(rawPlatformText) || looksLikeRemovedPlatform(rawFileName, rawUrl)) {
      throw new Error(
        'Chỉ hỗ trợ bộ cài Windows x64 (Standard hoặc Legacy GPU); Linux/macOS đã bị bỏ'
      );
    }
    if (rawPlatformText && !isPlatformId(rawPlatform)) {
      throw new Error('Nền tảng tải xuống không hợp lệ');
    }
    const platform = isPlatformId(rawPlatform)
      ? rawPlatform
      : inferPlatform(rawFileName, rawUrl);
    if (seen.has(platform)) {
      throw new Error(`Nền tảng ${platform} bị trùng trong danh sách tải xuống`);
    }
    if (rawSha && !/^[a-f0-9]{64}$/.test(rawSha)) {
      throw new Error('SHA-256 phải gồm đúng 64 ký tự hex (hoặc để trống)');
    }
    const fileName =
      sanitizeFileName(rawFileName) || fileNameFromUrl(rawUrl) || defaultFileName(version, platform);
    seen.add(platform);
    downloads.push({
      platform,
      downloadUrl: rawUrl,
      fileName,
      sha256: rawSha,
    });
  }

  if (downloads.length === 0) {
    // Backward compatibility for an old single-URL admin payload.
    const downloadUrl = String(input.downloadUrl ?? '').trim();
    if (!/^https?:\/\//i.test(downloadUrl)) {
      throw new Error(
        'Cần ít nhất một tệp tải xuống (URL phải bắt đầu bằng http:// hoặc https://)'
      );
    }
    const sha256 = String(input.sha256 ?? '').trim().toLowerCase();
    if (sha256 && !/^[a-f0-9]{64}$/.test(sha256)) {
      throw new Error('SHA-256 phải gồm đúng 64 ký tự hex (hoặc để trống)');
    }
    const inputName = sanitizeFileName(String(input.fileName ?? ''));
    if (looksLikeRemovedPlatform(inputName, downloadUrl)) {
      throw new Error(
        'Chỉ hỗ trợ bộ cài Windows x64 (Standard hoặc Legacy GPU); Linux/macOS đã bị bỏ'
      );
    }
    const platform = inferPlatform(inputName, downloadUrl);
    const fileName = inputName || fileNameFromUrl(downloadUrl) || defaultFileName(version, platform);
    downloads.push({ platform, downloadUrl, fileName, sha256 });
  }

  const ordered = sortDownloads(downloads);
  const primary = pickPrimaryDownload(ordered);
  if (!primary) {
    throw new Error('Cần ít nhất một tệp tải xuống');
  }

  return {
    id: crypto.randomUUID(),
    version,
    notes: String(input.notes ?? '').trim(),
    downloadUrl: primary.downloadUrl,
    fileName: primary.fileName,
    sha256: primary.sha256,
    downloads: ordered,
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

function publicDownloadUrl(version: string, platform: PlatformId, baseUrl: string): string {
  const prefix = baseUrl.trim().replace(/\/+$/, '');
  return `${prefix}${platformDownloadPath(version, platform)}`;
}

export function releaseJson(release: Release, baseUrl = '') {
  const ordered = sortDownloads(release.downloads);
  const downloads = ordered.map((item) => ({
    platform: item.platform,
    downloadUrl: publicDownloadUrl(release.version, item.platform, baseUrl),
    fileName: item.fileName,
    sha256: item.sha256,
  }));
  const primarySource = pickPrimaryDownload(ordered);
  const primary = primarySource
    ? downloads.find((item) => item.platform === primarySource.platform) ?? downloads[0]
    : undefined;
  return {
    version: release.version,
    notes: release.notes,
    downloadUrl: primary?.downloadUrl ?? '',
    fileName: primary?.fileName ?? release.fileName,
    sha256: primary?.sha256 ?? release.sha256,
    mandatory: release.mandatory,
    publishedAt: release.publishedAt,
    downloads,
  };
}
