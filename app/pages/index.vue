<template>
  <!-- 未选择账号 -->
  <div v-if="uid === 'none' || !uid" class="py-16 text-center text-muted">
    <p class="mb-2 text-4xl">👋</p>
    <p class="text-lg font-medium">欢迎使用 ArkCat</p>
    <p class="mt-1 text-sm">请先点击上方「添加账号」，或前往设置页导入历史 JSON 记录。</p>
  </div>

  <!-- 暂无数据 -->
  <div v-else-if="events.length === 0" class="py-16 text-center text-muted">
    <p class="mb-2 text-4xl">🎴</p>
    <p class="text-lg font-medium">暂无寻访记录</p>
    <p class="mt-1 text-sm">请先点击左侧「同步」获取近 90 天寻访记录，或前往设置页导入旧版 JSON。</p>
    <div class="mt-4">
      <UButton to="/setting" variant="subtle" icon="i-lucide-upload">前往导入记录</UButton>
    </div>
  </div>

  <div v-else class="flex flex-col gap-4 md:h-full md:min-h-0 md:flex-row md:overflow-hidden">
    <div class="w-full shrink-0 md:w-56 md:pr-1">
      <p class="mb-2 text-xs font-semibold tracking-wider text-muted">卡池类型</p>
      <div class="flex gap-2 overflow-x-auto pb-1 md:flex-col md:overflow-visible md:pb-0">
        <button
          v-for="cat in categoryList"
          :key="cat.key"
          type="button"
          class="group relative flex shrink-0 flex-col gap-1 overflow-hidden rounded-xl border p-3 text-left transition-colors md:w-full"
          :class="
            selectedCategoryKey === cat.key
              ? 'border-primary bg-primary/10'
              : 'border-default bg-elevated/40 hover:border-primary/40 hover:bg-elevated'
          "
          @click="selectCategory(cat.key)"
        >
          <img
            v-if="categoryImage(cat.key)"
            :src="categoryImage(cat.key)"
            alt=""
            aria-hidden="true"
            class="pointer-events-none absolute -right-5 -top-3 size-24 select-none object-contain transition-all duration-300 mask-[linear-gradient(to_right,transparent,black_55%)]"
            :class="
              selectedCategoryKey === cat.key
                ? 'opacity-45 blur-none'
                : 'opacity-20 blur-[2px] group-hover:opacity-35'
            "
          />

          <span class="relative text-sm font-semibold leading-tight">{{ cat.label }}</span>
          <span class="relative flex items-center gap-2 text-xs text-muted">
            <span class="tabular-nums">{{ cat.totalPulls }} 抽</span>
            <UBadge v-if="cat.shared" variant="subtle" size="sm">垫 {{ cat.currentPity }} 抽</UBadge>
          </span>
        </button>
      </div>
    </div>

    <div
      class="min-w-0 flex-1 space-y-4 pb-0.5 md:overflow-y-auto md:pl-1 md:pr-2"
      :class="mouseInside ? 'scrollbar-hover' : 'scrollbar-hidden'"
      @mouseenter="mouseInside = true"
      @mouseleave="mouseInside = false"
    >
      <template v-if="activeView">
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div class="flex items-center gap-3">
            <USelect
              v-if="poolOptions.length > 1"
              v-model="selectedPoolKey"
              :items="poolOptions"
              size="md"
              class="w-60"
            />
            <h2 v-else class="text-lg font-bold">{{ activeView.title }}</h2>
          </div>

          <div v-if="showPityBadge" class="flex items-center gap-2">
            <UBadge variant="outline">
              当前已垫：{{ activeView.currentPity }} 抽
            </UBadge>
            <UBadge v-if="activeView.currentPity >= 50" color="warning" variant="subtle">
              当前 6★ 概率 {{ Math.min(100, 2 + (activeView.currentPity - 49) * 2) }}%
            </UBadge>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <UCard class="text-center">
            <p class="text-xs text-muted">总抽数</p>
            <p class="mt-1 text-2xl font-bold tabular-nums">{{ activeView.totalPulls }}</p>
          </UCard>
          <UCard class="text-center">
            <p class="text-xs text-muted">6★ 出货</p>
            <p class="mt-1 text-2xl font-bold tabular-nums text-orange-400">{{ activeView.count6 }}</p>
          </UCard>
          <UCard class="text-center">
            <p class="text-xs text-muted">6★ 概率</p>
            <p class="mt-1 text-2xl font-bold tabular-nums text-orange-400">
              {{ percent(activeView.count6, activeView.totalPulls) }}%
            </p>
          </UCard>
          <UCard class="text-center">
            <p class="text-xs text-muted">平均出货</p>
            <p class="mt-1 text-2xl font-bold tabular-nums">
              {{ avg(activeView.count6, activeView.totalPulls) }} 抽
            </p>
          </UCard>
        </div>

        <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
          <UCard class="flex flex-col" :ui="{ body: 'flex-1 flex items-center' }">
            <template #header>
              <div class="flex items-center justify-between">
                <h3 class="font-semibold">稀有度分布</h3>
                <span class="text-xs text-muted">共 {{ activeView.totalPulls }} 抽</span>
              </div>
            </template>
            <PieChart
              :data="{
                count6: activeView.count6,
                count5: activeView.count5,
                count4: activeView.count4,
                count3: activeView.count3,
              }"
            />
          </UCard>

          <UCard class="flex flex-col" :ui="{ body: 'flex-1' }">
            <template #header>
              <h3 class="font-semibold">占比明细</h3>
            </template>

            <div class="grid h-full grid-cols-2 gap-3">
              <div
                v-for="row in starRows"
                :key="row.label"
                class="flex flex-col justify-between gap-2 rounded-lg border border-default p-3"
              >
                <div class="flex items-center justify-between gap-2">
                  <span class="flex items-center gap-1.5">
                    <span class="size-2.5 shrink-0 rounded-full" :class="row.dot" />
                    <span class="font-semibold" :class="row.color">{{ row.label }}</span>
                  </span>
                  <span class="text-sm font-bold tabular-nums">{{ row.count }} 个</span>
                </div>

                <div class="flex items-end justify-between gap-2">
                  <div class="min-w-0 space-y-0.5 text-xs text-muted tabular-nums">
                    <p class="truncate">占 {{ percent(row.count, activeView.totalPulls) }}%</p>
                    <p class="truncate">平均 {{ avg(row.count, activeView.totalPulls) }} 抽/个</p>
                  </div>

                  <svg
                    class="size-11 shrink-0 -rotate-90"
                    viewBox="0 0 44 44"
                    aria-hidden="true"
                  >
                    <circle
                      cx="22"
                      cy="22"
                      :r="RING_RADIUS"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="4.5"
                      class="text-gray-200 dark:text-gray-800"
                    />
                    <circle
                      v-if="row.ratio > 0"
                      cx="22"
                      cy="22"
                      :r="RING_RADIUS"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="4.5"
                      stroke-linecap="round"
                      :stroke-dasharray="RING_CIRCUMFERENCE"
                      :stroke-dashoffset="RING_CIRCUMFERENCE * (1 - row.ratio)"
                      class="transition-[stroke-dashoffset] duration-500 ease-out"
                      :class="row.color"
                    />
                  </svg>
                </div>
              </div>
            </div>
          </UCard>
        </div>

        <UCard :ui="{ body: 'p-0 sm:p-0 px-2 sm:px-4' }">
          <template #header>
            <div class="flex items-center justify-between">
              <h3 class="font-semibold">6★ 历史记录</h3>
              <span class="text-xs text-muted">
                出卡 {{ activeView.history6.length }} 次 · 歪 {{ activeView.offCount }} 次 · UP {{ activeView.upCount }} 次
              </span>
            </div>
          </template>

          <div v-if="activeView.history6.length > 0" class="divide-y divide-default">
            <div
              v-for="rec in activeView.history6"
              :key="rec.key"
              class="flex items-center gap-3 py-2.5"
            >
              <div class="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-elevated/50">
                <img
                  v-if="getCharAvatarUrl(rec.charId)"
                  :src="getCharAvatarUrl(rec.charId)"
                  :alt="rec.charName"
                  loading="lazy"
                  class="size-full object-cover object-top"
                  @error="markAvatarFailed(rec.charId)"
                />
                <UIcon v-else name="i-lucide-user" class="size-5 text-muted" />
              </div>

              <div class="w-32 min-w-0 shrink-0 md:w-44">
                <p class="truncate text-sm font-medium">{{ rec.charName }}</p>
                <p
                  class="flex min-w-0 items-center gap-1 text-xs text-muted"
                  :title="`${rec.poolName} [${rec.poolPull}]`"
                >
                  <span class="truncate">{{ rec.poolName }}</span>
                  <span class="shrink-0 tabular-nums">[{{ rec.poolPull }}]</span>
                </p>
              </div>

              <div class="flex w-20 shrink-0 items-center justify-end gap-1.5">
                <UBadge v-if="rec.isUp === true" color="primary" variant="subtle" size="sm">UP</UBadge>
                <UBadge v-else-if="rec.isUp === false" color="error" variant="subtle" size="sm">歪</UBadge>
                <UBadge v-if="rec.isNew" color="success" variant="subtle" size="sm">新</UBadge>
              </div>

              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-2">
                  <UProgress
                    :model-value="Math.min(rec.pity, 99)"
                    :max="99"
                    class="h-2"
                    :ui="{ indicator: barColor(rec) }"
                  />
                  <span class="w-14 shrink-0 text-right text-sm font-semibold tabular-nums">
                    {{ rec.pity }}<span class="text-xs font-normal text-muted">/99</span>
                  </span>
                </div>
              </div>
            </div>
          </div>

          <div v-else class="py-8 text-center text-sm text-muted">
            暂无 6★ 记录
          </div>
        </UCard>
      </template>
    </div>
  </div>
</template>

<script setup lang="ts">
import kernelImg from '~/assets/images/pool/kernel.png';
import limitedImg from '~/assets/images/pool/limited.png';
import linkageImg from '~/assets/images/pool/linkage.png';
import standardImg from '~/assets/images/pool/standard.png';
import type { PullEvent, SixStarHit } from '~/types/gacha';
import {
  classifyPoolCategory,
  POOL_CATEGORY_ORDER,
  type PoolCategoryKey,
} from '~/utils/arknights/poolRules';

interface CategoryBucket {
  key: PoolCategoryKey;
  label: string;
  shared: boolean;
  events: PullEvent[];
  totalPulls: number;
  currentPity: number;
  lastTs: number;
}

const { currentUser: uid } = useUserStore();
const { events, stats } = useAkGacha();
const { getCharAvatarUrl, markAvatarFailed } = useMetadata();

const categoryImages: Partial<Record<PoolCategoryKey, string>> = {
  standard: standardImg,
  kernel: kernelImg,
  limited: limitedImg,
  linkage: linkageImg,
};

const categoryImage = (key: PoolCategoryKey) => categoryImages[key] ?? '';

const mouseInside = ref(false);
const selectedCategoryKey = ref<PoolCategoryKey>('limited');
const selectedPoolKey = ref<string>('__all__');

const familyPityMap = computed(() => {
  const m = new Map<string, number>();
  for (const f of stats.value.families) {
    m.set(f.family, f.currentPity);
  }
  return m;
});

// 计算每个事件在其保底分组中的 6★ pity 值及所属卡池内的累计抽数
const eventsWithPity = computed(() => {
  const pityCounters = new Map<string, number>();
  const poolCounters = new Map<string, number>();
  return events.value.map((ev) => {
    const nextPity = (pityCounters.get(ev.family) ?? 0) + 1;
    const poolKey = ev.poolId || ev.poolName;
    const nextPoolPull = (poolCounters.get(poolKey) ?? 0) + 1;
    poolCounters.set(poolKey, nextPoolPull);
    if (ev.star === 6) {
      pityCounters.set(ev.family, 0);
      return { ...ev, pityCount: nextPity, poolPull: nextPoolPull };
    }
    pityCounters.set(ev.family, nextPity);
    return { ...ev, poolPull: nextPoolPull };
  });
});

const categoryList = computed<CategoryBucket[]>(() => {
  const map = new Map<PoolCategoryKey, CategoryBucket>();
  for (const ev of eventsWithPity.value) {
    const cat = classifyPoolCategory(ev);
    let bucket = map.get(cat.key);
    if (!bucket) {
      bucket = {
        key: cat.key,
        label: cat.label,
        shared: cat.shared,
        events: [],
        totalPulls: 0,
        currentPity: 0,
        lastTs: 0,
      };
      map.set(cat.key, bucket);
    }
    bucket.events.push(ev);
    bucket.totalPulls++;
    bucket.lastTs = Math.max(bucket.lastTs, ev.ts);
  }

  for (const bucket of map.values()) {
    if (bucket.shared) {
      bucket.currentPity = familyPityMap.value.get(bucket.key) ?? 0;
    } else {
      // 独立池取最近活跃池子的垫抽数
      const latestEv = bucket.events[bucket.events.length - 1];
      bucket.currentPity = latestEv ? (familyPityMap.value.get(latestEv.family) ?? 0) : 0;
    }
  }

  return POOL_CATEGORY_ORDER
    .map((k) => map.get(k))
    .filter((b): b is CategoryBucket => Boolean(b));
});

watch(
  categoryList,
  (list) => {
    if (list.length === 0) return;
    if (!list.some((c) => c.key === selectedCategoryKey.value)) {
      selectedCategoryKey.value = list[0]!.key;
      selectedPoolKey.value = '__all__';
    }
  },
  { immediate: true },
);

const activeCategory = computed(() =>
  categoryList.value.find((c) => c.key === selectedCategoryKey.value) ?? null,
);

const showPityBadge = computed(() =>
  Boolean(activeCategory.value?.shared || selectedPoolKey.value !== '__all__'),
);

const selectCategory = (key: PoolCategoryKey) => {
  selectedCategoryKey.value = key;
  selectedPoolKey.value = '__all__';
};

const poolOptions = computed(() => {
  const cat = activeCategory.value;
  if (!cat) return [];
  const poolMap = new Map<string, { label: string; count: number; lastTs: number }>();
  for (const ev of cat.events) {
    const pKey = ev.poolId || ev.poolName;
    const existing = poolMap.get(pKey);
    if (existing) {
      existing.count++;
      existing.lastTs = Math.max(existing.lastTs, ev.ts);
    } else {
      poolMap.set(pKey, { label: ev.poolName, count: 1, lastTs: ev.ts });
    }
  }
  const items = [...poolMap.entries()]
    .sort((a, b) => b[1].lastTs - a[1].lastTs)
    .map(([value, info]) => ({
      label: `${info.label} (${info.count} 抽)`,
      value,
    }));

  return [
    { label: `全部${cat.label} (${cat.totalPulls} 抽)`, value: '__all__' },
    ...items,
  ];
});

const activeView = computed(() => {
  const cat = activeCategory.value;
  if (!cat) return null;

  const isAll = selectedPoolKey.value === '__all__';
  const filtered = isAll
    ? cat.events
    : cat.events.filter((ev) => (ev.poolId || ev.poolName) === selectedPoolKey.value);

  let count6 = 0;
  let count5 = 0;
  let count4 = 0;
  let count3 = 0;
  let upCount = 0;
  let offCount = 0;
  const history6: SixStarHit[] = [];

  for (const ev of filtered) {
    if (ev.star === 6) {
      count6++;
      if (ev.isUp === true) upCount++;
      else if (ev.isUp === false) offCount++;
      history6.push({
        key: ev.key,
        charId: ev.charId,
        charName: ev.charName,
        ts: ev.ts,
        poolId: ev.poolId,
        poolName: ev.poolName,
        pity: ev.pityCount ?? 1,
        poolPull: ev.poolPull ?? 1,
        isUp: ev.isUp,
        isNew: ev.isNew,
      });
    } else if (ev.star === 5) count5++;
    else if (ev.star === 4) count4++;
    else count3++;
  }

  let currentPity = cat.currentPity;
  if (!isAll && !cat.shared && filtered.length > 0) {
    const famKey = filtered[0]!.family;
    currentPity = familyPityMap.value.get(famKey) ?? 0;
  }

  const title = isAll
    ? cat.label
    : (filtered[0]?.poolName ?? cat.label);

  return {
    title,
    totalPulls: filtered.length,
    count6,
    count5,
    count4,
    count3,
    upCount,
    offCount,
    currentPity,
    history6: history6.reverse(),
  };
});

const RING_RADIUS = 17.5;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

const starRows = computed(() => {
  const v = activeView.value;
  if (!v) return [];
  const rows = [
    { label: '6★', count: v.count6, color: 'text-orange-400', dot: 'bg-orange-400' },
    { label: '5★', count: v.count5, color: 'text-yellow-400', dot: 'bg-yellow-400' },
    { label: '4★', count: v.count4, color: 'text-purple-400', dot: 'bg-purple-400' },
    { label: '3★', count: v.count3, color: 'text-blue-400', dot: 'bg-blue-400' },
  ];
  return rows.map((row) => ({
    ...row,
    ratio: v.totalPulls > 0 ? Math.min(1, Math.max(0, row.count / v.totalPulls)) : 0,
  }));
});

const percent = (count: number, total: number) =>
  total > 0 ? ((count / total) * 100).toFixed(2) : '0.00';

const avg = (count: number, total: number) =>
  count > 0 ? (total / count).toFixed(1) : '-';

const barColor = (rec: SixStarHit) => {
  return rec.isUp === true ? 'bg-orange-400' : 'bg-yellow-400';
};
</script>
