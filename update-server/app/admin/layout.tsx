import type { Metadata } from 'next';

export const metadata: Metadata = {
  title: 'Quản trị cập nhật — QCut Studio',
  description: 'Quản trị phát hành cập nhật cho ứng dụng QCut Studio.',
  robots: { index: false, follow: false },
};

export default function AdminLayout({ children }: { children: React.ReactNode }) {
  return children;
}
