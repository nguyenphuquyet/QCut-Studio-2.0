import type { Metadata } from 'next';
import { AntdRegistry } from '@ant-design/nextjs-registry';
import Providers from './providers';
import './globals.css';

export const metadata: Metadata = {
  title: 'QCut Studio — Dựng video, phụ đề & lồng tiếng AI',
  description:
    'QCut Studio là ứng dụng dựng video, nhận dạng phụ đề, quét phụ đề cứng, dịch thuật AI và lồng tiếng bằng Piper trên Windows, Linux và macOS.',
  icons: {
    icon: '/logo.png',
    shortcut: '/logo.png',
    apple: '/logo.png',
  },
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="vi">
      <body>
        <AntdRegistry>
          <Providers>{children}</Providers>
        </AntdRegistry>
      </body>
    </html>
  );
}
