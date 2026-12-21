import { PLATFORM_IDS, type PlatformDownload, type PlatformId } from './platforms';

interface GithubAsset {
  name?: string;
  browser_download_url?: string;
  digest?: string | null;
}

interface GithubRelease {
  tag_name?: string;
  assets?: GithubAsset[];
}

const GITHUB_REPO =
  process.env.QCUT_GITHUB_REPO?.trim() ||
  process.env.GITHUB_REPOSITORY?.trim() ||
  'nguyenphuquyet/QCut-Studio-2.0';

// Preferred asset suffix for each platform, in order of preference.
// macOS uses .pkg because the app can open it directly with Installer.app.
const PREFERRED_SUFFIXES: Record<PlatformId, string[]> = {
  'windows-x64': ['-win-x64.msi', '-win-x64-portable.zip'],
  'linux-x64': ['-linux-x64.tar.gz'],
  'macos-arm64': ['-macos-arm64.pkg', '-macos-arm64.dmg', '-macos-arm64.zip'],
  'macos-x86_64': ['-macos-x86_64.pkg', '-macos-x86_64.dmg', '-macos-x86_64.zip'],
};

function assetSha256(digest: string | null | undefined): string {
  const value = (digest ?? '').trim().toLowerCase();
  const match = /^sha256:([a-f0-9]{64})$/.exec(value);
  return match ? match[1] : '';
}

/**
 * Build download entries for platforms missing from the admin release by
 * looking up the matching GitHub Release assets (tag `v<version>`).
 * Returns an empty object when the release cannot be fetched or has no
 * matching assets, so callers can safely ignore failures.
 */
export async function githubFallbackDownloads(
  version: string,
  missing: PlatformId[]
): Promise<Partial<Record<PlatformId, PlatformDownload>>> {
  if (missing.length === 0) return {};
  const normalized = version.trim().replace(/^[vV]/, '');
  const tag = `v${normalized}`;
  const headers: Record<string, string> = {
    Accept: 'application/vnd.github+json',
    'User-Agent': 'QCut-Studio-Update-Server',
  };
  const token = (process.env.GITHUB_TOKEN ?? '').trim();
  if (token) headers.Authorization = `Bearer ${token}`;

  let release: GithubRelease;
  try {
    const res = await fetch(
      `https://api.github.com/repos/${GITHUB_REPO}/releases/tags/${encodeURIComponent(tag)}`,
      {
        headers,
        cache: 'no-store',
        signal: AbortSignal.timeout(6000),
      }
    );
    if (!res.ok) return {};
    release = (await res.json()) as GithubRelease;
  } catch {
    return {};
  }

  const assets = Array.isArray(release.assets) ? release.assets : [];
  const result: Partial<Record<PlatformId, PlatformDownload>> = {};
  for (const platform of missing) {
    for (const suffix of PREFERRED_SUFFIXES[platform] ?? []) {
      const asset = assets.find((item) => {
        const name = String(item.name ?? '');
        return (
          name.endsWith(suffix) &&
          name.includes(`-${normalized}-`) &&
          /^https?:\/\//i.test(String(item.browser_download_url ?? ''))
        );
      });
      if (!asset) continue;
      result[platform] = {
        platform,
        downloadUrl: String(asset.browser_download_url),
        fileName: String(asset.name),
        sha256: assetSha256(asset.digest),
      };
      break;
    }
  }
  return result;
}
