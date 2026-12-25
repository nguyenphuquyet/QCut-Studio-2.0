export const PLATFORM_IDS = [
  'windows-x64',
  'windows-x64-legacy',
] as const;

// Các nền tảng đã bỏ khỏi trang tải xuống; vẫn nhận diện để lọc dữ liệu cũ.
const REMOVED_PLATFORM_IDS = ['linux-x64', 'macos-arm64', 'macos-x86_64'] as const;

export type PlatformId = (typeof PLATFORM_IDS)[number];

export interface PlatformDownload {
  platform: PlatformId;
  downloadUrl: string;
  fileName: string;
  sha256: string;
}

export interface PlatformMeta {
  id: PlatformId;
  label: string;
  shortLabel: string;
  buttonLabel: string;
  hint: string;
  fileHint: string;
}

export const PLATFORMS: PlatformMeta[] = [
  {
    id: 'windows-x64',
    label: 'Windows x64 (Standard)',
    shortLabel: 'Windows Standard',
    buttonLabel: 'Windows (Standard)',
    hint: 'Bộ cài .exe cho Windows 10/11 64-bit (GPU đời mới)',
    fileHint: 'QCut-Studio-<version>-win64-setup.exe',
  },
  {
    id: 'windows-x64-legacy',
    label: 'Windows x64 (Legacy GPU)',
    shortLabel: 'Windows Legacy GPU',
    buttonLabel: 'Windows (Legacy GPU)',
    hint: 'Bộ cài .exe cho Windows 10/11 64-bit + GPU NVIDIA Kepler/Maxwell/Pascal',
    fileHint: 'QCut-Studio-<version>-win64-legacy-gpu-setup.exe',
  },
];

export const PLATFORM_MAP: Record<PlatformId, PlatformMeta> = Object.fromEntries(
  PLATFORMS.map((platform) => [platform.id, platform])
) as Record<PlatformId, PlatformMeta>;

export function isPlatformId(value: unknown): value is PlatformId {
  return typeof value === 'string' && (PLATFORM_IDS as readonly string[]).includes(value);
}

export function isRemovedPlatformId(value: unknown): boolean {
  return typeof value === 'string' && (REMOVED_PLATFORM_IDS as readonly string[]).includes(value);
}

export function looksLikeRemovedPlatform(fileName: string, url = ''): boolean {
  const haystack = `${fileName} ${url}`.toLowerCase();
  return /(linux|macos|darwin|osx|\.dmg|\.pkg|\.appimage|\.tar\.gz|\.tgz)/.test(haystack);
}

export function inferPlatform(fileName: string, url = ''): PlatformId {
  const haystack = `${fileName} ${url}`.toLowerCase();
  if (/legacy[-_ ]?gpu/.test(haystack)) return 'windows-x64-legacy';
  return 'windows-x64';
}

export function defaultFileName(version: string, platform: PlatformId): string {
  return PLATFORM_MAP[platform].fileHint.replace('<version>', version);
}

export function platformDownloadPath(version: string, platform: PlatformId): string {
  return `/api/download/${encodeURIComponent(version)}/${platform}`;
}
