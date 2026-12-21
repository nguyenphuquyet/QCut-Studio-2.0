'use client';

import { useCallback, useEffect, useState, type ReactNode } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Input,
  InputNumber,
  Layout,
  Row,
  Space,
  Switch,
  Table,
  Tabs,
  Tag,
  Typography,
} from 'antd';
import {
  SaveOutlined,
  PlusOutlined,
  DeleteOutlined,
  ArrowUpOutlined,
  ArrowDownOutlined,
} from '@ant-design/icons';
import AdminShell from '@/components/AdminShell';
import { adminCache } from '@/lib/admin-cache';

const { Content } = Layout;
const { Title, Text } = Typography;

interface Pricing {
  inputVndPer1m: number;
  outputVndPer1m: number;
  freeTokensOnSignup: number;
}

interface TokenPackage {
  id: string;
  name: string;
  tokens: number;
  bonusTokens: number;
  priceVnd: number;
}

interface PaymentConfig {
  enabled: boolean;
  merchantId: string;
  secretKey: string;
  apiKey: string;
  clientId: string;
  checksumKey: string;
  webhookSecret: string;
  endpoint: string;
  bankId: string;
  bankAccount: string;
  accountName: string;
  returnUrl: string;
}

interface AiModel {
  id: string;
  name: string;
  model: string;
  enabled: boolean;
}

interface AiProvider {
  id: string;
  name: string;
  baseUrl: string;
  apiKey: string;
  enabled: boolean;
  models: AiModel[];
}

interface PlatformConfig {
  pricing: Pricing;
  packages: TokenPackage[];
  aiProviders: AiProvider[];
  payments: Record<'sepay' | 'gpmpay' | 'payos' | 'tinopay', PaymentConfig>;
}

interface UserRow {
  id: string;
  email: string;
  name: string;
  tokens: number;
  usagePercent: number;
  totalInputTokens: number;
  totalOutputTokens: number;
  tokensSpent: number;
  tokensPurchased: number;
  createdAt: string;
}

interface TxRow {
  id: string;
  userId: string;
  provider: string;
  packageId: string;
  amountVnd: number;
  tokens: number;
  status: string;
  createdAt: string;
  paidAt: string;
}

interface SessionInfo {
  authenticated: boolean;
  username: string | null;
}

interface PlatformPayload {
  config: PlatformConfig;
  users: UserRow[];
  transactions: TxRow[];
}

const PROVIDERS: { id: keyof PlatformConfig['payments']; label: string }[] = [
  { id: 'sepay', label: 'SePay' },
  { id: 'gpmpay', label: 'GPMPay' },
  { id: 'payos', label: 'PayOS' },
  { id: 'tinopay', label: 'TinoPay' },
];

function VSpace({ children }: { children: ReactNode }) {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 16, width: '100%' }}>
      {children}
    </div>
  );
}

export default function AdminPlatformPage() {
  const cached = adminCache.platform as PlatformPayload | null;
  const [session, setSession] = useState<SessionInfo | null>(
    () => (adminCache.session as SessionInfo | null) ?? null
  );
  const [loading, setLoading] = useState(!cached);
  const [saving, setSaving] = useState(false);
  const [config, setConfig] = useState<PlatformConfig | null>(cached?.config ?? null);
  const [users, setUsers] = useState<UserRow[]>(cached?.users ?? []);
  const [transactions, setTransactions] = useState<TxRow[]>(cached?.transactions ?? []);
  const [error, setError] = useState('');
  const [message, setMessage] = useState('');
  const [adjustUser, setAdjustUser] = useState('');
  const [adjustDelta, setAdjustDelta] = useState<number>(100000);

  const applyPayload = useCallback((data: Partial<PlatformPayload>) => {
    if (data.config) setConfig(data.config);
    if (data.users) setUsers(data.users);
    if (data.transactions) setTransactions(data.transactions);
    if (data.config) {
      adminCache.platform = {
        config: data.config,
        users: data.users ?? [],
        transactions: data.transactions ?? [],
      };
    }
  }, []);

  const loadSession = useCallback(async () => {
    const res = await fetch('/api/admin/session', { cache: 'no-store' });
    const data = (await res.json()) as SessionInfo;
    adminCache.session = data;
    setSession(data);
    return data;
  }, []);

  const loadPlatform = useCallback(async () => {
    if (!adminCache.platform) setLoading(true);
    setError('');
    try {
      const res = await fetch('/api/admin/platform', { cache: 'no-store' });
      if (res.status === 401) {
        await loadSession();
        return;
      }
      const data = (await res.json()) as Partial<PlatformPayload> & { error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không tải được dữ liệu');
      applyPayload(data);
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không tải được dữ liệu');
    } finally {
      setLoading(false);
    }
  }, [applyPayload, loadSession]);

  useEffect(() => {
    void (async () => {
      const s = await loadSession();
      if (s.authenticated) await loadPlatform();
      else setLoading(false);
    })();
  }, [loadSession, loadPlatform]);

  function updateConfig(patch: Partial<PlatformConfig>) {
    setConfig((prev) => (prev ? { ...prev, ...patch } : prev));
  }

  function updatePricing(patch: Partial<Pricing>) {
    setConfig((prev) => (prev ? { ...prev, pricing: { ...prev.pricing, ...patch } } : prev));
  }

  function addAiProvider() {
    setConfig((prev) => {
      if (!prev) return prev;
      const id = `ai-${Date.now().toString(36)}`;
      const list = prev.aiProviders ?? [];
      return {
        ...prev,
        aiProviders: [
          ...list,
          {
            id,
            name: `Nhà cung cấp ${list.length + 1}`,
            baseUrl: '',
            apiKey: '',
            enabled: true,
            models: [
              {
                id: `model-${Date.now().toString(36)}`,
                name: 'Model 1',
                model: '',
                enabled: true,
              },
            ],
          },
        ],
      };
    });
  }

  function updateAiProvider(index: number, patch: Partial<AiProvider>) {
    setConfig((prev) => {
      if (!prev) return prev;
      const aiProviders = (prev.aiProviders ?? []).map((p, i) =>
        i === index ? { ...p, ...patch } : p
      );
      return { ...prev, aiProviders };
    });
  }

  function removeAiProvider(index: number) {
    setConfig((prev) => {
      if (!prev) return prev;
      return { ...prev, aiProviders: (prev.aiProviders ?? []).filter((_, i) => i !== index) };
    });
  }

  function moveAiProvider(index: number, delta: number) {
    setConfig((prev) => {
      if (!prev) return prev;
      const list = [...(prev.aiProviders ?? [])];
      const target = index + delta;
      if (target < 0 || target >= list.length) return prev;
      const [item] = list.splice(index, 1);
      list.splice(target, 0, item);
      return { ...prev, aiProviders: list };
    });
  }

  function addAiModel(providerIndex: number) {
    setConfig((prev) => {
      if (!prev) return prev;
      const aiProviders = (prev.aiProviders ?? []).map((p, i) => {
        if (i !== providerIndex) return p;
        const models = p.models ?? [];
        return {
          ...p,
          models: [
            ...models,
            {
              id: `model-${Date.now().toString(36)}`,
              name: `Model ${models.length + 1}`,
              model: '',
              enabled: true,
            },
          ],
        };
      });
      return { ...prev, aiProviders };
    });
  }

  function updateAiModel(providerIndex: number, modelIndex: number, patch: Partial<AiModel>) {
    setConfig((prev) => {
      if (!prev) return prev;
      const aiProviders = (prev.aiProviders ?? []).map((p, i) => {
        if (i !== providerIndex) return p;
        return {
          ...p,
          models: (p.models ?? []).map((m, mi) =>
            mi === modelIndex ? { ...m, ...patch } : m
          ),
        };
      });
      return { ...prev, aiProviders };
    });
  }

  function removeAiModel(providerIndex: number, modelIndex: number) {
    setConfig((prev) => {
      if (!prev) return prev;
      const aiProviders = (prev.aiProviders ?? []).map((p, i) => {
        if (i !== providerIndex) return p;
        return { ...p, models: (p.models ?? []).filter((_, mi) => mi !== modelIndex) };
      });
      return { ...prev, aiProviders };
    });
  }

  function moveAiModel(providerIndex: number, modelIndex: number, delta: number) {
    setConfig((prev) => {
      if (!prev) return prev;
      const aiProviders = (prev.aiProviders ?? []).map((p, i) => {
        if (i !== providerIndex) return p;
        const models = [...(p.models ?? [])];
        const target = modelIndex + delta;
        if (target < 0 || target >= models.length) return p;
        const [item] = models.splice(modelIndex, 1);
        models.splice(target, 0, item);
        return { ...p, models };
      });
      return { ...prev, aiProviders };
    });
  }

  function updatePayment(provider: keyof PlatformConfig['payments'], patch: Partial<PaymentConfig>) {
    setConfig((prev) =>
      prev
        ? { ...prev, payments: { ...prev.payments, [provider]: { ...prev.payments[provider], ...patch } } }
        : prev
    );
  }

  function updatePackage(index: number, patch: Partial<TokenPackage>) {
    setConfig((prev) => {
      if (!prev) return prev;
      const packages = prev.packages.map((p, i) => (i === index ? { ...p, ...patch } : p));
      return { ...prev, packages };
    });
  }

  function addPackage() {
    setConfig((prev) => {
      if (!prev) return prev;
      const id = `pack-${Date.now().toString(36)}`;
      return {
        ...prev,
        packages: [
          ...prev.packages,
          { id, name: 'Gói mới', tokens: 100000, bonusTokens: 0, priceVnd: 20000 },
        ],
      };
    });
  }

  function removePackage(index: number) {
    setConfig((prev) => {
      if (!prev || prev.packages.length <= 1) return prev;
      return { ...prev, packages: prev.packages.filter((_, i) => i !== index) };
    });
  }

  async function saveConfig() {
    if (!config) return;
    setSaving(true);
    setError('');
    setMessage('');
    try {
      const res = await fetch('/api/admin/platform', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ config }),
      });
      const data = (await res.json()) as Partial<PlatformPayload> & { error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không lưu được cấu hình');
      applyPayload(data);
      setMessage('Đã lưu cấu hình QCut AI / token / thanh toán');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không lưu được cấu hình');
    } finally {
      setSaving(false);
    }
  }

  async function adjustTokens() {
    if (!adjustUser || !adjustDelta) {
      setError('Chọn người dùng và nhập số token cần cộng/trừ');
      return;
    }
    setError('');
    setMessage('');
    try {
      const res = await fetch('/api/admin/platform', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ action: 'adjustTokens', userId: adjustUser, delta: adjustDelta }),
      });
      const data = (await res.json()) as Partial<PlatformPayload> & { error?: string };
      if (!res.ok) throw new Error(data.error ?? 'Không điều chỉnh được token');
      applyPayload(data);
      setMessage('Đã điều chỉnh token người dùng');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Không điều chỉnh được token');
    }
  }

  if (loading) {
    return (
      <Layout style={{ minHeight: '100vh' }}>
        <Content style={{ padding: 32 }}>
          <Card loading />
        </Content>
      </Layout>
    );
  }

  if (!session?.authenticated) {
    return (
      <Layout style={{ minHeight: '100vh' }}>
        <Content style={{ display: 'flex', justifyContent: 'center', padding: 32 }}>
          <Card style={{ maxWidth: 480, width: '100%' }}>
            <Title level={4}>Cần đăng nhập quản trị</Title>
            <Text type="secondary">Đăng nhập tại trang /admin trước khi quản lý QCut AI.</Text>
            <div style={{ marginTop: 16 }}>
              <Button type="primary" href="/admin">
                Đến trang đăng nhập
              </Button>
            </div>
          </Card>
        </Content>
      </Layout>
    );
  }

  if (!config) {
    return (
      <Layout style={{ minHeight: '100vh' }}>
        <Content style={{ padding: 32 }}>
          <Alert type="error" message={error || 'Không có cấu hình'} />
        </Content>
      </Layout>
    );
  }

  const providerFields: Record<string, { key: keyof PaymentConfig; label: string; secret?: boolean }[]> = {
    sepay: [
      { key: 'bankId', label: 'Bank ID (VietQR, vd: 970436)' },
      { key: 'bankAccount', label: 'Số tài khoản' },
      { key: 'accountName', label: 'Tên chủ tài khoản' },
      { key: 'apiKey', label: 'API Key (dùng kiểm tra webhook)', secret: true },
      { key: 'webhookSecret', label: 'Webhook secret (tùy chọn)', secret: true },
    ],
    payos: [
      { key: 'clientId', label: 'Client ID' },
      { key: 'apiKey', label: 'API Key', secret: true },
      { key: 'checksumKey', label: 'Checksum Key', secret: true },
      { key: 'endpoint', label: 'API endpoint (mặc định PayOS v2)' },
      { key: 'returnUrl', label: 'Return URL (tùy chọn)' },
    ],
    gpmpay: [
      { key: 'merchantId', label: 'Merchant ID' },
      { key: 'apiKey', label: 'API Key', secret: true },
      { key: 'secretKey', label: 'Secret Key', secret: true },
      { key: 'endpoint', label: 'API endpoint tạo thanh toán' },
      { key: 'returnUrl', label: 'Return URL (tùy chọn)' },
    ],
    tinopay: [
      { key: 'merchantId', label: 'Merchant ID' },
      { key: 'apiKey', label: 'API Key', secret: true },
      { key: 'secretKey', label: 'Secret Key', secret: true },
      { key: 'endpoint', label: 'API endpoint tạo thanh toán' },
      { key: 'returnUrl', label: 'Return URL (tùy chọn)' },
    ],
  };

  return (
    <AdminShell
      active="platform"
      title="QCut AI · Token · Thanh toán"
      subtitle="Cấu hình giá token VND, proxy AI nền tảng, cổng thanh toán và người dùng."
      extra={
        <Button type="primary" icon={<SaveOutlined />} loading={saving} onClick={saveConfig}>
          Lưu cấu hình
        </Button>
      }
    >
      {error ? <Alert type="error" message={error} style={{ marginBottom: 16 }} /> : null}
      {message ? <Alert type="success" message={message} style={{ marginBottom: 16 }} /> : null}

      <Tabs
          items={[
            {
              key: 'pricing',
              label: 'Bảng giá & nạp tiền',
              children: (
                <VSpace>
                  <Alert
                    type="info"
                    showIcon
                    message="Cách tính giống các nền tảng AI lớn: giá niêm yết theo VND / 1.000.000 token (1M). Mỗi request trừ vào số dư VND = input_tokens / 1M × giá input + output_tokens / 1M × giá output."
                  />
                  <Card title="Giá token (VND / 1.000.000 token upstream)">
                    <Row gutter={16}>
                      <Col span={8}>
                        <Text>Giá đầu vào (VND / 1M token)</Text>
                        <InputNumber
                          style={{ width: '100%' }}
                          min={0}
                          step={1000}
                          addonAfter="đ"
                          value={config.pricing.inputVndPer1m}
                          onChange={(v) => updatePricing({ inputVndPer1m: Number(v ?? 0) })}
                        />
                      </Col>
                      <Col span={8}>
                        <Text>Giá đầu ra (VND / 1M token)</Text>
                        <InputNumber
                          style={{ width: '100%' }}
                          min={0}
                          step={1000}
                          addonAfter="đ"
                          value={config.pricing.outputVndPer1m}
                          onChange={(v) => updatePricing({ outputVndPer1m: Number(v ?? 0) })}
                        />
                      </Col>
                      <Col span={8}>
                        <Text>Số dư tặng khi đăng ký (VND)</Text>
                        <InputNumber
                          style={{ width: '100%' }}
                          min={0}
                          step={1000}
                          addonAfter="đ"
                          value={config.pricing.freeTokensOnSignup}
                          onChange={(v) => updatePricing({ freeTokensOnSignup: Number(v ?? 0) })}
                        />
                      </Col>
                    </Row>
                  </Card>
                  <Card
                    title="Gói nạp số dư (VND)"
                    extra={
                      <Button icon={<PlusOutlined />} onClick={addPackage}>
                        Thêm gói
                      </Button>
                    }
                  >
                    <VSpace>
                      <Alert
                        type="info"
                        showIcon
                        message="Gói nạp giống ví điện tử: khách trả VND, số dư VND được cộng = số tiền nạp + tiền tặng thêm. Số dư dùng để trả tiền token theo bảng giá /1M."
                      />
                      {config.packages.map((pkg, index) => (
                        <Card key={`${pkg.id}-${index}`} size="small">
                          <Row gutter={12} align="middle">
                            <Col span={4}>
                              <Text>Mã</Text>
                              <Input
                                value={pkg.id}
                                onChange={(e) => updatePackage(index, { id: e.target.value })}
                              />
                            </Col>
                            <Col span={5}>
                              <Text>Tên gói</Text>
                              <Input
                                value={pkg.name}
                                onChange={(e) => updatePackage(index, { name: e.target.value })}
                              />
                            </Col>
                            <Col span={4}>
                              <Text>Số dư cộng (VND)</Text>
                              <InputNumber
                                style={{ width: '100%' }}
                                min={0}
                                value={pkg.tokens}
                                onChange={(v) => updatePackage(index, { tokens: Number(v ?? 0) })}
                              />
                            </Col>
                            <Col span={4}>
                              <Text>Tặng thêm (VND)</Text>
                              <InputNumber
                                style={{ width: '100%' }}
                                min={0}
                                value={pkg.bonusTokens}
                                onChange={(v) => updatePackage(index, { bonusTokens: Number(v ?? 0) })}
                              />
                            </Col>
                            <Col span={4}>
                              <Text>Giá (VND)</Text>
                              <InputNumber
                                style={{ width: '100%' }}
                                min={0}
                                value={pkg.priceVnd}
                                onChange={(v) => updatePackage(index, { priceVnd: Number(v ?? 0) })}
                              />
                            </Col>
                            <Col span={3}>
                              <Button
                                danger
                                icon={<DeleteOutlined />}
                                disabled={config.packages.length <= 1}
                                onClick={() => removePackage(index)}
                              >
                                Xóa
                              </Button>
                            </Col>
                          </Row>
                        </Card>
                      ))}
                    </VSpace>
                  </Card>
                </VSpace>
              ),
            },
            {
              key: 'ai',
              label: 'AI nền tảng (proxy)',
              children: (
                <VSpace>
                  <Alert
                    type="info"
                    showIcon
                    message="Cấu hình nhiều nhà cung cấp / model (OpenAI-compatible) theo thứ tự ưu tiên từ trên xuống. Nếu provider đầu lỗi, hết quota, hết credit hoặc bị rate limit, server tự động chuyển sang provider kế tiếp và tạm cooldown provider lỗi."
                  />
                  <Card
                    title={`Nhà cung cấp / model AI (${(config.aiProviders ?? []).length})`}
                    extra={
                      <Button icon={<PlusOutlined />} onClick={addAiProvider}>
                        Thêm nhà cung cấp
                      </Button>
                    }
                  >
                    {(config.aiProviders ?? []).length === 0 ? (
                      <Alert
                        type="warning"
                        showIcon
                        message="Chưa có nhà cung cấp AI nào. Bấm Thêm nhà cung cấp để cấu hình."
                      />
                    ) : (
                      <VSpace>
                        {(config.aiProviders ?? []).map((provider, index) => (
                          <Card
                            key={`${provider.id}-${index}`}
                            size="small"
                            title={`#${index + 1} · ${provider.name || 'Chưa đặt tên'} (${(provider.models ?? []).length} model)`}
                            extra={
                              <Space>
                                <Text>Bật</Text>
                                <Switch
                                  checked={provider.enabled}
                                  onChange={(checked) =>
                                    updateAiProvider(index, { enabled: checked })
                                  }
                                />
                                <Button
                                  size="small"
                                  icon={<ArrowUpOutlined />}
                                  disabled={index === 0}
                                  onClick={() => moveAiProvider(index, -1)}
                                />
                                <Button
                                  size="small"
                                  icon={<ArrowDownOutlined />}
                                  disabled={index === (config.aiProviders ?? []).length - 1}
                                  onClick={() => moveAiProvider(index, 1)}
                                />
                                <Button
                                  size="small"
                                  danger
                                  icon={<DeleteOutlined />}
                                  onClick={() => removeAiProvider(index)}
                                />
                              </Space>
                            }
                          >
                            <Row gutter={12}>
                              <Col span={6}>
                                <Text>Tên nhà cung cấp</Text>
                                <Input
                                  value={provider.name}
                                  placeholder="DeepSeek / OpenAI / Claude..."
                                  onChange={(e) =>
                                    updateAiProvider(index, { name: e.target.value })
                                  }
                                />
                              </Col>
                              <Col span={9}>
                                <Text>Base URL (OpenAI-compatible, vd https://api.deepseek.com/v1)</Text>
                                <Input
                                  value={provider.baseUrl}
                                  placeholder="https://api.deepseek.com/v1"
                                  onChange={(e) =>
                                    updateAiProvider(index, { baseUrl: e.target.value })
                                  }
                                />
                              </Col>
                              <Col span={9}>
                                <Text>API Key dùng chung cho các model (mã hóa khi lưu)</Text>
                                <Input.Password
                                  value={provider.apiKey}
                                  placeholder="sk-..."
                                  onChange={(e) =>
                                    updateAiProvider(index, { apiKey: e.target.value })
                                  }
                                />
                              </Col>
                            </Row>
                            <div
                              style={{
                                display: 'flex',
                                justifyContent: 'space-between',
                                alignItems: 'center',
                                margin: '14px 0 8px',
                              }}
                            >
                              <Text strong>
                                Danh sách model của nhà cung cấp này (ưu tiên từ trên xuống)
                              </Text>
                              <Button
                                size="small"
                                icon={<PlusOutlined />}
                                onClick={() => addAiModel(index)}
                              >
                                Thêm model
                              </Button>
                            </div>
                            <VSpace>
                              {(provider.models ?? []).map((modelCfg, modelIndex) => (
                                <Card
                                  key={`${modelCfg.id}-${modelIndex}`}
                                  size="small"
                                  style={{ background: '#f8fafc' }}
                                >
                                  <Row gutter={10} align="middle">
                                    <Col span={6}>
                                      <Text>Tên model</Text>
                                      <Input
                                        value={modelCfg.name}
                                        placeholder="DeepSeek Chat"
                                        onChange={(e) =>
                                          updateAiModel(index, modelIndex, {
                                            name: e.target.value,
                                          })
                                        }
                                      />
                                    </Col>
                                    <Col span={8}>
                                      <Text>Model ID gửi lên API</Text>
                                      <Input
                                        value={modelCfg.model}
                                        placeholder="deepseek-chat"
                                        onChange={(e) =>
                                          updateAiModel(index, modelIndex, {
                                            model: e.target.value,
                                          })
                                        }
                                      />
                                    </Col>
                                    <Col span={4}>
                                      <Text>Bật</Text>
                                      <div>
                                        <Switch
                                          checked={modelCfg.enabled}
                                          onChange={(checked) =>
                                            updateAiModel(index, modelIndex, {
                                              enabled: checked,
                                            })
                                          }
                                        />
                                      </div>
                                    </Col>
                                    <Col span={6}>
                                      <Space>
                                        <Button
                                          size="small"
                                          icon={<ArrowUpOutlined />}
                                          disabled={modelIndex === 0}
                                          onClick={() => moveAiModel(index, modelIndex, -1)}
                                        />
                                        <Button
                                          size="small"
                                          icon={<ArrowDownOutlined />}
                                          disabled={
                                            modelIndex === (provider.models ?? []).length - 1
                                          }
                                          onClick={() => moveAiModel(index, modelIndex, 1)}
                                        />
                                        <Button
                                          size="small"
                                          danger
                                          icon={<DeleteOutlined />}
                                          onClick={() => removeAiModel(index, modelIndex)}
                                        />
                                      </Space>
                                    </Col>
                                  </Row>
                                </Card>
                              ))}
                            </VSpace>
                          </Card>
                        ))}
                      </VSpace>
                    )}
                  </Card>
                  <Alert
                    type="info"
                    showIcon
                    message="Mỗi nhà cung cấp có thể gán nhiều model. Server thử lần lượt model trong từng nhà cung cấp (theo thứ tự ưu tiên), nếu model lỗi/hết quota/rate limit sẽ tự chuyển model kế tiếp rồi mới sang nhà cung cấp tiếp theo; chỉ trừ chi phí khi thành công theo giá VND/1M ở tab Bảng giá."
                  />
                </VSpace>
              ),
            },
            {
              key: 'payments',
              label: 'Thanh toán',
              children: (
                <VSpace>
                  {PROVIDERS.map((provider) => {
                    const cfg = config.payments[provider.id];
                    return (
                      <Card
                        key={provider.id}
                        title={provider.label}
                        extra={
                          <Space>
                            <Text>Bật</Text>
                            <Switch
                              checked={cfg.enabled}
                              onChange={(checked) => updatePayment(provider.id, { enabled: checked })}
                            />
                          </Space>
                        }
                      >
                        <VSpace>
                          {providerFields[provider.id].map((field) => (
                            <div key={String(field.key)}>
                              <Text>{field.label}</Text>
                              {field.secret ? (
                                <Input.Password
                                  value={String(cfg[field.key] ?? '')}
                                  onChange={(e) =>
                                    updatePayment(provider.id, {
                                      [field.key]: e.target.value,
                                    } as Partial<PaymentConfig>)
                                  }
                                />
                              ) : (
                                <Input
                                  value={String(cfg[field.key] ?? '')}
                                  onChange={(e) =>
                                    updatePayment(provider.id, {
                                      [field.key]: e.target.value,
                                    } as Partial<PaymentConfig>)
                                  }
                                />
                              )}
                            </div>
                          ))}
                          <Text type="secondary">
                            Webhook URL: {typeof window !== 'undefined' ? window.location.origin : ''}
                            /api/payments/webhook/{provider.id}
                          </Text>
                        </VSpace>
                      </Card>
                    );
                  })}
                </VSpace>
              ),
            },
            {
              key: 'users',
              label: 'Người dùng & giao dịch',
              children: (
                <VSpace>
                  <Card title="Cộng / trừ số dư VND thủ công">
                    <Space wrap>
                      <Input
                        placeholder="User ID"
                        value={adjustUser}
                        onChange={(e) => setAdjustUser(e.target.value)}
                        style={{ width: 320 }}
                      />
                      <InputNumber
                        value={adjustDelta}
                        onChange={(v) => setAdjustDelta(Number(v ?? 0))}
                      />
                      <Button type="primary" onClick={adjustTokens}>
                        Điều chỉnh token
                      </Button>
                    </Space>
                  </Card>
                  <Card title={`Người dùng (${users.length})`}>
                    <Table<UserRow>
                      rowKey="id"
                      size="small"
                      pagination={{ pageSize: 10 }}
                      dataSource={users}
                      columns={[
                        { title: 'Email', dataIndex: 'email' },
                        { title: 'Tên', dataIndex: 'name' },
                        {
                          title: 'Số dư (VND)',
                          dataIndex: 'tokens',
                          render: (v: number) => `${Number(v).toLocaleString('vi-VN')}đ`,
                        },
                        {
                          title: 'Đã dùng %',
                          dataIndex: 'usagePercent',
                          render: (v: number) => `${Number(v).toFixed(1)}%`,
                        },
                        {
                          title: 'Token vào',
                          dataIndex: 'totalInputTokens',
                          render: (v: number) => Number(v).toLocaleString('vi-VN'),
                        },
                        {
                          title: 'Token ra',
                          dataIndex: 'totalOutputTokens',
                          render: (v: number) => Number(v).toLocaleString('vi-VN'),
                        },
                        {
                          title: 'Đã nạp (VND)',
                          dataIndex: 'tokensPurchased',
                          render: (v: number) => `${Number(v).toLocaleString('vi-VN')}đ`,
                        },
                      ]}
                    />
                  </Card>
                  <Card title={`Giao dịch (${transactions.length})`}>
                    <Table<TxRow>
                      rowKey="id"
                      size="small"
                      pagination={{ pageSize: 10 }}
                      dataSource={transactions}
                      columns={[
                        { title: 'Mã GD', dataIndex: 'id' },
                        { title: 'User', dataIndex: 'userId' },
                        { title: 'Provider', dataIndex: 'provider' },
                        {
                          title: 'Số tiền',
                          dataIndex: 'amountVnd',
                          render: (v: number) => `${Number(v).toLocaleString('vi-VN')}đ`,
                        },
                        {
                          title: 'Token',
                          dataIndex: 'tokens',
                          render: (v: number) => Number(v).toLocaleString('vi-VN'),
                        },
                        {
                          title: 'Trạng thái',
                          dataIndex: 'status',
                          render: (v: string) => (
                            <Tag color={v === 'paid' ? 'green' : v === 'pending' ? 'blue' : 'red'}>
                              {v}
                            </Tag>
                          ),
                        },
                        { title: 'Tạo lúc', dataIndex: 'createdAt' },
                      ]}
                    />
                  </Card>
                </VSpace>
              ),
            },
          ]}
        />
    </AdminShell>
  );
}
