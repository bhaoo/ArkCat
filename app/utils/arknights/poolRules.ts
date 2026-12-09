import type {
  AkGamedataBundle,
  AkPull,
  FamilyPityState,
  PullEvent,
  SixStarHit,
} from '~/types/gacha';

const STANDARD_RULES = new Set(['NORMAL', 'SINGLE', 'DOUBLE', 'SPECIAL', 'GACHAWITHSPECIFIED6']);
const KERNEL_RULES = new Set(['CLASSIC', 'CLASSIC_DOUBLE', 'FESCLASSIC']);

export type PoolCategoryKey = 'limited' | 'standard' | 'kernel' | 'linkage' | 'other';

export interface PoolCategoryInfo {
  key: PoolCategoryKey;
  label: string;
  shared: boolean;
}

export const POOL_CATEGORY_ORDER: readonly PoolCategoryKey[] = [
  'limited',
  'standard',
  'kernel',
  'linkage',
  'other',
] as const;

export const POOL_CATEGORY_META: Record<PoolCategoryKey, PoolCategoryInfo> = {
  limited: { key: 'limited', label: '限定寻访', shared: false },
  standard: { key: 'standard', label: '标准寻访', shared: true },
  kernel: { key: 'kernel', label: '中坚寻访', shared: true },
  linkage: { key: 'linkage', label: '联动寻访', shared: false },
  other: { key: 'other', label: '其他寻访', shared: false },
};

export function classifyPoolCategory(item: {
  family: string;
  ruleType: string;
}): PoolCategoryInfo {
  if (item.family === 'standard') return POOL_CATEGORY_META.standard;
  if (item.family === 'kernel') return POOL_CATEGORY_META.kernel;
  if (item.ruleType === 'LIMITED') return POOL_CATEGORY_META.limited;
  if (item.ruleType === 'LINKAGE') return POOL_CATEGORY_META.linkage;
  return POOL_CATEGORY_META.other;
}

export function inferRuleType(poolId: string): string {
  if (poolId.startsWith('BOOT')) return 'BOOT';
  if (poolId.startsWith('CLASSIC_ATTAIN')) return 'CLASSIC_ATTAIN';
  if (poolId.startsWith('CLASSIC_DOUBLE')) return 'CLASSIC_DOUBLE';
  if (poolId.startsWith('RETURN')) return 'BACKFLOW';
  const prefix = poolId.split('_')[0] ?? '';
  return prefix === 'NORM' ? 'NORMAL' : prefix;
}

export function akRuleType(
  poolId: string | null,
  poolName: string,
  gamedata: AkGamedataBundle | null,
): string {
  if (poolId) {
    const known = gamedata?.pools?.[poolId];
    if (known?.ruleType) return known.ruleType;
    return inferRuleType(poolId);
  }
  if (poolName.includes('中坚')) return 'CLASSIC';
  if (poolName.includes('标准')) return 'NORMAL';
  return 'UNKNOWN';
}

export function akFamily(
  ruleType: string,
  poolId: string | null,
  poolName: string,
): { family: string; label: string; isolated: boolean } {
  if (STANDARD_RULES.has(ruleType)) {
    return { family: 'standard', label: '标准寻访', isolated: false };
  }
  if (KERNEL_RULES.has(ruleType)) {
    return { family: 'kernel', label: '中坚寻访', isolated: false };
  }
  return {
    family: `pool:${poolId || poolName}`,
    label: poolName || poolId || '未知卡池',
    isolated: true,
  };
}

export function resolvePoolIdFallback(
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

export function normalizeAkPulls(
  pulls: AkPull[],
  gamedata: AkGamedataBundle | null,
): PullEvent[] {
  return pulls
    .map((p) => {
      const cleanPoolName = (p.poolName || '').trim();
      const resolvedPoolId =
        p.poolId ?? resolvePoolIdFallback(cleanPoolName, p.tsSec, gamedata);
      const ruleType = akRuleType(resolvedPoolId, cleanPoolName, gamedata);
      const fam = akFamily(ruleType, resolvedPoolId, cleanPoolName);
      const star = Math.min(6, Math.max(1, p.rarity + 1));
      const poolMeta = resolvedPoolId ? gamedata?.pools?.[resolvedPoolId] : undefined;
      const up6Ids = poolMeta?.up6Ids ?? [];
      const isUp =
        star === 6 && up6Ids.length > 0 && p.charId
          ? up6Ids.includes(p.charId)
          : null;

      return {
        key: p.key,
        ts: p.gachaTs,
        order: p.pos ?? 0,
        star,
        charId: p.charId,
        charName: p.charName,
        poolId: resolvedPoolId,
        poolName: cleanPoolName || poolMeta?.poolName || resolvedPoolId || '未知卡池',
        ruleType,
        family: fam.family,
        familyLabel: fam.label,
        isolated: fam.isolated,
        isNew: Boolean(p.isNew),
        isUp,
      } satisfies PullEvent;
    })
    .sort((a, b) => a.ts - b.ts || a.order - b.order);
}

export interface AkStatsSummary {
  total: number;
  sixStarCount: number;
  fiveStarCount: number;
  fourStarCount: number;
  threeStarCount: number;
  avgSixPity: number;
  upSixCount: number;
  offBannerSixCount: number;
  families: FamilyPityState[];
  allSixStars: SixStarHit[];
}

export function calculateAkStats(events: PullEvent[]): AkStatsSummary {
  const familyMap = new Map<
    string,
    {
      family: string;
      label: string;
      isolated: boolean;
      ruleType: string;
      total: number;
      currentPity: number;
      sixStarCount: number;
      fiveStarCount: number;
      fourStarCount: number;
      threeStarCount: number;
      upSixCount: number;
      offBannerSixCount: number;
      sixStars: SixStarHit[];
      lastPullTs: number;
    }
  >();

  let total = 0;
  let sixStarCount = 0;
  let fiveStarCount = 0;
  let fourStarCount = 0;
  let threeStarCount = 0;
  let upSixCount = 0;
  let offBannerSixCount = 0;
  let totalSixPitySum = 0;
  const allSixStars: SixStarHit[] = [];
  const poolPullCounters = new Map<string, number>();

  for (const ev of events) {
    total++;
    const poolKey = ev.poolId || ev.poolName;
    const poolPull = (poolPullCounters.get(poolKey) ?? 0) + 1;
    poolPullCounters.set(poolKey, poolPull);

    let group = familyMap.get(ev.family);
    if (!group) {
      group = {
        family: ev.family,
        label: ev.familyLabel,
        isolated: ev.isolated,
        ruleType: ev.ruleType,
        total: 0,
        currentPity: 0,
        sixStarCount: 0,
        fiveStarCount: 0,
        fourStarCount: 0,
        threeStarCount: 0,
        upSixCount: 0,
        offBannerSixCount: 0,
        sixStars: [],
        lastPullTs: 0,
      };
      familyMap.set(ev.family, group);
    }

    group.total++;
    group.currentPity++;
    group.lastPullTs = Math.max(group.lastPullTs, ev.ts);

    if (ev.star === 6) {
      const pity = group.currentPity;
      group.currentPity = 0;
      group.sixStarCount++;
      sixStarCount++;
      totalSixPitySum += pity;

      if (ev.isUp === true) {
        group.upSixCount++;
        upSixCount++;
      } else if (ev.isUp === false) {
        group.offBannerSixCount++;
        offBannerSixCount++;
      }

      const hit: SixStarHit = {
        key: ev.key,
        charId: ev.charId,
        charName: ev.charName,
        ts: ev.ts,
        poolId: ev.poolId,
        poolName: ev.poolName,
        pity,
        poolPull,
        isUp: ev.isUp,
        isNew: ev.isNew,
      };
      group.sixStars.push(hit);
      allSixStars.push(hit);
    } else if (ev.star === 5) {
      group.fiveStarCount++;
      fiveStarCount++;
    } else if (ev.star === 4) {
      group.fourStarCount++;
      fourStarCount++;
    } else {
      group.threeStarCount++;
      threeStarCount++;
    }
  }

  const families: FamilyPityState[] = [...familyMap.values()]
    .map((g) => {
      const pitySum = g.sixStars.reduce((acc, s) => acc + s.pity, 0);
      return {
        ...g,
        sixStars: [...g.sixStars].reverse(),
        avgSixPity: g.sixStarCount > 0 ? pitySum / g.sixStarCount : 0,
      };
    })
    .sort((a, b) => b.lastPullTs - a.lastPullTs);

  return {
    total,
    sixStarCount,
    fiveStarCount,
    fourStarCount,
    threeStarCount,
    avgSixPity: sixStarCount > 0 ? totalSixPitySum / sixStarCount : 0,
    upSixCount,
    offBannerSixCount,
    families,
    allSixStars: [...allSixStars].reverse(),
  };
}
