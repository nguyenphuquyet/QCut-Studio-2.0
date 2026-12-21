'use client';

import { useState, type ReactNode } from 'react';
import { useRouter } from 'next/navigation';
import { Button, Layout, Menu, Space, Typography } from 'antd';
import {
  GlobalOutlined,
  LogoutOutlined,
  RocketOutlined,
  SettingOutlined,
} from '@ant-design/icons';

const { Sider, Header, Content } = Layout;
const { Text, Title } = Typography;

interface AdminShellProps {
  active: 'releases' | 'platform';
  title: string;
  subtitle?: string;
  extra?: ReactNode;
  children: ReactNode;
}

export default function AdminShell({ active, title, subtitle, extra, children }: AdminShellProps) {
  const router = useRouter();
  const [loggingOut, setLoggingOut] = useState(false);

  async function handleLogout() {
    setLoggingOut(true);
    try {
      await fetch('/api/admin/logout', { method: 'POST' });
    } finally {
      setLoggingOut(false);
      router.push('/admin');
      router.refresh();
    }
  }

  return (
    <Layout style={{ minHeight: '100vh' }}>
      <Sider
        width={236}
        breakpoint="lg"
        collapsedWidth={0}
        style={{
          background: '#ffffff',
          borderRight: '1px solid #e8edf5',
          position: 'sticky',
          top: 0,
          height: '100vh',
          overflow: 'auto',
          zIndex: 30,
        }}
      >
        <div style={{ padding: '18px 16px 12px' }}>
          <a href="/" className="brand">
            <span className="brand-mark small">
              <img src="/logo.png" alt="QCut Studio" className="brand-logo" />
            </span>
            <span>
              <span className="brand-name" style={{ fontSize: 16 }}>
                QCut Studio
              </span>
              <span className="brand-sub">Bảng quản trị</span>
            </span>
          </a>
        </div>
        <Menu
          mode="inline"
          selectedKeys={[active]}
          style={{ borderInlineEnd: 'none', padding: '4px 8px' }}
          onClick={({ key }) => {
            if (key === 'releases') router.push('/admin');
            else if (key === 'platform') router.push('/admin/platform');
            else if (key === 'home') router.push('/');
          }}
          items={[
            {
              key: 'releases',
              icon: <RocketOutlined />,
              label: 'Bản phát hành',
            },
            {
              key: 'platform',
              icon: <SettingOutlined />,
              label: 'QCut AI & Token',
            },
            {
              key: 'home',
              icon: <GlobalOutlined />,
              label: 'Trang giới thiệu',
            },
          ]}
        />
        <div
          style={{
            position: 'absolute',
            left: 0,
            right: 0,
            bottom: 0,
            padding: 12,
            borderTop: '1px solid #eef2f7',
            background: '#fff',
          }}
        >
          <Button
            block
            icon={<LogoutOutlined />}
            loading={loggingOut}
            onClick={handleLogout}
          >
            Đăng xuất
          </Button>
        </div>
      </Sider>
      <Layout>
        <Header
          style={{
            position: 'sticky',
            top: 0,
            zIndex: 20,
            height: 68,
            lineHeight: 'normal',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 16,
            background: 'rgba(255,255,255,0.94)',
            backdropFilter: 'blur(12px)',
            borderBottom: '1px solid #e8edf5',
            paddingInline: 24,
          }}
        >
          <div style={{ minWidth: 0 }}>
            <Title level={4} style={{ margin: 0, lineHeight: 1.25 }}>
              {title}
            </Title>
            {subtitle ? (
              <Text type="secondary" style={{ fontSize: 12.5 }}>
                {subtitle}
              </Text>
            ) : null}
          </div>
          <Space wrap size={8} style={{ flex: 'none' }}>
            {extra}
          </Space>
        </Header>
        <Content>
          <div className="admin-content" style={{ maxWidth: 1280 }}>
            {children}
          </div>
        </Content>
      </Layout>
    </Layout>
  );
}
