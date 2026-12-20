import { latestRelease, releaseJson } from '@/lib/store';
import LandingPage, { type ReleaseInfo } from './landing-page';

export const dynamic = 'force-dynamic';

export default async function HomePage() {
  let latest: ReleaseInfo | null = null;
  let error = '';
  try {
    const release = await latestRelease();
    if (release) {
      latest = releaseJson(release);
    }
  } catch (e) {
    error = e instanceof Error ? e.message : 'Không đọc được dữ liệu';
  }
  return <LandingPage latest={latest} error={error} />;
}
