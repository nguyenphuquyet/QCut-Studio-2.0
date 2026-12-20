'use client';

import { App as AntdApp, ConfigProvider, theme } from 'antd';
import viVN from 'antd/locale/vi_VN';

export default function Providers({ children }: { children: React.ReactNode }) {
  return (
    <ConfigProvider
      locale={viVN}
      theme={{
        algorithm: theme.defaultAlgorithm,
        token: {
          colorPrimary: '#2563eb',
          colorInfo: '#2563eb',
          colorSuccess: '#16a34a',
          colorWarning: '#d97706',
          colorError: '#dc2626',
          colorText: '#0f172a',
          colorTextSecondary: '#64748b',
          colorBorder: '#e2e8f0',
          colorBorderSecondary: '#eef2f7',
          colorBgLayout: '#f5f7fb',
          colorBgContainer: '#ffffff',
          borderRadius: 10,
          borderRadiusLG: 16,
          fontFamily:
            "'Segoe UI', system-ui, -apple-system, BlinkMacSystemFont, 'Helvetica Neue', Arial, sans-serif",
        },
        components: {
          Layout: {
            headerBg: '#ffffff',
            bodyBg: '#f5f7fb',
            footerBg: '#ffffff',
            headerHeight: 68,
            headerPadding: '0 24px',
          },
          Menu: {
            itemBg: 'transparent',
            itemColor: '#334155',
            itemHoverColor: '#2563eb',
            horizontalItemSelectedColor: '#2563eb',
            horizontalLineHeight: '66px',
          },
          Card: {
            borderRadiusLG: 16,
          },
          Button: {
            controlHeightLG: 44,
            fontWeight: 600,
          },
          Steps: {
            dotSize: 10,
          },
        },
      }}
    >
      <AntdApp>{children}</AntdApp>
    </ConfigProvider>
  );
}
