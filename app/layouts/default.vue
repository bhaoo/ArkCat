<template>
  <div class="flex h-screen overflow-hidden">
    <AppSidebar />

    <div class="flex min-w-0 flex-1 flex-col">
      <UContainer class="flex min-h-0 flex-1 flex-col space-y-3 py-3">
        <div class="flex shrink-0 flex-wrap items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <AddAccount @success="handleAccountAdded" />
            <SelectAccount v-model="uid" />
            <USeparator v-if="isSyncing && syncProgress.categoryName" orientation="vertical" class="mx-2 h-6" />
            <UBadge v-if="isSyncing && syncProgress.categoryName" color="neutral" variant="outline">
              正在获取：{{ syncProgress.categoryName }} · 第 {{ syncProgress.page }} 页
            </UBadge>
          </div>

          <div class="flex items-center gap-2">
            <UTooltip v-if="stats.total > 0" text="抽卡共消耗的合成玉">
              <div class="inline-flex items-center rounded-md bg-default p-1.5 text-sm font-medium text-default ring ring-inset ring-red-300">
                <img class="relative top-0.4 mr-1 block h-5 w-5" src="~/assets/images/diamond_shd.png" alt="合成玉" />
                <span class="tabular-nums">{{ (stats.total * 600).toLocaleString() }}</span>
              </div>
            </UTooltip>
          </div>
        </div>

        <div class="min-h-0 flex-1 overflow-y-auto p-1">
          <slot />
        </div>
      </UContainer>
    </div>
  </div>
</template>

<script lang="ts" setup>
const { currentUser: uid, saveConfig, loadConfig } = useUserStore();
const { checkForUpdate } = useUpdate();
const { checkAndSyncOnStartup } = useMetadata();
const {
  stats,
  isSyncing,
  syncProgress,
  initializeApp,
  loadAccountRecords,
  syncAccount,
} = useAkGacha();

const handleAccountAdded = async (newKey: string) => {
  if (newKey && newKey !== 'none') {
    await syncAccount(newKey, false);
  }
};

const onWebDavChanged = async (event: Event) => {
  const custom = event as CustomEvent<{ accountKeys?: string[] }>;
  await loadConfig();
  const keys = custom.detail?.accountKeys ?? [];
  if (uid.value && uid.value !== 'none' && (keys.length === 0 || keys.includes(uid.value))) {
    await loadAccountRecords(uid.value);
  }
};

onMounted(async () => {
  await initializeApp();
  void checkAndSyncOnStartup();
  void checkForUpdate();
  window.addEventListener('webdav-local-changed', onWebDavChanged);
});

onUnmounted(() => {
  window.removeEventListener('webdav-local-changed', onWebDavChanged);
});

watch(uid, async (newVal, oldVal) => {
  if (!newVal || newVal === oldVal) return;
  if (newVal !== 'none') {
    await loadAccountRecords(newVal);
  }
  await saveConfig();
});
</script>
