import { NextResponse } from 'next/server';
import {
  computeTokenCost,
  findUserById,
  publicUser,
  readPlatform,
  requestUserId,
  updatePlatform,
  type AiModelConfig,
  type AiProviderConfig,
  type PlatformUser,
} from '@/lib/platform';

export const runtime = 'nodejs';
export const dynamic = 'force-dynamic';
export const maxDuration = 300;

// In-memory cooldown per provider/model so a provider that just failed (quota,
// rate limit, bad key, outage) is skipped in favour of the next configured one.
const cooldowns = new Map<string, number>();

function candidateKey(provider: AiProviderConfig, model: AiModelConfig): string {
  return `${provider.id}|${provider.baseUrl}|${model.id}|${model.model}`;
}

interface Candidate {
  provider: AiProviderConfig;
  modelCfg: AiModelConfig;
  key: string;
}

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

function cooldownMs(status: number, text: string): number {
  const low = text.toLowerCase();
  const quota =
    status === 401 ||
    status === 402 ||
    status === 403 ||
    status === 429 ||
    low.includes('quota') ||
    low.includes('insufficient') ||
    low.includes('credit') ||
    low.includes('rate limit') ||
    low.includes('billing') ||
    low.includes('exceeded');
  return quota ? 10 * 60 * 1000 : 60 * 1000;
}

export async function POST(request: Request) {
  const userId = requestUserId(request);
  if (!userId) {
    return NextResponse.json(
      { error: 'Cần đăng nhập QCut AI để dùng model nền tảng' },
      { status: 401 }
    );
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
      { error: 'Hết số dư QCut AI. Hãy nạp thêm tiền trong ứng dụng.' },
      { status: 402 }
    );
  }
  const messages = body.messages;
  if (!Array.isArray(messages) || messages.length === 0) {
    return NextResponse.json({ error: 'Thiếu messages' }, { status: 400 });
  }
  const requestStarted = Date.now();
  const estimatedInput = estimateTokens(messagesText(messages));
  console.log(
    `[QCut AI] → Yêu cầu mới từ ${user.email} · ${messages.length} message · ~${estimatedInput} token vào · số dư ${Math.round(user.tokens)}đ`
  );
  const candidates: Candidate[] = [];
  for (const provider of data.config.aiProviders) {
    if (!provider.enabled || !provider.baseUrl.trim()) continue;
    for (const modelCfg of provider.models ?? []) {
      if (!modelCfg.enabled || !modelCfg.model.trim()) continue;
      candidates.push({
        provider,
        modelCfg,
        key: candidateKey(provider, modelCfg),
      });
    }
  }
  if (candidates.length === 0) {
    console.error('[QCut AI] No enabled AI provider/model configured');
    return NextResponse.json(
      { error: 'Dịch vụ AI nền tảng tạm thời không khả dụng. Vui lòng thử lại sau ít phút.' },
      { status: 503 }
    );
  }
  const now = Date.now();
  const ready = candidates.filter((c) => (cooldowns.get(c.key) ?? 0) <= now);
  const order = ready.length > 0 ? ready : candidates;
  if (candidates.length > order.length) {
    console.log(
      `[QCut AI] Bỏ qua ${candidates.length - order.length} provider/model đang tạm nghỉ (cooldown)`
    );
  }
  console.log(
    `[QCut AI] Bắt đầu thử ${order.length} provider/model: ${order
      .map((c) => `${c.provider.name}/${c.modelCfg.name || c.modelCfg.model}`)
      .join(' → ')}`
  );

  const failures: string[] = [];
  let lastStatus = 502;
  for (let index = 0; index < order.length; index += 1) {
    const candidate = order[index];
    const { provider, modelCfg, key } = candidate;
    const label = `${provider.name}/${modelCfg.name || modelCfg.model}`;
    const forward: Record<string, unknown> = { messages };
    const model = modelCfg.model.trim() || String(body.model ?? '').trim();
    if (model) forward.model = model;
    for (const field of [
      'temperature',
      'max_tokens',
      'max_completion_tokens',
      'response_format',
      'reasoning_effort',
      'reasoning',
      'top_p',
    ]) {
      if (body[field] !== undefined) forward[field] = body[field];
    }
    forward.stream = false;
    // OpenRouter uses { reasoning: { effort } } while most OpenAI-compatible
    // providers use reasoning_effort; normalise when the upstream is OpenRouter.
    if (
      provider.baseUrl.toLowerCase().includes('openrouter.ai') &&
      forward.reasoning_effort !== undefined &&
      forward.reasoning === undefined
    ) {
      forward.reasoning = { effort: forward.reasoning_effort };
      delete forward.reasoning_effort;
    }
    const headers: Record<string, string> = { 'Content-Type': 'application/json' };
    if (provider.apiKey.trim()) headers.Authorization = `Bearer ${provider.apiKey.trim()}`;
    const attemptStarted = Date.now();
    console.log(
      `[QCut AI] ▶ [${index + 1}/${order.length}] Gửi tới ${label} (model ${model}) · ~${estimatedInput} token vào · đang chờ AI xử lý...`
    );
    const heartbeat = setInterval(() => {
      const secs = Math.floor((Date.now() - attemptStarted) / 1000);
      console.log(`[QCut AI] … ${label} vẫn đang xử lý (${secs}s)`);
    }, 10_000);
    let upstream: Response;
    let text = '';
    try {
      try {
        upstream = await fetch(upstreamUrl(provider.baseUrl), {
          method: 'POST',
          headers,
          body: JSON.stringify(forward),
        });
      } catch (error) {
        const message = error instanceof Error ? error.message : 'network error';
        const elapsed = ((Date.now() - attemptStarted) / 1000).toFixed(1);
        cooldowns.set(key, Date.now() + 60_000);
        console.warn(`[QCut AI] ✖ ${label} lỗi kết nối sau ${elapsed}s: ${message}`);
        failures.push(`${label}: ${message}`);
        continue;
      }
      text = await upstream.text();
    } finally {
      clearInterval(heartbeat);
    }
    const elapsed = ((Date.now() - attemptStarted) / 1000).toFixed(1);
    if (!upstream.ok) {
      cooldowns.set(key, Date.now() + cooldownMs(upstream.status, text));
      lastStatus = upstream.status;
      const short = text.replace(/\s+/g, ' ').slice(0, 180);
      console.warn(
        `[QCut AI] ✖ ${label} trả về HTTP ${upstream.status} sau ${elapsed}s: ${short}`
      );
      failures.push(`${label} (HTTP ${upstream.status}): ${short}`);
      continue;
    }
    console.log(`[QCut AI] ↳ ${label} phản hồi HTTP ${upstream.status} sau ${elapsed}s · đang đọc kết quả...`);
    let json: Record<string, unknown>;
    try {
      json = JSON.parse(text) as Record<string, unknown>;
    } catch {
      cooldowns.set(key, Date.now() + 60_000);
      console.warn(`[QCut AI] ✖ ${label} trả về dữ liệu không phải JSON (${text.length} ký tự)`);
      failures.push(`${label}: phản hồi không phải JSON`);
      continue;
    }
    if (!Array.isArray(json.choices) || json.choices.length === 0) {
      const err = json.error
        ? JSON.stringify(json.error).slice(0, 180)
        : 'không có choices';
      cooldowns.set(key, Date.now() + 120_000);
      console.warn(`[QCut AI] ✖ ${label} không có choices: ${err}`);
      failures.push(`${label}: ${err}`);
      continue;
    }
    // Success: charge the user based on actual (or estimated) input/output tokens.
    cooldowns.delete(key);
    const usageRaw = (json.usage ?? {}) as Record<string, unknown>;
    const choice = json.choices[0] as Record<string, unknown> | undefined;
    const message =
      choice && typeof choice === 'object'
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
      const msg = error instanceof Error ? error.message : 'Không trừ được số dư';
      return NextResponse.json({ error: msg }, { status: 500 });
    }
    const response: Record<string, unknown> = { ...json };
    response.qcutProvider = {
      id: provider.id,
      name: provider.name,
      modelId: modelCfg.id,
      modelName: modelCfg.name || modelCfg.model,
      model,
      fallbackCount: order.indexOf(candidate),
    };
    if (updatedUser) {
      response.qcutUsage = {
        inputTokens,
        outputTokens,
        chargedVnd: charged,
        chargedTokens: charged,
        user: publicUser(updatedUser),
      };
    }
    const totalElapsed = ((Date.now() - requestStarted) / 1000).toFixed(1);
    console.log(
      `[QCut AI] ✔ Hoàn tất sau ${totalElapsed}s · ${label} · token vào ${inputTokens}, ra ${outputTokens} · trừ ${charged.toFixed(1)}đ · còn ${Math.round(
        updatedUser?.tokens ?? user.tokens
      )}đ · fallback ${index} lần`
    );
    return NextResponse.json(response);
  }
  // Detailed provider errors are kept only in server logs (Vercel); clients
  // receive a short generic message so raw upstream details never leak to users.
  const totalElapsed = ((Date.now() - requestStarted) / 1000).toFixed(1);
  console.error(
    `[QCut AI] All providers failed (last HTTP ${lastStatus}) sau ${totalElapsed}s: ${failures.join(' | ')}`
  );
  return NextResponse.json(
    {
      error: 'Dịch vụ AI nền tảng tạm thời không khả dụng. Vui lòng thử lại sau ít phút.',
    },
    { status: 502 }
  );
}
