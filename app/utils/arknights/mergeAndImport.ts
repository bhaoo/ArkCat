import type { AkGamedataBundle, AkPull, AkRawRecord } from '~/types/gacha';

export const LEGACY_MATCH_SECONDS = 3;

const SOURCE_RANK: Record<AkPull['source'], number> = {
  api: 2,
  import: 1,
  legacy: 0,
};

export function akKey(raw: Pick<AkRawRecord, 'poolId' | 'charId' | 'gachaTs' | 'pos'>): string {
  return `${raw.poolId}:${raw.charId}:${raw.gachaTs}:${raw.pos}`;
}

export function rawToAkPull(raw: AkRawRecord, category?: string): AkPull {
  const gachaTs = Number(raw.gachaTs);
  return {
    key: akKey(raw),
    poolId: raw.poolId,
    poolName: raw.poolName,
    category,
    charId: raw.charId,
    charName: raw.charName,
    rarity: Number(raw.rarity),
    isNew: Boolean(raw.isNew),
    gachaTs,
    tsSec: Math.floor(gachaTs / 1000),
    pos: Number(raw.pos ?? 0),
    source: 'api',
  };
}

function fieldScore(p: AkPull): number {
  let n = 0;
  if (p.poolId) n++;
  if (p.charId) n++;
  if (p.category) n++;
  if (p.poolName) n++;
  return n;
}

export function pickBetterPull(a: AkPull, b: AkPull): AkPull {
  const ra = SOURCE_RANK[a.source] ?? 0;
  const rb = SOURCE_RANK[b.source] ?? 0;
  if (ra !== rb) return rb > ra ? b : a;
  return fieldScore(b) > fieldScore(a) ? b : a;
}

function batchSignature(pulls: Pick<AkPull, 'charName' | 'rarity'>[]): string {
  return pulls
    .map((p) => `${p.charName}/${p.rarity}`)
    .sort()
    .join('|');
}

function groupBySecond(pulls: AkPull[]): Map<number, AkPull[]> {
  const map = new Map<number, AkPull[]>();
  for (const p of pulls) {
    const list = map.get(p.tsSec);
    if (list) list.push(p);
    else map.set(p.tsSec, [p]);
  }
  return map;
}

function isCoveredByModern(
  second: number,
  legacyBatch: AkPull[],
  modernBySecond: Map<number, AkPull[]>,
): boolean {
  if (modernBySecond.has(second)) return true;
  if (legacyBatch.length < 2) return false;
  const sig = batchSignature(legacyBatch);
  for (let d = 1; d <= LEGACY_MATCH_SECONDS; d++) {
    for (const s of [second - d, second + d]) {
      const batch = modernBySecond.get(s);
      if (batch && batch.length === legacyBatch.length && batchSignature(batch) === sig) {
        return true;
      }
    }
  }
  return false;
}

export function mergeAkPulls(
  existingMap: Record<string, AkPull>,
  incoming: AkPull[],
): { merged: Record<string, AkPull>; added: number; replacedLegacy: number } {
  const merged: Record<string, AkPull> = { ...existingMap };
  let added = 0;
  let replacedLegacy = 0;

  const incomingModern = incoming.filter((p) => p.source !== 'legacy');
  const incomingLegacy = incoming.filter((p) => p.source === 'legacy');

  // 1. 新接口/导入数据写入，同时清理同一寻访的旧版占位记录
  if (incomingModern.length > 0) {
    const modernBySecond = groupBySecond(incomingModern);
    const legacyEntries = Object.values(merged).filter((p) => p.source === 'legacy');
    const legacyBySecond = groupBySecond(legacyEntries);
    for (const [sec, batch] of legacyBySecond) {
      if (isCoveredByModern(sec, batch, modernBySecond)) {
        for (const old of batch) {
          delete merged[old.key];
          replacedLegacy++;
        }
      }
    }

    for (const p of incomingModern) {
      const prev = merged[p.key];
      if (!prev) {
        merged[p.key] = p;
        added++;
      } else {
        const better = pickBetterPull(prev, p);
        if (better !== prev) merged[p.key] = better;
      }
    }
  }

  // 2. 旧版数据写入，若已被现有非 legacy 记录覆盖则跳过
  if (incomingLegacy.length > 0) {
    const existingModern = Object.values(merged).filter((p) => p.source !== 'legacy');
    const modernBySecond = groupBySecond(existingModern);
    const legacyBySecond = groupBySecond(incomingLegacy);

    for (const [sec, batch] of legacyBySecond) {
      if (isCoveredByModern(sec, batch, modernBySecond)) continue;
      for (const p of batch) {
        const prev = merged[p.key];
        if (!prev) {
          merged[p.key] = p;
          added++;
        } else {
          const better = pickBetterPull(prev, p);
          if (better !== prev) merged[p.key] = better;
        }
      }
    }
  }

  return { merged, added, replacedLegacy };
}

function buildNameToCharId(gamedata: AkGamedataBundle | null): Map<string, string> {
  const map = new Map<string, string>();
  if (!gamedata?.chars) return map;
  for (const [id, c] of Object.entries(gamedata.chars)) {
    if (!map.has(c.name)) map.set(c.name, id);
  }
  return map;
}

function resolvePoolIdByNameAndTs(
  poolName: string,
  tsSec: number,
  gamedata: AkGamedataBundle | null,
): string | null {
  if (!gamedata?.pools) return null;
  const targetName = poolName.trim();
  let nameOnlyMatch: string | null = null;
  let nameMatchCount = 0;

  for (const [id, p] of Object.entries(gamedata.pools)) {
    if (p.poolName.trim() !== targetName) continue;
    nameMatchCount++;
    nameOnlyMatch = id;
    if (p.openTime > 0 && p.endTime > 0 && tsSec >= p.openTime && tsSec <= p.endTime) {
      return id;
    }
  }
  return nameMatchCount === 1 ? nameOnlyMatch : null;
}

export interface ParsedImportAccount {
  uid?: string;
  nickName?: string;
  pulls: AkPull[];
}

export interface ParsedImportResult {
  format: 'arkcat' | 'arkrecord-v2' | 'classic-toolbox';
  accounts: ParsedImportAccount[];
}

/**
 * 解析导入 JSON，兼容三种格式：
 * 1. classic-toolbox（如 39657655.json）：{ "1698825766": { "p": "宿愿", "c": [["古米", 3, 0], ...] } }
 * 2. arkrecord-v2：{ info: ..., arknights: [{ uid, nickName, list: [...] }] }
 * 3. arkcat：{ records: { [key]: AkPull } } 或 { list: AkPull[] }
 */
export function parseImportJson(
  rawText: string,
  gamedata: AkGamedataBundle | null,
): ParsedImportResult {
  const parsed = JSON.parse(rawText);
  if (!parsed || typeof parsed !== 'object') {
    throw new Error('JSON 格式无效');
  }

  const nameToCharId = buildNameToCharId(gamedata);

  // 格式 2：ArkRecord v2.0
  if (Array.isArray(parsed.arknights)) {
    const accounts: ParsedImportAccount[] = parsed.arknights.map((acc: any) => {
      const list = Array.isArray(acc.list) ? acc.list : [];
      const pulls: AkPull[] = list.map((r: any, idx: number) => {
        const gachaTs = Number(r.gachaTs);
        const tsSec = Math.floor(gachaTs / 1000);
        const poolId = r.poolId ?? resolvePoolIdByNameAndTs(String(r.poolName || ''), tsSec, gamedata);
        const charId = r.charId ?? nameToCharId.get(String(r.charName || '')) ?? null;
        const pos = Number(r.pos ?? idx);
        const source: AkPull['source'] = r.source === 'legacy' ? 'legacy' : 'import';
        const key =
          poolId && charId
            ? `${poolId}:${charId}:${gachaTs}:${pos}`
            : `import:${tsSec}:${idx}:${r.charName}`;
        return {
          key,
          poolId,
          poolName: String(r.poolName || ''),
          category: r.category,
          charId,
          charName: String(r.charName || ''),
          rarity: Number(r.rarity ?? 0),
          isNew: Boolean(r.isNew),
          gachaTs,
          tsSec,
          pos,
          source,
        };
      });
      return {
        uid: acc.uid ? String(acc.uid) : undefined,
        nickName: acc.nickName ? String(acc.nickName) : undefined,
        pulls,
      };
    });
    return { format: 'arkrecord-v2', accounts };
  }

  // 格式 3：ArkCat 原生 { records: { ... } } 或 { list: [...] }
  if (parsed.records && typeof parsed.records === 'object' && !Array.isArray(parsed.records)) {
    const pulls = Object.values(parsed.records) as AkPull[];
    return { format: 'arkcat', accounts: [{ pulls }] };
  }
  if (Array.isArray(parsed.list)) {
    return { format: 'arkcat', accounts: [{ pulls: parsed.list as AkPull[] }] };
  }

  // 格式 1：经典工具箱格式 { [tsSec]: { p, c: [[name, rarity, isNew], ...] } }
  const entries = Object.entries(parsed);
  const looksClassic =
    entries.length > 0 &&
    entries.some(([k, v]) => /^\d{9,11}$/.test(k) && v && typeof v === 'object' && Array.isArray((v as any).c));

  if (!looksClassic) {
    throw new Error('未能识别的抽卡记录 JSON 格式');
  }

  const pulls: AkPull[] = [];
  for (const [tsKey, val] of entries) {
    if (!/^\d{9,11}$/.test(tsKey)) continue;
    const item = val as { p?: unknown; c?: unknown };
    if (!Array.isArray(item?.c)) continue;
    const tsSec = Number(tsKey);
    const gachaTs = tsSec * 1000;
    const poolName = String(item.p || '未知卡池').trim();
    const poolId = resolvePoolIdByNameAndTs(poolName, tsSec, gamedata);

    item.c.forEach((tuple: unknown, idx: number) => {
      if (!Array.isArray(tuple) || tuple.length < 2) return;
      const charName = String(tuple[0] || '');
      const rarity = Number(tuple[1] ?? 0);
      const isNew = Boolean(tuple[2]);
      const charId = nameToCharId.get(charName) ?? null;
      pulls.push({
        key: `legacy:${tsSec}:${idx}`,
        poolId,
        poolName,
        charId,
        charName,
        rarity,
        isNew,
        gachaTs,
        tsSec,
        pos: idx,
        source: 'legacy',
      });
    });
  }

  return { format: 'classic-toolbox', accounts: [{ pulls }] };
}
