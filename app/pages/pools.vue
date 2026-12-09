<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex flex-wrap gap-2">
        <UButton
          v-for="tab in tabs"
          :key="tab.value"
          size="sm"
          :color="filter === tab.value ? 'primary' : 'neutral'"
          :variant="filter === tab.value ? 'solid' : 'subtle'"
          @click="() => { filter = tab.value }"
        >
          {{ tab.label }}
        </UButton>
      </div>
      <span class="text-xs text-muted">共 {{ filteredFamilies.length }} 个卡池 / 保底分组</span>
    </div>

    <div
      v-if="filteredFamilies.length === 0"
      class="rounded-xl border border-dashed border-default py-12 text-center text-sm text-muted"
    >
      当前筛选下暂无抽卡记录
    </div>

    <div class="space-y-3">
      <UCard v-for="fam in filteredFamilies" :key="fam.family" :ui="{ body: 'p-3 sm:p-3.5' }">
        <template #header>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <span class="font-semibold">{{ fam.label }}</span>
              <UBadge color="neutral" variant="outline">
                {{ fam.isolated ? '独立保底' : '共享保底' }}
              </UBadge>
              <UBadge
                v-if="showRuleTypeBadge"
                color="neutral"
                variant="outline"
              >
                {{ ruleTypeLabel(fam.ruleType) }}
              </UBadge>
            </div>
            <div class="flex items-center gap-3 text-xs text-muted tabular-nums">
              <span>总计 <b>{{ fam.total }}</b> 抽</span>
              <span>已垫 <b>{{ fam.currentPity }}</b> 抽</span>
              <span>6★ <b>{{ fam.sixStarCount }}</b> 位</span>
              <span v-if="fam.sixStarCount > 0">平均 <b>{{ fam.avgSixPity.toFixed(1) }}</b> 抽</span>
            </div>
          </div>
        </template>

        <div v-if="fam.sixStars.length === 0" class="text-xs text-muted">
          该分组暂无 6★ 出货记录（当前已垫 {{ fam.currentPity }} 抽）
        </div>

        <div v-else class="flex flex-wrap gap-2.5">
          <div
            v-for="hit in fam.sixStars"
            :key="hit.key"
            class="flex items-center gap-2 rounded-lg border border-default px-2.5 py-1.5"
          >
            <div class="size-8 shrink-0 overflow-hidden rounded-md bg-elevated">
              <img
                v-if="getCharAvatarUrl(hit.charId)"
                :src="getCharAvatarUrl(hit.charId)"
                :alt="hit.charName"
                class="size-full object-cover"
                @error="markAvatarFailed(hit.charId)"
              />
              <div v-else class="flex size-full items-center justify-center text-[10px] font-bold text-amber-500">
                6★
              </div>
            </div>
            <div class="text-xs">
              <div class="flex items-center gap-1 font-medium">
                <span>{{ hit.charName }}</span>
                <span v-if="hit.isUp === true" class="text-emerald-500">[UP]</span>
                <span v-else-if="hit.isUp === false" class="text-rose-500">[歪]</span>
              </div>
              <div class="text-[11px] text-muted tabular-nums">
                {{ hit.pity }} 抽 · {{ hit.poolName }}
              </div>
            </div>
          </div>
        </div>
      </UCard>
    </div>
  </div>
</template>

<script setup lang="ts">
import {
  classifyPoolCategory,
  POOL_CATEGORY_META,
  POOL_CATEGORY_ORDER,
  type PoolCategoryKey,
} from '~/utils/arknights/poolRules';

type PoolFilterKey = 'all' | PoolCategoryKey;

const { stats } = useAkGacha();
const { getCharAvatarUrl, markAvatarFailed } = useMetadata();

const filter = ref<PoolFilterKey>('all');

const tabs: ReadonlyArray<{ label: string; value: PoolFilterKey }> = [
  { label: '全部', value: 'all' },
  ...POOL_CATEGORY_ORDER.map((key) => ({
    label: POOL_CATEGORY_META[key].label,
    value: key,
  })),
];

const filteredFamilies = computed(() => {
  const list = stats.value.families;
  if (filter.value === 'all') return list;
  return list.filter((f) => classifyPoolCategory(f).key === filter.value);
});

const showRuleTypeBadge = computed(() => filter.value === 'all' || filter.value === 'other');

const RULE_LABELS: Record<string, string> = {
  NORMAL: '标准寻访',
  SINGLE: '标准寻访',
  DOUBLE: '标准寻访',
  SPECIAL: '标准寻访',
  GACHAWITHSPECIFIED6: '标准寻访',
  CLASSIC: '中坚寻访',
  CLASSIC_DOUBLE: '中坚寻访',
  FESCLASSIC: '中坚寻访',
  LIMITED: '限定寻访',
  LINKAGE: '联动寻访',
  ATTAIN: '跨年欢庆',
  CLASSIC_ATTAIN: '跨年欢庆',
  BOOT: '新手寻访',
  BACKFLOW: '回流寻访',
};

const ruleTypeLabel = (ruleType: string) => RULE_LABELS[ruleType] ?? '其他寻访';
</script>
