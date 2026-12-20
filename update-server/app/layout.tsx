import type { Metadata } from 'next';
import './globals.css';

export const metadata: Metadata = {
  title: 'QCut Studio Updates',
  description: 'Máy chủ kiểm tra và phát hành cập nhật cho QCut Studio',
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="vi">
      <body>{children}</body>
    </html>
  );
}
