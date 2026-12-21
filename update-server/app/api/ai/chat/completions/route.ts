import { NextResponse } from 'next/server';
import {
  computeTokenCost,
  findUserById,
  publicUser,
  readPlatform,
  requestUserId,
  updatePlatform,
  type PlatformUser,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';
export const maxDuration = 300;

function estimateTokens(text: string): number {
  if (!text) return 0;
  return Math.max(1, Math.ceil(text.length / 4));
}

function messagesText(messages: unknown): string {
  if (!Array.isArray(messages)) return '';
  let out = '';
  for (const item of messages) {
    if (!item || typeof item !== 'object') continue;
    const m = item as Record<string, unknown>;
    const content = m.content;
    if (typeof content === 'string') out += content + '\n';
    else if (Array.isArray(content)) {
      for (const part of content) {
        if (part && typeof part === 'object') {
          const p = part as Record<string, unknown>;
          if (typeof p.text === 'string') out += p.text + '\n';
        }
      }
    }
  }
  return out;
}

function upstreamUrl(baseUrl: string): string {
  const base = baseUrl.trim().replace(/\/+$/, '');
  if (base.endsWith('/chat/completions')) return base;
  return `${base}/chat/completions`;
}

export async function POST(request: Request) {
  const userId = requestUserId(request);
  if (!userId) {
    return NextResponse.json({ error: 'Cần đăng nhập QCut AI để dùng model nền tảng' }, { status: 401 });
  }
  let body: Record<string, unknown>;
  try {
    body = (await request.json()) as Record<string, unknown>;
  } catch {
    return NextResponse.json({ error: 'Dữ liệu không hợp lệ' }, { status: 400 });
  }
  const data = await readPlatform();
  const user = findUserById(data, userId);
  if (!user) {
    return NextResponse.json({ error: 'Tài khoản không tồn tại' }, { status: 404 });
  }
  if (user.tokens <= 0) {
    return NextResponse.json(
      { error: 'Hết token QCut AI. Hãy nạp thêm token trong ứng dụng.' },
      { status: 402 }
    );
  }
  const ai = data.config.ai;
  if (!ai.baseUrl.trim() || !ai.model.trim()) {
    return NextResponse.json(
      { error: 'Máy chủ chưa cấu hình model AI nền tảng (baseUrl/model).' },
      { status: 503 }
    );
  }
  const messages = body.messages;
  if (!Array.isArray(messages) || messages.length === 0) {
    return NextResponse.json({ error: 'Thiếu messages' }, { status: 400 });
  }
  const forward: Record<string, unknown> = { messages };
  const model = ai.model.trim() || String(body.model ?? '').trim();
  if (model) forward.model = model;
  for (const key of [
    'temperature',
    'max_tokens',
    'max_completion_tokens',
    'response_format',
    'reasoning_effort',
    'reasoning',
    'top_p',
  ]) {
    if (body[key] !== undefined) forward[key] = body[key];
  }
  forward.stream = false;
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (ai.apiKey.trim()) headers.Authorization = `Bearer ${ai.apiKey.trim()}`;
  let upstream: Response;
  try {
    upstream = await fetch(upstreamUrl(ai.baseUrl), {
      method: 'POST',
      headers,
      body: JSON.stringify(forward),
    });
  } catch (error) {
    const message = error instanceof Error ? error.message : 'Không kết nối được upstream AI';
    return NextResponse.json({ error: `Upstream AI: ${message}` }, { status: 502 });
  }
  const text = await upstream.text();
  if (!upstream.ok) {
    return new NextResponse(text, {
      status: upstream.status,
      headers: { 'Content-Type': upstream.headers.get('content-type') ?? 'application/json' },
    });
  }
  let json: Record<string, unknown>;
  try {
    json = JSON.parse(text) as Record<string, unknown>;
  } catch {
    return NextResponse.json({ error: 'Upstream AI trả về không phải JSON' }, { status: 502 });
  }
  const usageRaw = (json.usage ?? {}) as Record<string, unknown>;
  const choice = Array.isArray(json.choices) ? (json.choices[0] as Record<string, unknown> | undefined) : undefined;
  const message = choice && typeof choice === 'object'
    ? (choice.message as Record<string, unknown> | undefined)
    : undefined;
  const content = typeof message?.content === 'string' ? message.content : '';
  let inputTokens = Number(usageRaw.prompt_tokens ?? usageRaw.input_tokens ?? 0);
  let outputTokens = Number(usageRaw.completion_tokens ?? usageRaw.output_tokens ?? 0);
  if (!Number.isFinite(inputTokens) || inputTokens <= 0) {
    inputTokens = estimateTokens(messagesText(messages));
  }
  if (!Number.isFinite(outputTokens) || outputTokens <= 0) {
    outputTokens = estimateTokens(content);
  }
  let updatedUser: PlatformUser | null = null;
  let charged = 0;
  try {
    const updated = await updatePlatform((store) => {
      const u = findUserById(store, userId);
      if (!u) throw new Error('Tài khoản không tồn tại');
      charged = computeTokenCost(store.config.pricing, inputTokens, outputTokens);
      u.tokens = Math.max(0, Math.round((u.tokens - charged) * 10000) / 10000);
      u.totalInputTokens += inputTokens;
      u.totalOutputTokens += outputTokens;
      u.tokensSpent = Math.round((u.tokensSpent + charged) * 10000) / 10000;
      return { ...u };
    });
    updatedUser = updated;
  } catch (error) {
    const msg = error instanceof Error ? error.message : 'Không trừ được token';
    return NextResponse.json({ error: msg }, { status: 500 });
  }
  const response: Record<string, unknown> = { ...json };
  if (updatedUser) {
    response.qcutUsage = {
      inputTokens,
      outputTokens,
      chargedVnd: charged,
      chargedTokens: charged,
      user: publicUser(updatedUser),
    };
  }
  return NextResponse.json(response);
}
