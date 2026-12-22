'use client';

import {
  Alert,
  Button,
  Card,
  Col,
  Divider,
  Empty,
  Flex,
  Layout,
  Menu,
  Row,
  Space,
  Steps,
  Tag,
  Typography,
} from 'antd';
import {
  ApiOutlined,
  AppleOutlined,
  ArrowRightOutlined,
  AudioOutlined,
  CheckCircleFilled,
  ClockCircleOutlined,
  CloudDownloadOutlined,
  CustomerServiceOutlined,
  DownloadOutlined,
  ExperimentOutlined,
  FileTextOutlined,
  FundProjectionScreenOutlined,
  InfoCircleOutlined,
  LinuxOutlined,
  PlayCircleOutlined,
  RocketOutlined,
  ScanOutlined,
  ScissorOutlined,
  SyncOutlined,
  ThunderboltOutlined,
  TranslationOutlined,
  VideoCameraOutlined,
  WindowsOutlined,
} from '@ant-design/icons';
import { PLATFORMS, defaultFileName, type PlatformId } from '@/lib/platforms';

const { Header, Content, Footer } = Layout;
const { Title, Paragraph, Text } = Typography;

export interface ReleaseDownloadInfo {
  platform: PlatformId;
  downloadUrl: string;
  fileName: string;
  sha256: string;
}

export interface ReleaseInfo {
  version: string;
  notes: string;
  downloadUrl: string;
  fileName: string;
  sha256: string;
  mandatory: boolean;
  publishedAt: string;
  downloads: ReleaseDownloadInfo[];
}

function platformIcon(platform: PlatformId) {
  if (platform === 'windows-x64') return <WindowsOutlined />;
  if (platform === 'linux-x64') return <LinuxOutlined />;
  return <AppleOutlined />;
}

function formatDate(value: string): string {
  if (!value) return '';
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleDateString('vi-VN', {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
  });
}

const FEATURES = [
  {
    icon: <FundProjectionScreenOutlined />,
    color: '#2563eb',
    bg: '#eff6ff',
    title: 'Dựng video nhiều lớp',
    desc: 'Quản lý phân đoạn, phụ đề, nhạc nền, overlay và thiết kế layer trực tiếp trên preview với timeline nhiều track.',
    tags: ['Timeline đa track', 'Layer preview', 'Overlay & hiệu ứng'],
  },
  {
    icon: <FileTextOutlined />,
    color: '#7c3aed',
    bg: '#f5f3ff',
    title: 'Nhận dạng phụ đề tự động',
    desc: 'faster-whisper (CTranslate2) chạy qua Python runtime đi kèm, CPU int8 trên mọi CPU hoặc GPU CUDA float16 tự quay về CPU.',
    tags: ['Whisper tiny → large-v3-turbo', 'VAD lọc khoảng lặng', 'Cập nhật % thời gian thực'],
  },
  {
    icon: <ScanOutlined />,
    color: '#0891b2',
    bg: '#ecfeff',
    title: 'Quét phụ đề cứng',
    desc: 'RapidOCR + ONNX Runtime native đọc chữ cứng trên khung hình qua FFmpeg, hỗ trợ nhiều ngôn ngữ và tự fallback CPU.',
    tags: ['RapidOCR', 'ONNX Runtime', 'CPU / GPU tùy chọn'],
  },
  {
    icon: <TranslationOutlined />,
    color: '#db2777',
    bg: '#fdf2f8',
    title: 'Dịch phụ đề bằng AI',
    desc: 'Bộ 10 prompt thể loại, ngữ cảnh dịch thông minh tự nén khi đầy, chia lô theo ngân sách token và tùy biến reasoning levels.',
    tags: ['Token budget', 'Tự nén ngữ cảnh', 'Reasoning levels'],
  },
  {
    icon: <CustomerServiceOutlined />,
    color: '#ea580c',
    bg: '#fff7ed',
    title: 'Lồng tiếng Piper',
    desc: 'Giọng Nữ hoạt ngôn được chọn mặc định, có thêm Nam tự tin; tự đồng bộ thời lượng, tái sử dụng audio cũ khi câu không đổi.',
    tags: ['Nữ hoạt ngôn', 'Nam tự tin', 'Cache thông minh'],
  },
  {
    icon: <VideoCameraOutlined />,
    color: '#16a34a',
    bg: '#f0fdf4',
    title: 'Xuất bản bằng FFmpeg',
    desc: 'Ghép video, phụ đề, giọng đọc, overlay và nhạc nền thành sản phẩm hoàn chỉnh; giao diện sáng/tối tùy biến.',
    tags: ['FFmpeg', 'Sáng / tối', 'Xuất nhanh'],
  },
  {
    icon: <CloudDownloadOutlined />,
    color: '#0284c7',
    bg: '#f0f9ff',
    title: 'Cập nhật trong ứng dụng',
    desc: 'Tự kiểm tra bản mới khi khởi động, hiện hộp thoại căn giữa với nút Tải xuống / Cập nhật, xác minh SHA-256 trước khi cài.',
    tags: ['Kiểm tra tự động', 'SHA-256', 'Cài đặt một chạm'],
  },
  {
    icon: <ExperimentOutlined />,
    color: '#4f46e5',
    bg: '#eef2ff',
    title: 'Công cụ đóng gói sẵn',
    desc: 'Bộ cài đi kèm FFmpeg/FFprobe, Piper + giọng, RapidOCR, Python + faster-whisper và ONNX Runtime động chính thức.',
    tags: ['Không cần cài Python', 'Windows / Linux / macOS', 'ONNX Runtime'],
  },
];

const WORKFLOW = [
  {
    title: 'Nhập video & media',
    description: 'Kéo thả video, ảnh, nhạc nền; sắp xếp layer trên timeline nhiều track.',
  },
  {
    title: 'Nhận dạng & phụ đề',
    description: 'faster-whisper tạo phụ đề theo thời gian thực hoặc RapidOCR quét phụ đề cứng.',
  },
  {
    title: 'Dịch & lồng tiếng AI',
    description: 'Dịch theo ngữ cảnh với reasoning levels, rồi lồng tiếng Piper đồng bộ thời lượng.',
  },
  {
    title: 'Render & xuất bản',
    description: 'Ghép phụ đề, giọng đọc, overlay và nhạc nền thành video hoàn chỉnh bằng FFmpeg.',
  },
];

export default function LandingPage({
  latest,
  error,
}: {
  latest: ReleaseInfo | null;
  error: string;
}) {
  const published = latest ? formatDate(latest.publishedAt) : '';
  const downloadByPlatform = new Map(
    (latest?.downloads ?? []).map((item) => [item.platform, item])
  );

  return (
    <Layout style={{ minHeight: '100vh' }}>
      <Header className="site-header" style={{ paddingInline: 24 }}>
        <div className="site-header-inner">
          <a href="/" className="brand">
            <span className="brand-mark">
              <img src="/logo.png" alt="QCut Studio" className="brand-logo" />
            </span>
            <span>
              <span className="brand-name">QCut Studio</span>
              <span className="brand-sub">Dựng video &amp; lồng tiếng AI</span>
            </span>
          </a>
          <Menu
            mode="horizontal"
            selectable={false}
            className="landing-nav"
            items={[
              { key: 'features', label: <a href="#features">Tính năng</a> },
              { key: 'workflow', label: <a href="#workflow">Quy trình</a> },
              { key: 'download', label: <a href="#download">Tải ứng dụng</a> },
              { key: 'changelog', label: <a href="#changelog">Có gì mới</a> },
            ]}
          />
          <div className="landing-actions">
            <Button type="primary" href="#download" icon={<DownloadOutlined />}>
              Tải ứng dụng
            </Button>
          </div>
        </div>
      </Header>

      <Content className="landing-main">
        <section className="hero">
          <div>
            <span className="hero-eyebrow">
              <RocketOutlined />
              QCut Studio 1.0.0 · Rust + egui/eframe
            </span>
            <Title level={1}>
              Dựng video, phụ đề và <span className="hero-highlight">lồng tiếng AI</span> trong một
              quy trình
            </Title>
            <Paragraph className="hero-lead">
              QCut Studio kết hợp nhận dạng giọng nói faster-whisper, quét phụ đề cứng RapidOCR, dịch
              thuật AI theo ngữ cảnh và lồng tiếng Piper — tất cả trong một ứng dụng desktop gọn nhẹ,
              chạy ổn định trên Windows, Linux và macOS.
            </Paragraph>
            <div className="hero-actions">
              <Button type="primary" size="large" href="#download" icon={<DownloadOutlined />}>
                Tải QCut Studio
              </Button>
              <Button size="large" href="#features" icon={<ArrowRightOutlined />}>
                Khám phá tính năng
              </Button>
            </div>
            <div className="hero-points">
              <span className="hero-point">
                <CheckCircleFilled /> Không cần cài Python thủ công
              </span>
              <span className="hero-point">
                <CheckCircleFilled /> Model &amp; công cụ đóng gói sẵn
              </span>
              <span className="hero-point">
                <CheckCircleFilled /> Tự động kiểm tra cập nhật
              </span>
            </div>
          </div>

          <div className="hero-visual">
            <div className="editor-mock">
              <div className="editor-mock-bar">
                <span className="editor-dot" style={{ background: '#f87171' }} />
                <span className="editor-dot" style={{ background: '#fbbf24' }} />
                <span className="editor-dot" style={{ background: '#34d399' }} />
                <span className="editor-mock-title">QCut Studio — Dự án mới</span>
                <div style={{ marginLeft: 'auto' }}>
                  <Tag color="blue" style={{ marginInlineEnd: 0 }}>
                    Preview
                  </Tag>
                </div>
              </div>
              <div className="editor-preview">
                <span className="play-badge">
                  <PlayCircleOutlined />
                </span>
                <span className="editor-subtitle-chip">
                  Xin chào các bạn, hôm nay chúng ta cùng tìm hiểu…
                </span>
              </div>
              <div className="timeline">
                <div className="timeline-row">
                  <span>Video</span>
                  <div className="timeline-track">
                    <span
                      className="timeline-clip"
                      style={{ left: 0, width: '100%', background: '#93c5fd' }}
                    />
                  </div>
                </div>
                <div className="timeline-row">
                  <span>Phụ đề</span>
                  <div className="timeline-track">
                    <span
                      className="timeline-clip"
                      style={{ left: '4%', width: '26%', background: '#c4b5fd' }}
                    />
                    <span
                      className="timeline-clip"
                      style={{ left: '34%', width: '30%', background: '#c4b5fd' }}
                    />
                    <span
                      className="timeline-clip"
                      style={{ left: '68%', width: '24%', background: '#c4b5fd' }}
                    />
                  </div>
                </div>
                <div className="timeline-row">
                  <span>Lồng tiếng</span>
                  <div className="timeline-track">
                    <span
                      className="timeline-clip"
                      style={{ left: '6%', width: '40%', background: '#fdba74' }}
                    />
                    <span
                      className="timeline-clip"
                      style={{ left: '52%', width: '40%', background: '#fdba74' }}
                    />
                  </div>
                </div>
                <div className="timeline-row">
                  <span>Nhạc nền</span>
                  <div className="timeline-track">
                    <span
                      className="timeline-clip"
                      style={{ left: 0, width: '100%', background: '#86efac' }}
                    />
                  </div>
                </div>
              </div>
              <div className="editor-footer">
                <Space size={6} wrap>
                  <Tag color="blue" icon={<TranslationOutlined />} style={{ marginInlineEnd: 0 }}>
                    Dịch AI
                  </Tag>
                  <Tag color="purple" icon={<AudioOutlined />} style={{ marginInlineEnd: 0 }}>
                    Piper TTS
                  </Tag>
                  <Tag color="cyan" icon={<FileTextOutlined />} style={{ marginInlineEnd: 0 }}>
                    Whisper
                  </Tag>
                </Space>
                <Text type="secondary" style={{ fontSize: 12 }}>
                  00:01:24 / 00:03:10
                </Text>
              </div>
            </div>

            <Card className="hero-float-card" styles={{ body: { padding: 14 } }}>
              <Flex align="center" gap={10}>
                <span
                  className="feature-icon"
                  style={{
                    marginBottom: 0,
                    width: 38,
                    height: 38,
                    fontSize: 18,
                    color: '#16a34a',
                    background: '#f0fdf4',
                  }}
                >
                  <SyncOutlined />
                </span>
                <div>
                  <Text strong style={{ display: 'block', fontSize: 13 }}>
                    {latest ? `Bản mới nhất v${latest.version}` : 'Sẵn sàng cập nhật'}
                  </Text>
                  <Text type="secondary" style={{ fontSize: 12 }}>
                    {latest && published ? `Phát hành ${published}` : 'Kiểm tra khi khởi động'}
                  </Text>
                </div>
              </Flex>
            </Card>
          </div>
        </section>

        <section id="features" className="section">
          <div className="section-head">
            <Tag color="blue" style={{ marginBottom: 12 }}>
              Tính năng nổi bật
            </Tag>
            <Title level={2} style={{ fontSize: 'clamp(26px, 3vw, 36px)', letterSpacing: '-0.03em' }}>
              Mọi thứ bạn cần để hoàn thiện video
            </Title>
            <Paragraph style={{ fontSize: 15.5, color: '#64748b', marginBottom: 0 }}>
              Từ nhận dạng lời thoại, dịch phụ đề đến lồng tiếng và render — gói gọn trong một ứng
              dụng desktop hiện đại.
            </Paragraph>
          </div>

          <Row gutter={[20, 20]}>
            {FEATURES.map((feature) => (
              <Col xs={24} sm={12} lg={6} key={feature.title}>
                <Card className="feature-card" styles={{ body: { padding: 22 } }}>
                  <span
                    className="feature-icon"
                    style={{ color: feature.color, background: feature.bg }}
                  >
                    {feature.icon}
                  </span>
                  <Title level={4} style={{ margin: '0 0 8px', fontSize: 16.5 }}>
                    {feature.title}
                  </Title>
                  <Paragraph style={{ color: '#64748b', fontSize: 13.5, lineHeight: 1.6 }}>
                    {feature.desc}
                  </Paragraph>
                  <Flex wrap gap={6}>
                    {feature.tags.map((tag) => (
                      <Tag key={tag} style={{ marginInlineEnd: 0, fontSize: 11.5 }}>
                        {tag}
                      </Tag>
                    ))}
                  </Flex>
                </Card>
              </Col>
            ))}
          </Row>
        </section>

        <section id="workflow" className="section">
          <div className="section-head">
            <Tag color="purple" style={{ marginBottom: 12 }}>
              Quy trình làm việc
            </Tag>
            <Title level={2} style={{ fontSize: 'clamp(26px, 3vw, 36px)', letterSpacing: '-0.03em' }}>
              Từ video thô đến bản hoàn chỉnh trong 4 bước
            </Title>
            <Paragraph style={{ fontSize: 15.5, color: '#64748b', marginBottom: 0 }}>
              Mỗi bước đều chạy cục bộ trên máy bạn, dữ liệu dự án được lưu an toàn trong thư mục ứng
              dụng.
            </Paragraph>
          </div>
          <div className="workflow-card">
            <Steps
              current={3}
              items={WORKFLOW.map((step) => ({
                title: step.title,
                description: step.description,
              }))}
            />
          </div>
        </section>

        <section id="download" className="section">
          <div className="section-head">
            <Tag color="green" style={{ marginBottom: 12 }}>
              Tải ứng dụng
            </Tag>
            <Title level={2} style={{ fontSize: 'clamp(26px, 3vw, 36px)', letterSpacing: '-0.03em' }}>
              Cài đặt QCut Studio
            </Title>
            <Paragraph style={{ fontSize: 15.5, color: '#64748b', marginBottom: 0 }}>
              Tải bản phát hành mới nhất và bắt đầu dựng video ngay hôm nay.
            </Paragraph>
          </div>

          <Card className="download-card" styles={{ body: { padding: 32 } }}>
            {error ? (
              <Alert
                type="error"
                showIcon
                message="Không đọc được thông tin phát hành"
                description={error}
                style={{ marginBottom: 24 }}
              />
            ) : null}
            <Row gutter={[32, 28]} align="middle">
              <Col xs={24} lg={14}>
                <span className="download-icon">
                  <CloudDownloadOutlined />
                </span>
                <Title level={3} style={{ margin: '0 0 10px' }}>
                  {latest ? `QCut Studio v${latest.version}` : 'QCut Studio'}
                </Title>
                {latest ? (
                  <>
                    <Flex wrap gap={8} style={{ marginBottom: 16 }}>
                      <Tag color="blue" icon={<ThunderboltOutlined />} style={{ marginInlineEnd: 0 }}>
                        Phiên bản {latest.version}
                      </Tag>
                      {published ? (
                        <Tag icon={<ClockCircleOutlined />} style={{ marginInlineEnd: 0 }}>
                          {published}
                        </Tag>
                      ) : null}
                      {latest.mandatory ? (
                        <Tag color="orange" style={{ marginInlineEnd: 0 }}>
                          Bắt buộc cập nhật
                        </Tag>
                      ) : null}
                    </Flex>
                    <Paragraph style={{ color: '#475569', fontSize: 15, lineHeight: 1.7 }}>
                      Bộ cài đặt đã bao gồm đầy đủ công cụ và model cần thiết. Ứng dụng cũng tự kiểm
                      tra bản mới khi khởi động và hỗ trợ cập nhật ngay bên trong ứng dụng.
                    </Paragraph>
                    <Flex wrap gap={12} align="center">
                      <Button size="large" href="/api/latest" target="_blank" icon={<ApiOutlined />}>
                        Xem API
                      </Button>
                    </Flex>
                    <Paragraph style={{ color: '#64748b', fontSize: 13.5, margin: '14px 0 0' }}>
                      Chọn đúng nền tảng bên dưới để tải bộ cài đặt qua máy chủ QCut Studio.
                    </Paragraph>
                  </>
                ) : (
                  <>
                    <Paragraph style={{ color: '#475569', fontSize: 15, lineHeight: 1.7 }}>
                      Hiện chưa có bản phát hành nào được đăng tải. Vui lòng quay lại sau để tải
                      phiên bản mới nhất.
                    </Paragraph>
                    <Flex wrap gap={12}>
                      <Button type="primary" size="large" disabled icon={<DownloadOutlined />}>
                        Chưa có bản phát hành
                      </Button>
                    </Flex>
                  </>
                )}
              </Col>

              <Col xs={24} lg={10}>
                <Card
                  size="small"
                  title="Yêu cầu hệ thống"
                  style={{ borderRadius: 14, background: '#fbfdff' }}
                >
                  <ul className="requirement-list">
                    <li>
                      <CheckCircleFilled />
                      <span>
                        Windows 10/11 64-bit (MSI hoặc bản portable), Linux x64 và macOS Intel
                        x86_64 / Apple Silicon
                      </span>
                    </li>
                    <li>
                      <CheckCircleFilled />
                      <span>
                        Đã đóng gói sẵn FFmpeg, Piper + giọng tiếng Việt, RapidOCR, Python runtime và
                        faster-whisper
                      </span>
                    </li>
                    <li>
                      <CheckCircleFilled />
                      <span>Không cần cài Python, LLVM hay CMake thủ công</span>
                    </li>
                    <li>
                      <CheckCircleFilled />
                      <span>
                        GPU NVIDIA / ONNX Runtime là tùy chọn — tự động quay về CPU khi không khả
                        dụng
                      </span>
                    </li>
                    <li>
                      <CheckCircleFilled />
                      <span>Dữ liệu dự án, model và bản cài được lưu cục bộ trên máy</span>
                    </li>
                  </ul>
                </Card>
              </Col>
            </Row>

            <Divider style={{ margin: '28px 0 22px' }} />

            <Flex
              align="center"
              justify="space-between"
              wrap
              gap={10}
              style={{ marginBottom: 14 }}
            >
              <div>
                <Text strong style={{ display: 'block', fontSize: 15.5 }}>
                  Chọn nền tảng
                </Text>
                <Text type="secondary" style={{ fontSize: 13 }}>
                  Bản cài đặt tương ứng cho từng hệ điều hành và kiến trúc CPU.
                </Text>
              </div>
              <Tag color="blue" style={{ marginInlineEnd: 0 }}>
                {latest ? `Phiên bản ${latest.version}` : 'Chưa có bản phát hành'}
              </Tag>
            </Flex>

            <Row gutter={[16, 16]}>
              {PLATFORMS.map((platform) => {
                const download = downloadByPlatform.get(platform.id);
                const fileName = latest
                  ? download?.fileName || defaultFileName(latest.version, platform.id)
                  : platform.fileHint;
                return (
                  <Col xs={24} sm={12} lg={6} key={platform.id}>
                    <Card
                      className={`platform-card${download ? '' : ' unavailable'}`}
                      styles={{
                        body: {
                          padding: 18,
                          height: '100%',
                          display: 'flex',
                          flexDirection: 'column',
                        },
                      }}
                    >
                      <Flex align="center" gap={10} style={{ marginBottom: 12 }}>
                        <span className="platform-icon">{platformIcon(platform.id)}</span>
                        <div>
                          <Text strong style={{ display: 'block', fontSize: 14.5 }}>
                            {platform.label}
                          </Text>
                          <Text type="secondary" style={{ fontSize: 12 }}>
                            {platform.hint}
                          </Text>
                        </div>
                      </Flex>
                      <Text
                        type="secondary"
                        className="file-name platform-file"
                        style={{ fontSize: 12, marginBottom: 14, flex: 1 }}
                      >
                        {fileName}
                      </Text>
                      {download ? (
                        <Button
                          type="primary"
                          block
                          href={download.downloadUrl}
                          icon={<DownloadOutlined />}
                        >
                          Tải cho {platform.buttonLabel}
                        </Button>
                      ) : (
                        <Button block disabled icon={<DownloadOutlined />}>
                          Chưa có bản phát hành
                        </Button>
                      )}
                    </Card>
                  </Col>
                );
              })}
            </Row>

            <Card
              size="small"
              style={{
                marginTop: 18,
                borderRadius: 14,
                background: '#fbfdff',
                borderColor: '#dbeafe',
              }}
              styles={{ body: { padding: 18 } }}
            >
              <Flex align="center" wrap gap={9} style={{ marginBottom: 8 }}>
                <WindowsOutlined style={{ color: '#2563eb', fontSize: 18 }} />
                <Text strong style={{ fontSize: 14.5 }}>
                  Hướng dẫn vượt cảnh báo Windows SmartScreen
                </Text>
                <Tag color="orange" style={{ marginInlineEnd: 0 }}>
                  Windows
                </Tag>
              </Flex>
              <Paragraph type="secondary" style={{ marginBottom: 12, fontSize: 13.5 }}>
                Khi mở bộ cài, Windows có thể hiện hộp thoại xanh{' '}
                <Text strong>“Windows protected your PC”</Text> vì bộ cài chưa có chứng chỉ số
                Microsoft (SmartScreen). Đây không phải lỗi — bạn vẫn cài đặt an toàn theo các bước
                sau:
              </Paragraph>
              <Row gutter={[12, 12]}>
                <Col xs={24} md={8}>
                  <div className="smartscreen-step">
                    <span className="smartscreen-step-num">1</span>
                    <div>
                      <Text strong>Bấm “More info”</Text>
                      <Text
                        type="secondary"
                        style={{ display: 'block', fontSize: 12.5, marginTop: 2 }}
                      >
                        Ở hộp thoại xanh, bấm dòng gạch chân{' '}
                        <Text strong>More info</Text> (Thông tin thêm) ở góc dưới bên trái.
                      </Text>
                    </div>
                  </div>
                </Col>
                <Col xs={24} md={8}>
                  <div className="smartscreen-step">
                    <span className="smartscreen-step-num">2</span>
                    <div>
                      <Text strong>Bấm “Run anyway”</Text>
                      <Text
                        type="secondary"
                        style={{ display: 'block', fontSize: 12.5, marginTop: 2 }}
                      >
                        Sau khi bấm More info, nút <Text strong>Run anyway</Text> (Vẫn chạy) sẽ
                        hiện ra — bấm để tiếp tục mở bộ cài QCut Studio.
                      </Text>
                    </div>
                  </div>
                </Col>
                <Col xs={24} md={8}>
                  <div className="smartscreen-step">
                    <span className="smartscreen-step-num">3</span>
                    <div>
                      <Text strong>Nếu file bị chặn tải</Text>
                      <Text
                        type="secondary"
                        style={{ display: 'block', fontSize: 12.5, marginTop: 2 }}
                      >
                        Chuột phải file <Text strong>.msi</Text> / <Text strong>.exe</Text> →
                        chọn <Text strong>Properties</Text> → tích <Text strong>Unblock</Text> →{' '}
                        <Text strong>OK</Text> rồi mở lại.
                      </Text>
                    </div>
                  </div>
                </Col>
              </Row>
              <Text
                type="secondary"
                style={{ display: 'block', marginTop: 12, fontSize: 12.5 }}
              >
                Chỉ tải QCut Studio từ trang này hoặc GitHub Release chính thức. Ứng dụng sẽ kiểm
                tra SHA-256 sau khi tải để đảm bảo file không bị thay đổi.
              </Text>
            </Card>

            {latest ? (
              <Text
                type="secondary"
                style={{ display: 'block', marginTop: 14, fontSize: 12.5 }}
              >
                Tệp được tải qua máy chủ QCut Studio và ứng dụng kiểm tra SHA-256 sau khi tải.
              </Text>
            ) : null}
          </Card>
        </section>

        <section id="changelog" className="section-tight">
          <div className="section-head">
            <Tag color="cyan" style={{ marginBottom: 12 }}>
              Có gì mới
            </Tag>
            <Title level={2} style={{ fontSize: 'clamp(24px, 2.6vw, 32px)', letterSpacing: '-0.03em' }}>
              Ghi chú phát hành
            </Title>
          </div>
          <Card className="release-notes-card" styles={{ body: { padding: 26 } }}>
            {latest ? (
              <>
                <Flex align="center" justify="space-between" wrap gap={10} style={{ marginBottom: 14 }}>
                  <Space wrap>
                    <Tag color="blue" style={{ marginInlineEnd: 0 }}>
                      v{latest.version}
                    </Tag>
                    {published ? (
                      <Text type="secondary">
                        <ClockCircleOutlined /> {published}
                      </Text>
                    ) : null}
                  </Space>
                  <Button
                    type="link"
                    href="#download"
                    icon={<DownloadOutlined />}
                    style={{ paddingInline: 0 }}
                  >
                    Tải bản này
                  </Button>
                </Flex>
                <Divider style={{ margin: '0 0 16px' }} />
                {latest.notes ? (
                  <Paragraph className="release-notes-text">{latest.notes}</Paragraph>
                ) : (
                  <Paragraph type="secondary" style={{ marginBottom: 0 }}>
                    Bản phát hành này chưa có mô tả thay đổi.
                  </Paragraph>
                )}
              </>
            ) : (
              <Empty
                image={Empty.PRESENTED_IMAGE_SIMPLE}
                description="Chưa có bản phát hành nào."
              />
            )}
          </Card>
        </section>

        <section className="section-tight">
          <Alert
            type="info"
            showIcon
            icon={<InfoCircleOutlined />}
            message="Tự động kiểm tra cập nhật"
            description={
              <span>
                Ứng dụng QCut Studio gọi <Text code>GET /api/latest</Text> khi khởi động. Khi có
                phiên bản cao hơn, hộp thoại cập nhật căn giữa màn hình sẽ hiện ra với nút{' '}
                <strong>Tải xuống</strong> và <strong>Cập nhật</strong> (tải, xác minh SHA-256 rồi mở
                bộ cài đặt).
              </span>
            }
          />
        </section>
      </Content>

      <Footer className="site-footer" style={{ padding: 0 }}>
        <div className="site-footer-inner">
          <Flex align="center" gap={10}>
            <span className="brand-mark small">
              <img src="/logo.png" alt="QCut Studio" className="brand-logo" />
            </span>
            <div>
              <Text strong style={{ display: 'block' }}>
                QCut Studio
              </Text>
              <Text type="secondary" style={{ fontSize: 12 }}>
                © 2026 QCut Studio
              </Text>
            </div>
          </Flex>
          <Space wrap>
            <Button type="link" href="/api/latest" target="_blank" icon={<ApiOutlined />}>
              /api/latest
            </Button>
          </Space>
        </div>
      </Footer>
    </Layout>
  );
}
