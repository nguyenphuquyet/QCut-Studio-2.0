'use client';

import { useCallback, useEffect, useState } from 'react';
import { upload } from '@vercel/blob/client';
import {
  Alert,
  Button,
  Card,
  Checkbox,
  Col,
  Divider,
  Empty,
  Flex,
  Form,
  Input,
  Layout,
  Popconfirm,
  Progress,
  Row,
  Space,
  Spin,
  Tag,
  Typography,
  Upload,
} from 'antd';
import {
  ApiOutlined,
  AppleOutlined,
  CheckOutlined,
  ClockCircleOutlined,
  CloudDownloadOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownloadOutlined,
  InfoCircleOutlined,
  LinkOutlined,
  LinuxOutlined,
  LockOutlined,
  LogoutOutlined,
  RocketOutlined,
  ScissorOutlined,
  SettingOutlined,
  UploadOutlined,
  UserOutlined,
  WindowsOutlined,
} from '@ant-design/icons';
import {
  PLATFORMS,
  PLATFORM_MAP,
  defaultFileName,
  platformDownloadPath,
  type PlatformDownload,
  type PlatformId,
} from '@/lib/platforms';

const { Header, Content } = Layout;
const { Title, Paragraph, Text } = Typography;

interface Release {
  id: string;
  version: string;
  notes: string;
  downloadUrl: string;
  fileName: string;
  sha256: string;
  downloads?: PlatformDownload[];
  mandatory: boolean;
  publishedAt: string;
}

interface SessionInfo {
  authenticated: boolean;
  username: string | null;
  credentialsConfigured: boolean;
  blobEnabled: boolean;
}

interface LoginValues {
  username: string;
  password: string;
}

interface PlatformFormValues {
  downloadUrl?: string;
  fileName?: string;
  sha256?: string;
}

interface PublishValues {
  version: string;
  notes?: string;
  mandatory?: boolean;
  downloads?: PlatformFormValues[];
}

const INITIAL_PUBLISH_VALUES: PublishValues = {
  version: '',
  notes: '',
  mandatory: false,
  downloads: PLATFORMS.map(() => ({ downloadUrl: '', fileName: '', sha256: '' })),
};

function platformIcon(id: PlatformId) {
  if (id === 'windows-x64') return <WindowsOutlined />;
  if (id === 'linux-x64') return <LinuxOutlined />;
  return <AppleOutlined />;
}

function formatDateTime(value: string): string {
  if (!value) return '';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleString('vi-VN');
}

async function sha256Hex(file: File): Promise<string | null> {
  if (!globalThis.crypto?.subtle) return null;
  if (file.size > 256 * 1024 * 1024) return null;
  try {
    const buf = await file.arrayBuffer();
    const digest = await crypto.subtle.digest('SHA-256', buf);
    return Array.from(new Uint8Array(digest))
      .map((b) => b.toString(16).padStart(2, '0'))
      .join('');
  } catch {
    return null;
  }
}

export default function AdminPage() {
  const [session, setSession] = useState<SessionInfo | null>(null);
  const [loadingSession, setLoadingSession] = useState(true);
  const [loggingIn, setLoggingIn] = useState(false);

  const [releases, setReleases] = useState<Release[]>([]);
  const [loadingReleases, setLoadingReleases] = useState(false);

  const [publishing, setPublishing] = useState(false);
  const [uploadingPlatform, setUploadingPlatform] = useState<PlatformId | null>(null);
  const [uploadPercent, setUploadPercent] = useState(0);
  const [uploadedFiles, setUploadedFiles] = useState<Partial<Record<PlatformId, string>>>({});

  const [error, setError] = useState('');
  const [message, setMessage] = useState('');
  const [apiUrl, setApiUrl] = useState('/api/latest');
  const [copied, setCopied] = useState(false);

  const [loginForm] = Form.useForm<LoginValues>();
  const [form] = Form.useForm<PublishValues>();
  const versionValue = Form.useWatch('version', form) ?? '';
  const versionHint = versionValue.trim().replace(/^[vV]/, '') || '1.0.0';
  const uploading = uploadingPlatform !== null;

  const loadSession = useCallback(async () => {
    setLoadingSession(true);
    try {
      const res = await fetch('/api/admin/session', { cache: 'no-store' });
      const data = (await res.json()) as SessionInfo;
      setSession(data);
    } catch {
      setError('Không kết nối được máy chủ');
    } finally {
      setLoadingSession(false);
    }
  }, []);

  const loadReleases = useCallback(async () => {
    setLoadingReleases(true);
    try {
      const res = await fetch('/api/admin/releases', { cache: 'no-store' });
      if (res.status === 401) {
        await loadSession();
        return;
      }
      const data = (await res.json()) as { releases?: Release[]; error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không tải được danh sách');
      setReleases(data.releases ?? []);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không tải được danh sách bản phát hành');
    } finally {
      setLoadingReleases(false);
    }
  }, [loadSession]);

  useEffect(() => {
    setApiUrl(`${window.location.origin}/api/latest`);
    void loadSession();
  }, [loadSession]);

  useEffect(() => {
    if (session?.authenticated) {
      void loadReleases();
    }
  }, [session?.authenticated, loadReleases]);

  async function handleLogin(values: LoginValues) {
    setError('');
    setMessage('');
    setLoggingIn(true);
    try {
      const res = await fetch('/api/admin/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: values.username, password: values.password }),
      });
      const data = (await res.json()) as { ok?: boolean; error?: string; username?: string };
      if (!res.ok) throw new Error(data.error ?? 'Đăng nhập thất bại');
      loginForm.setFieldValue('password', '');
      setSession((prev) => ({
        authenticated: true,
        username: data.username ?? values.username,
        credentialsConfigured: prev?.credentialsConfigured ?? true,
        blobEnabled: prev?.blobEnabled ?? false,
      }));
      await loadSession();
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Đăng nhập thất bại');
    } finally {
      setLoggingIn(false);
    }
  }

  async function handleLogout() {
    try {
      await fetch('/api/admin/logout', { method: 'POST' });
    } catch {
      // ignore
    }
    setReleases([]);
    setError('');
    setMessage('');
    setSession((prev) =>
      prev
        ? { ...prev, authenticated: false, username: null }
        : { authenticated: false, username: null, credentialsConfigured: true, blobEnabled: false }
    );
  }

  async function handleFileSelected(platform: PlatformId, file: File | null) {
    if (!file) return;
    setError('');
    setMessage('');
    if (!session?.blobEnabled) {
      setError(
        'Vercel Blob chưa được cấu hình. Hãy dán URL tải xuống hoặc bật Blob store trên Vercel.'
      );
      return;
    }
    const index = PLATFORMS.findIndex((item) => item.id === platform);
    if (index < 0) return;
    setUploadingPlatform(platform);
    setUploadPercent(0);
    setUploadedFiles((prev) => {
      const next = { ...prev };
      delete next[platform];
      return next;
    });
    try {
      const safeName = file.name.replace(/[^A-Za-z0-9._-]/g, '_');
      const pathname = `qcut-updates/files/${platform}/${Date.now()}-${safeName}`;
      const blob = await upload(pathname, file, {
        access: 'public',
        handleUploadUrl: '/api/upload',
        onUploadProgress: (event) => {
          if (typeof event.percentage === 'number') {
            setUploadPercent(Math.round(event.percentage));
          }
        },
      });
      form.setFieldValue(['downloads', index, 'downloadUrl'], blob.url);
      form.setFieldValue(['downloads', index, 'fileName'], file.name);
      form.setFieldValue(['downloads', index, 'sha256'], '');
      setUploadPercent(100);
      const hash = await sha256Hex(file);
      if (hash) form.setFieldValue(['downloads', index, 'sha256'], hash);
      setUploadedFiles((prev) => ({ ...prev, [platform]: file.name }));
      setMessage(
        `Đã tải lên ${file.name} cho ${PLATFORM_MAP[platform].label}.${hash ? ' Đã tự tính SHA-256.' : ''}`
      );
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Upload file thất bại');
    } finally {
      setUploadingPlatform(null);
    }
  }

  async function handlePublish(values: PublishValues) {
    setError('');
    setMessage('');
    setPublishing(true);
    try {
      const downloads = PLATFORMS.map((platform, index) => {
        const entry = values.downloads?.[index] ?? {};
        return {
          platform: platform.id,
          downloadUrl: (entry.downloadUrl ?? '').trim(),
          fileName: (entry.fileName ?? '').trim(),
          sha256: (entry.sha256 ?? '').trim(),
        };
      }).filter((item) => item.downloadUrl || item.fileName || item.sha256);
      if (downloads.length === 0) {
        throw new Error('Cần nhập hoặc tải lên ít nhất một tệp cho một nền tảng');
      }
      const missingUrl = downloads.find((item) => !item.downloadUrl);
      if (missingUrl) {
        throw new Error(
          `Thiếu URL tải xuống cho ${PLATFORM_MAP[missingUrl.platform].label}`
        );
      }
      const payload = {
        version: (values.version ?? '').trim(),
        notes: (values.notes ?? '').trim(),
        downloads,
        mandatory: Boolean(values.mandatory),
      };
      const res = await fetch('/api/admin/releases', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload),
      });
      const data = (await res.json()) as { ok?: boolean; error?: string; release?: Release };
      if (!res.ok) throw new Error(data.error ?? 'Không phát hành được');
      setMessage(`Đã phát hành phiên bản v${data.release?.version ?? payload.version}.`);
      form.resetFields();
      setUploadedFiles({});
      setUploadPercent(0);
      // Vercel Blob can take a few seconds to propagate an overwrite to reads,
      // so reflect the new release locally right away instead of re-fetching.
      const created = data.release;
      if (created) {
        setReleases((prev) =>
          [created, ...prev.filter((r) => r.version !== created.version)].sort((a, b) =>
            b.version.localeCompare(a.version, undefined, { numeric: true })
          )
        );
      } else {
        await loadReleases();
      }
    } catch (e2) {
      setError(e2 instanceof Error ? e2.message : 'Không phát hành được');
    } finally {
      setPublishing(false);
    }
  }

  async function handleDelete(release: Release) {
    setError('');
    setMessage('');
    try {
      const res = await fetch(`/api/admin/releases/${release.id}`, { method: 'DELETE' });
      const data = (await res.json()) as { ok?: boolean; error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không xóa được');
      setMessage(`Đã xóa phiên bản v${release.version}.`);
      setReleases((prev) => prev.filter((r) => r.id !== release.id));
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không xóa được');
    }
  }

  async function handleCopyApi() {
    try {
      await navigator.clipboard.writeText(apiUrl);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      setError('Không sao chép được URL');
    }
  }

  if (loadingSession) {
    return (
      <Layout style={{ minHeight: '100vh' }}>
        <Content
          style={{ display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 24 }}
        >
          <Card style={{ width: '100%', maxWidth: 420 }}>
            <Flex vertical align="center" gap={16} style={{ padding: '24px 0' }}>
              <Spin size="large" />
              <Text type="secondary">Đang tải...</Text>
            </Flex>
          </Card>
        </Content>
      </Layout>
    );
  }

  if (!session?.authenticated) {
    return (
      <Layout style={{ minHeight: '100vh' }}>
        <Content
          style={{ display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 24 }}
        >
          <Card
            style={{
              width: '100%',
              maxWidth: 420,
              boxShadow: '0 20px 50px rgba(15, 23, 42, 0.08)',
            }}
            styles={{ body: { padding: 28 } }}
          >
            <Flex align="center" gap={12} style={{ marginBottom: 18 }}>
              <span className="brand-mark">
                <img src="/logo.png" alt="QCut Studio" className="brand-logo" />
              </span>
              <div>
                <Title level={4} style={{ margin: 0 }}>
                  Quản trị cập nhật
                </Title>
                <Text type="secondary" style={{ fontSize: 12.5 }}>
                  QCut Studio
                </Text>
              </div>
            </Flex>
            <Paragraph type="secondary" style={{ marginBottom: 20 }}>
              Đăng nhập để phát hành phiên bản mới cho QCut Studio.
            </Paragraph>

            {!session?.credentialsConfigured ? (
              <Alert
                type="error"
                showIcon
                message="Máy chủ chưa cấu hình tài khoản admin"
                description={
                  <span>
                    Hãy đặt biến môi trường <Text code>ADMIN_USERNAME</Text> và{' '}
                    <Text code>ADMIN_PASSWORD</Text> trên Vercel.
                  </span>
                }
                style={{ marginBottom: 16 }}
              />
            ) : null}
            {error ? (
              <Alert type="error" showIcon message={error} style={{ marginBottom: 16 }} />
            ) : null}

            <Form
              form={loginForm}
              layout="vertical"
              onFinish={handleLogin}
              requiredMark={false}
              size="large"
            >
              <Form.Item
                name="username"
                label="Tài khoản"
                rules={[{ required: true, message: 'Nhập tài khoản' }]}
              >
                <Input
                  prefix={<UserOutlined />}
                  autoComplete="username"
                  placeholder="Tài khoản quản trị"
                />
              </Form.Item>
              <Form.Item
                name="password"
                label="Mật khẩu"
                rules={[{ required: true, message: 'Nhập mật khẩu' }]}
              >
                <Input.Password
                  prefix={<LockOutlined />}
                  autoComplete="current-password"
                  placeholder="Mật khẩu"
                />
              </Form.Item>
              <Form.Item style={{ marginBottom: 12 }}>
                <Button type="primary" htmlType="submit" block loading={loggingIn}>
                  Đăng nhập
                </Button>
              </Form.Item>
            </Form>
            <Divider plain style={{ margin: '12px 0' }}>
              hoặc
            </Divider>
            <Button block href="/" icon={<ScissorOutlined />}>
              Về trang chủ
            </Button>
          </Card>
        </Content>
      </Layout>
    );
  }

  const latestId = releases[0]?.id;

  return (
    <Layout style={{ minHeight: '100vh' }}>
      <Header
        style={{
          position: 'sticky',
          top: 0,
          zIndex: 20,
          borderBottom: '1px solid #e8edf5',
          paddingInline: 24,
        }}
      >
        <div className="admin-header-inner">
          <a href="/" className="brand">
            <span className="brand-mark small">
              <img src="/logo.png" alt="QCut Studio" className="brand-logo" />
            </span>
            <span>
              <span className="brand-name" style={{ fontSize: 17 }}>
                QCut Studio
              </span>
              <span className="brand-sub">Quản trị cập nhật</span>
            </span>
          </a>
          <Space wrap size={8}>
            <Tag
              color={session.blobEnabled ? 'green' : 'orange'}
              icon={<CloudDownloadOutlined />}
              style={{ marginInlineEnd: 0 }}
            >
              {session.blobEnabled ? 'Vercel Blob: sẵn sàng' : 'Vercel Blob: chưa bật'}
            </Tag>
            <Button icon={<SettingOutlined />} href="/admin/platform">
              QCut AI / Token
            </Button>
            <Button icon={<LogoutOutlined />} onClick={handleLogout}>
              Đăng xuất
            </Button>
          </Space>
        </div>
      </Header>

      <Content>
        <div className="admin-content">
          <Flex
            justify="space-between"
            align="flex-end"
            wrap
            gap={12}
            style={{ marginBottom: 20 }}
          >
            <div>
              <Title level={3} style={{ margin: 0 }}>
                Quản trị cập nhật
              </Title>
              <Paragraph type="secondary" style={{ margin: '4px 0 0' }}>
                Xin chào <Text strong>{session.username}</Text> · Phiên bản mới nhất tự động được trả
                về tại <Text code>/api/latest</Text>
              </Paragraph>
            </div>
            <Button type="link" href="/" icon={<ScissorOutlined />} style={{ paddingInline: 0 }}>
              Xem trang giới thiệu
            </Button>
          </Flex>

          {error ? (
            <Alert
              type="error"
              showIcon
              message={error}
              style={{ marginBottom: 16 }}
            />
          ) : null}
          {message ? (
            <Alert
              type="success"
              showIcon
              message={message}
              style={{ marginBottom: 16 }}
            />
          ) : null}

          <Row gutter={[24, 24]}>
            <Col xs={24} xl={11}>
              <Card
                title={
                  <Space>
                    <RocketOutlined style={{ color: '#2563eb' }} />
                    Phát hành phiên bản mới
                  </Space>
                }
                styles={{ body: { paddingTop: 16 } }}
              >
                <Paragraph type="secondary" style={{ marginBottom: 18 }}>
                  Nhập phiên bản, sau đó với mỗi nền tảng hãy tải file lên Vercel Blob hoặc dán URL
                  nguồn lưu trữ. Người dùng luôn tải qua đường dẫn proxy của máy chủ, không dùng trực
                  tiếp link gốc.
                </Paragraph>

                <Form
                  form={form}
                  layout="vertical"
                  onFinish={handlePublish}
                  initialValues={INITIAL_PUBLISH_VALUES}
                >
                  <Form.Item
                    name="version"
                    label="Phiên bản"
                    rules={[
                      { required: true, message: 'Nhập phiên bản' },
                      {
                        pattern: /^\d+(\.\d+){0,3}([-+][0-9A-Za-z.-]+)?$/,
                        message: 'Ví dụ: 1.0.0',
                      },
                    ]}
                  >
                    <Input placeholder="1.0.0" prefix={<Text type="secondary">v</Text>} />
                  </Form.Item>

                  <Form.Item
                    label="Tệp cài đặt theo nền tảng"
                    style={{ marginBottom: 12 }}
                    extra={
                      session.blobEnabled
                        ? 'File tối đa 1 GB, tải trực tiếp lên Vercel Blob. SHA-256 được tự tính cho file dưới 256 MB.'
                        : 'Chưa cấu hình Vercel Blob — hãy dán URL nguồn cho từng nền tảng.'
                    }
                  >
                    <Flex vertical gap={12}>
                      {PLATFORMS.map((platform, index) => {
                        const isUploading = uploadingPlatform === platform.id;
                        const uploadedName = uploadedFiles[platform.id];
                        return (
                          <Card
                            key={platform.id}
                            size="small"
                            className="admin-platform-card"
                            styles={{ body: { padding: 14 } }}
                          >
                            <Flex
                              justify="space-between"
                              align="center"
                              wrap
                              gap={8}
                              style={{ marginBottom: 10 }}
                            >
                              <Space size={8}>
                                <span className="platform-icon small">
                                  {platformIcon(platform.id)}
                                </span>
                                <div>
                                  <Text strong style={{ display: 'block', fontSize: 13.5 }}>
                                    {platform.label}
                                  </Text>
                                  <Text type="secondary" style={{ fontSize: 12 }}>
                                    {platform.hint}
                                  </Text>
                                </div>
                              </Space>
                              {session.blobEnabled ? (
                                <Upload
                                  name="file"
                                  multiple={false}
                                  showUploadList={false}
                                  disabled={uploading}
                                  accept=".msi,.exe,.zip,.gz,.tgz,.dmg,.pkg"
                                  beforeUpload={(file) => {
                                    void handleFileSelected(platform.id, file);
                                    return Upload.LIST_IGNORE;
                                  }}
                                >
                                  <Button
                                    size="small"
                                    icon={<UploadOutlined />}
                                    loading={isUploading}
                                    disabled={uploading && !isUploading}
                                  >
                                    {isUploading ? `Đang tải ${uploadPercent}%` : 'Tải file lên'}
                                  </Button>
                                </Upload>
                              ) : null}
                            </Flex>
                            {isUploading ? (
                              <Progress
                                percent={uploadPercent}
                                size="small"
                                status="active"
                                style={{ marginBottom: 8 }}
                              />
                            ) : null}
                            {uploadedName && !isUploading ? (
                              <Alert
                                type="success"
                                showIcon
                                message={`Đã tải lên: ${uploadedName}`}
                                style={{ marginBottom: 8 }}
                              />
                            ) : null}
                            <Form.Item
                              name={['downloads', index, 'downloadUrl']}
                              style={{ marginBottom: 8 }}
                              rules={[
                                {
                                  validator: (_, value?: string) =>
                                    !value || /^https?:\/\//i.test(value)
                                      ? Promise.resolve()
                                      : Promise.reject(
                                          new Error('URL phải bắt đầu bằng http:// hoặc https://')
                                        ),
                                },
                              ]}
                            >
                              <Input
                                size="small"
                                placeholder="https://... (URL nguồn lưu trữ)"
                                prefix={<LinkOutlined />}
                              />
                            </Form.Item>
                            <Row gutter={8}>
                              <Col xs={24} sm={10}>
                                <Form.Item
                                  name={['downloads', index, 'fileName']}
                                  style={{ marginBottom: 0 }}
                                >
                                  <Input
                                    size="small"
                                    placeholder={defaultFileName(versionHint, platform.id)}
                                  />
                                </Form.Item>
                              </Col>
                              <Col xs={24} sm={14}>
                                <Form.Item
                                  name={['downloads', index, 'sha256']}
                                  style={{ marginBottom: 0 }}
                                  rules={[
                                    {
                                      pattern: /^$|^[a-fA-F0-9]{64}$/,
                                      message: 'SHA-256 phải gồm đúng 64 ký tự hex',
                                    },
                                  ]}
                                >
                                  <Input
                                    size="small"
                                    className="mono"
                                    placeholder="SHA-256 (tùy chọn)"
                                  />
                                </Form.Item>
                              </Col>
                            </Row>
                          </Card>
                        );
                      })}
                    </Flex>
                  </Form.Item>

                  <Form.Item name="notes" label="Mô tả thay đổi">
                    <Input.TextArea
                      rows={5}
                      placeholder="Các tính năng mới, sửa lỗi..."
                      style={{ resize: 'vertical' }}
                    />
                  </Form.Item>

                  <Form.Item name="mandatory" valuePropName="checked" style={{ marginBottom: 18 }}>
                    <Checkbox>Bắt buộc cập nhật</Checkbox>
                  </Form.Item>

                  <Form.Item style={{ marginBottom: 0 }}>
                    <Button
                      type="primary"
                      htmlType="submit"
                      size="large"
                      icon={<RocketOutlined />}
                      loading={publishing}
                      disabled={uploading}
                      block
                    >
                      {publishing ? 'Đang phát hành...' : 'Phát hành'}
                    </Button>
                  </Form.Item>
                </Form>
              </Card>
            </Col>

            <Col xs={24} xl={13}>
              <Card
                title={
                  <Space>
                    <SettingOutlined style={{ color: '#7c3aed' }} />
                    Đã phát hành
                  </Space>
                }
                extra={<Tag color="blue">{releases.length} bản phát hành</Tag>}
                styles={{ body: { paddingTop: 16 } }}
              >
                <Paragraph type="secondary" style={{ marginBottom: 14 }}>
                  Ứng dụng tự so sánh phiên bản với phiên bản cao nhất trong danh sách.
                </Paragraph>

                <div style={{ marginBottom: 4 }}>
                  <Text strong style={{ fontSize: 13 }}>
                    URL kiểm tra cập nhật
                  </Text>
                  <Space.Compact style={{ width: '100%', marginTop: 6 }}>
                    <Input readOnly value={apiUrl} prefix={<ApiOutlined />} className="mono" />
                    <Button
                      icon={copied ? <CheckOutlined /> : <CopyOutlined />}
                      onClick={handleCopyApi}
                    >
                      {copied ? 'Đã sao chép' : 'Sao chép'}
                    </Button>
                  </Space.Compact>
                </div>

                <Divider style={{ margin: '18px 0' }} />

                {loadingReleases ? (
                  <Flex justify="center" style={{ padding: '32px 0' }}>
                    <Spin tip="Đang tải danh sách...">
                      <div style={{ width: 160, height: 48 }} />
                    </Spin>
                  </Flex>
                ) : releases.length === 0 ? (
                  <Empty
                    image={Empty.PRESENTED_IMAGE_SIMPLE}
                    description="Chưa có bản phát hành nào."
                  />
                ) : (
                  <Flex vertical gap={12}>
                    {releases.map((release) => (
                      <Card
                        key={release.id}
                        size="small"
                        style={{ borderRadius: 12, background: '#fbfdff' }}
                        styles={{ body: { padding: 14 } }}
                      >
                        <Flex justify="space-between" align="center" wrap gap={8}>
                          <Space wrap size={6}>
                            <Text strong style={{ fontSize: 15 }}>
                              v{release.version}
                            </Text>
                            {release.id === latestId ? (
                              <Tag color="green" style={{ marginInlineEnd: 0 }}>
                                Mới nhất
                              </Tag>
                            ) : null}
                            {release.mandatory ? (
                              <Tag color="orange" style={{ marginInlineEnd: 0 }}>
                                Bắt buộc
                              </Tag>
                            ) : null}
                          </Space>
                          {release.publishedAt ? (
                            <Text type="secondary" style={{ fontSize: 12 }}>
                              <ClockCircleOutlined /> {formatDateTime(release.publishedAt)}
                            </Text>
                          ) : null}
                        </Flex>

                        {release.notes ? (
                          <Paragraph
                            style={{
                              whiteSpace: 'pre-wrap',
                              margin: '8px 0 6px',
                              fontSize: 13.5,
                              color: '#334155',
                            }}
                          >
                            {release.notes}
                          </Paragraph>
                        ) : null}

                        <Flex vertical gap={6} style={{ marginTop: 8 }}>
                          {(release.downloads ?? []).length === 0 ? (
                            <Text type="secondary" style={{ fontSize: 12.5 }}>
                              (không rõ tên file)
                            </Text>
                          ) : (
                            (release.downloads ?? []).map((download) => (
                              <div key={download.platform} className="admin-download-row">
                                <Flex
                                  justify="space-between"
                                  align="center"
                                  wrap
                                  gap={6}
                                >
                                  <Space size={6} wrap>
                                    <Tag color="blue" style={{ marginInlineEnd: 0 }}>
                                      {PLATFORM_MAP[download.platform]?.shortLabel ??
                                        download.platform}
                                    </Tag>
                                    <Text className="file-name" style={{ fontSize: 12.5 }}>
                                      {download.fileName}
                                    </Text>
                                  </Space>
                                  <Button
                                    size="small"
                                    type="link"
                                    icon={<DownloadOutlined />}
                                    href={platformDownloadPath(release.version, download.platform)}
                                    target="_blank"
                                    rel="noreferrer"
                                    style={{ paddingInline: 0 }}
                                  >
                                    Link proxy
                                  </Button>
                                </Flex>
                                {download.sha256 ? (
                                  <div className="mono muted" style={{ marginTop: 2 }}>
                                    SHA-256: {download.sha256}
                                  </div>
                                ) : null}
                              </div>
                            ))
                          )}
                        </Flex>

                        <Flex justify="flex-end" gap={8} style={{ marginTop: 10 }}>
                          <Popconfirm
                            title={`Xóa bản phát hành v${release.version}?`}
                            description="Hành động này không thể hoàn tác."
                            okText="Xóa"
                            cancelText="Hủy"
                            okButtonProps={{ danger: true }}
                            onConfirm={() => handleDelete(release)}
                          >
                            <Button size="small" danger icon={<DeleteOutlined />}>
                              Xóa
                            </Button>
                          </Popconfirm>
                        </Flex>
                      </Card>
                    ))}
                  </Flex>
                )}

                <Alert
                  type="info"
                  showIcon
                  icon={<InfoCircleOutlined />}
                  style={{ marginTop: 18 }}
                  message="Cơ chế cập nhật & tải xuống"
                  description={
                    <span>
                      QCut Studio gọi <Text code>GET /api/latest</Text> khi khởi động và hiển thị hộp
                      thoại cập nhật ở giữa màn hình nếu phiên bản máy chủ cao hơn phiên bản ứng
                      dụng. API công khai chỉ trả về đường dẫn proxy{' '}
                      <Text code>/api/download/&lt;version&gt;/&lt;platform&gt;</Text>; máy chủ tự
                      lấy tệp từ URL nguồn rồi truyền lại cho người dùng.
                    </span>
                  }
                />
              </Card>
            </Col>
          </Row>
        </div>
      </Content>
    </Layout>
  );
}
