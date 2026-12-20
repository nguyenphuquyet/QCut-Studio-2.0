import { latestRelease } from '@/lib/store';
import LandingPage, { type ReleaseInfo } from './landing-page';

export const dynamic = 'force-dynamic';

export default async function HomePage() {
  let latest: ReleaseInfo | null = null;
  let error = '';
  try {
    const release = await latestRelease();
    if (release) {
      latest = {
        version: release.version,
        notes: release.notes,
        downloadUrl: release.downloadUrl,
        fileName: release.fileName,
        sha256: release.sha256,
        mandatory: release.mandatory,
        publishedAt: release.publishedAt,
      };
    }
  } catch (e) {
    error = e instanceof Error ? e.message : 'Không đọc được dữ liệu';
  }
  return <LandingPage latest={latest} error={error} />;
}
