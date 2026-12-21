// Client-side cache shared between /admin and /admin/platform so switching
// sidebar pages renders immediately instead of flashing a loading skeleton.
export interface AdminCache {
  session: unknown | null;
  releases: unknown | null;
  platform: unknown | null;
}

export const adminCache: AdminCache = {
  session: null,
  releases: null,
  platform: null,
};

export function clearAdminCache(): void {
  adminCache.session = null;
  adminCache.releases = null;
  adminCache.platform = null;
}
