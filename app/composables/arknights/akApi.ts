import { fetch } from '@tauri-apps/plugin-http';
import type { AkBindingRole, AkRawRecord, AkSession } from '~/types/gacha';

const HG_APP_CODE = 'be36d44aa36bfb5b';
const USER_AGENT = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.6422.112 Safari/537.36';

export interface AkCategory {
  id: string;
  name: string;
}

export interface AkHistoryPage {
  list: AkRawRecord[];
  hasMore: boolean;
}

function parseJsonSafe(res: Response): Promise<any> {
  return res.json().catch(() => ({}));
}

export async function grantOAuthToken(accountToken: string): Promise<string> {
  const res = await fetch('https://as.hypergryph.com/user/oauth2/v2/grant', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'User-Agent': USER_AGENT,
    },
    body: JSON.stringify({
      token: accountToken.trim(),
      appCode: HG_APP_CODE,
      type: 1,
    }),
  });
  const json = await parseJsonSafe(res);
  if (!res.ok || json.status !== 0 || !json.data?.token) {
    throw new Error(json.msg || `获取 OAuth Token 失败 (HTTP ${res.status})`);
  }
  return String(json.data.token);
}

export async function fetchBindingList(oauthToken: string): Promise<AkBindingRole[]> {
  const url = new URL('https://binding-api-account-prod.hypergryph.com/account/binding/v1/binding_list');
  url.searchParams.set('token', oauthToken);
  url.searchParams.set('appCode', 'arknights');

  const res = await fetch(url.toString(), {
    method: 'GET',
    headers: { 'User-Agent': USER_AGENT },
  });
  const json = await parseJsonSafe(res);
  if (!res.ok || json.status !== 0 || !Array.isArray(json.data?.list)) {
    throw new Error(json.msg || `获取绑定角色列表失败 (HTTP ${res.status})`);
  }

  const roles: AkBindingRole[] = [];
  for (const app of json.data.list) {
    if (app?.appCode !== 'arknights' || !Array.isArray(app.bindingList)) continue;
    for (const b of app.bindingList) {
      if (b.isDeleted) continue;
      roles.push({
        uid: String(b.uid || ''),
        nickName: String(b.nickName || b.nickname || b.uid || ''),
        channelName: String(b.channelName || (b.isOfficial ? '官服' : 'B服')),
        channelMasterId: Number(b.channelMasterId ?? (b.isOfficial ? 1 : 2)),
        isOfficial: Boolean(b.isOfficial),
        isDefault: Boolean(b.isDefault),
        isDeleted: Boolean(b.isDeleted),
        isBanned: Boolean(b.isBanned),
      });
    }
  }
  return roles;
}

export async function fetchU8Token(oauthToken: string, uid: string): Promise<string> {
  const res = await fetch('https://binding-api-account-prod.hypergryph.com/account/binding/v1/u8_token_by_uid', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'User-Agent': USER_AGENT,
    },
    body: JSON.stringify({ token: oauthToken, uid }),
  });
  const json = await parseJsonSafe(res);
  if (!res.ok || json.status !== 0 || !json.data?.token) {
    throw new Error(json.msg || `获取角色 U8 Token 失败 (HTTP ${res.status})`);
  }
  return String(json.data.token);
}

function extractAkCookie(headers: Headers): string {
  const rawSetCookie = headers.get('set-cookie') || '';
  const match = rawSetCookie.match(/ak-user-center=([^;\s]+)/);
  if (match?.[1]) return match[1];
  const anyGetSetCookie = (headers as unknown as { getSetCookie?: () => string[] }).getSetCookie?.();
  if (Array.isArray(anyGetSetCookie)) {
    for (const line of anyGetSetCookie) {
      const m = line.match(/ak-user-center=([^;\s]+)/);
      if (m?.[1]) return m[1];
    }
  }
  return '';
}

export async function roleLogin(uid: string, u8Token: string): Promise<AkSession> {
  const res = await fetch('https://ak.hypergryph.com/user/api/role/login', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'User-Agent': USER_AGENT,
      Referer: 'https://ak.hypergryph.com/user/headhunting',
    },
    body: JSON.stringify({
      token: u8Token,
      source_from: '',
      share_type: '',
      share_by: '',
    }),
  });
  const json = await parseJsonSafe(res);
  if (!res.ok || json.code !== 0) {
    throw new Error(json.msg || json.reason || `角色登录失败 (HTTP ${res.status})`);
  }
  const akCookie = extractAkCookie(res.headers);
  if (!akCookie) {
    throw new Error('角色登录未返回 ak-user-center Cookie，请重试或重新登录');
  }
  return { uid, roleToken: u8Token, akCookie };
}

function akHeaders(session: AkSession): Record<string, string> {
  return {
    'User-Agent': USER_AGENT,
    'x-role-token': session.roleToken,
    Cookie: `ak-user-center=${session.akCookie}`,
    Referer: 'https://ak.hypergryph.com/user/headhunting',
  };
}

export async function fetchAkCategories(session: AkSession): Promise<AkCategory[]> {
  const url = new URL('https://ak.hypergryph.com/user/api/inquiry/gacha/cate');
  url.searchParams.set('uid', session.uid);

  const res = await fetch(url.toString(), {
    method: 'GET',
    headers: akHeaders(session),
  });
  const json = await parseJsonSafe(res);
  if (!res.ok || json.code !== 0 || !Array.isArray(json.data)) {
    throw new Error(json.msg || json.reason || `读取寻访类别失败 (HTTP ${res.status})`);
  }
  return json.data.map((c: any) => ({
    id: String(c.id),
    name: String(c.name || c.id).replace(/\s+/g, ' ').trim(),
  }));
}

export async function fetchAkHistoryPage(
  session: AkSession,
  category: string,
  cursor?: { pos: number; gachaTs: string },
  size = 50,
): Promise<AkHistoryPage> {
  const url = new URL('https://ak.hypergryph.com/user/api/inquiry/gacha/history');
  url.searchParams.set('uid', session.uid);
  url.searchParams.set('category', category);
  url.searchParams.set('size', String(size));
  if (cursor) {
    url.searchParams.set('pos', String(cursor.pos));
    url.searchParams.set('gachaTs', cursor.gachaTs);
  }

  const res = await fetch(url.toString(), {
    method: 'GET',
    headers: akHeaders(session),
  });
  const json = await parseJsonSafe(res);
  if (!res.ok || json.code !== 0 || !json.data) {
    throw new Error(json.msg || json.reason || `读取寻访记录失败 (HTTP ${res.status})`);
  }
  return {
    list: Array.isArray(json.data.list) ? json.data.list : [],
    hasMore: Boolean(json.data.hasMore),
  };
}
