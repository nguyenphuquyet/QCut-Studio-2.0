export const PLATFORM_IDS = [
  'windows-x64',
  'linux-x64',
  'macos-arm64',
  'macos-x86_64',
] as const;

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
    label: 'Windows x64',
    shortLabel: 'Windows x64',
    buttonLabel: 'Windows',
    hint: 'Bộ cài MSI hoặc bản portable (.zip)',
    fileHint: 'QCut-Studio-<version>-win-x64.msi',
  },
  {
    id: 'linux-x64',
    label: 'Linux x64',
    shortLabel: 'Linux x64',
    buttonLabel: 'Linux',
    hint: 'Gói nén .tar.gz',
    fileHint: 'QCut-Studio-<version>-linux-x64.tar.gz',
  },
  {
    id: 'macos-arm64',
    label: 'macOS Apple Silicon',
    shortLabel: 'macOS arm64',
    buttonLabel: 'Apple Silicon',
    hint: 'Gói nén .zip · arm64',
    fileHint: 'QCut-Studio-<version>-macos-arm64.zip',
  },
  {
    id: 'macos-x86_64',
    label: 'macOS Intel (x86_64)',
    shortLabel: 'macOS x86_64',
    buttonLabel: 'Intel',
    hint: 'Gói nén .zip · x86_64',
    fileHint: 'QCut-Studio-<version>-macos-x86_64.zip',
  },
];

export const PLATFORM_MAP: Record<PlatformId, PlatformMeta> = Object.fromEntries(
  PLATFORMS.map((platform) => [platform.id, platform])
) as Record<PlatformId, PlatformMeta>;

export function isPlatformId(value: unknown): value is PlatformId {
  return typeof value === 'string' && (PLATFORM_IDS as readonly string[]).includes(value);
}

export function inferPlatform(fileName: string, url = ''): PlatformId {
  const haystack = `${fileName} ${url}`.toLowerCase();
  if (/macos|darwin|osx|\.dmg/.test(haystack)) {
    if (/arm64|aarch64|apple[-_ ]?silicon/.test(haystack)) return 'macos-arm64';
    if (/x86_64|x64|intel|amd64/.test(haystack)) return 'macos-x86_64';
    return 'macos-arm64';
  }
  if (/linux/.test(haystack)) return 'linux-x64';
  return 'windows-x64';
}

export function defaultFileName(version: string, platform: PlatformId): string {
  return PLATFORM_MAP[platform].fileHint.replace('<version>', version);
}

export function platformDownloadPath(version: string, platform: PlatformId): string {
  return `/api/download/${encodeURIComponent(version)}/${platform}`;
}
