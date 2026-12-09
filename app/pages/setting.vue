<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <div class="flex items-center gap-2">
        <UButton
          icon="i-lucide-arrow-left"
          variant="ghost"
          color="neutral"
          size="sm"
          :to="backTarget"
        >
          返回
        </UButton>
        <h1 class="text-lg font-semibold">设置与数据管理</h1>
      </div>
    </div>

    <UCard>
      <template #header>
        <div class="flex items-center justify-between">
          <div class="flex items-center gap-2">
            <UIcon name="i-lucide-package" class="text-gray-500" />
            <span class="font-semibold">软件相关</span>
          </div>
        </div>
      </template>

      <div class="space-y-4">
        <div class="flex items-start justify-between gap-4">
          <div class="min-w-0">
            <p class="text-sm text-gray-500">当前版本</p>
            <p class="font-semibold truncate">{{ appVersion }}</p>
          </div>
          <div class="text-right">
            <div class="flex gap-2 flex-wrap">
              <UButton
                icon="i-lucide-refresh-cw"
                color="neutral"
                variant="outline"
                :loading="updateState === 'checking'"
                @click="onCheckUpdate"
              >
                检查更新
              </UButton>

              <UButton
                v-if="latestReleaseUrl"
                icon="i-lucide-external-link"
                color="neutral"
                variant="outline"
                @click="open(latestReleaseUrl)"
              >
                打开发行页
              </UButton>
            </div>
          </div>
        </div>

        <UAlert
          v-if="updateState !== 'idle'"
          :color="updateAlertColor"
          variant="subtle"
          :icon="updateAlertIcon"
          :title="updateAlertTitle"
          :description="updateAlertDesc"
        />

        <div class="flex flex-wrap gap-2">
          <UButton
            icon="i-lucide-github"
            color="neutral"
            variant="outline"
            @click="open('https://github.com/bhaoo/ArkCat')"
          >
            GitHub
          </UButton>
          <UButton
            icon="i-lucide-tag"
            color="neutral"
            variant="outline"
            @click="open('https://github.com/bhaoo/ArkCat/releases')"
          >
            Releases
          </UButton>
        </div>
      </div>
    </UCard>

    <UCard>
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-sliders-horizontal" class="text-gray-500" />
          <span class="font-semibold">相关配置</span>
        </div>
      </template>

      <div class="flex items-center justify-between gap-4">
        <span class="text-sm">主题模式</span>
        <ColorMode />
      </div>
    </UCard>

    <UCard>
      <template #header>
        <div class="flex items-center justify-between gap-2">
          <div class="flex items-center gap-2">
            <UIcon name="i-lucide-database" class="text-gray-500" />
            <span class="font-semibold">元数据与图片资源</span>
          </div>
        </div>
      </template>

      <div class="space-y-4">
        <p class="text-sm text-gray-600 dark:text-gray-300">
          自动同步明日方舟干员与卡池元数据，干员头像默认按需懒加载并持久化缓存至本地
          <code class="px-1 py-0.5 rounded bg-gray-100 dark:bg-gray-800">userData/metadata/</code>
          ，不参与 WebDAV 同步。
        </p>

        <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <div class="rounded-lg border border-default p-3">
            <p class="text-xs text-muted">已加载元数据</p>
            <p class="mt-1 truncate text-sm font-semibold tabular-nums">
              干员 {{ charCount }} 位 · 卡池 {{ poolCount }} 个
            </p>
            <p class="mt-0.5 truncate text-xs text-muted tabular-nums">
              元数据文件 {{ formatBytes(gamedata?.cacheStats.dataBytes ?? 0) }}
            </p>
          </div>

          <div class="rounded-lg border border-default p-3">
            <p class="text-xs text-muted">同步状态</p>
            <p class="mt-1 truncate text-sm font-semibold tabular-nums">
              {{ gamedata?.cacheStats.lastSyncedAt ? formatDateTime(gamedata.cacheStats.lastSyncedAt) : '尚未同步' }}
            </p>
            <p class="mt-0.5 truncate text-xs text-muted">
              {{ gamedata?.cacheStats.lastCheckedAt ? `检查于 ${formatDateTime(gamedata.cacheStats.lastCheckedAt)}` : '启动时自动检查' }}
            </p>
          </div>

          <div class="rounded-lg border border-default p-3">
            <p class="text-xs text-muted">干员头像本地缓存</p>
            <p class="mt-1 truncate text-sm font-semibold tabular-nums">
              {{ gamedata?.cacheStats.avatarCount ?? 0 }} 张
            </p>
            <p class="mt-0.5 truncate text-xs text-muted tabular-nums">
              {{ formatBytes(gamedata?.cacheStats.avatarBytes ?? 0) }}
            </p>
          </div>
        </div>

        <UAlert
          v-if="lastError"
          color="warning"
          variant="subtle"
          icon="i-lucide-triangle-alert"
          title="最近一次元数据检查存在异常"
          :description="lastError"
        />

        <div class="flex flex-wrap gap-2">
          <UButton
            icon="i-lucide-refresh-cw"
            color="primary"
            :loading="metaLoading"
            @click="handleCheckAndSyncMeta"
          >
            检查并更新
          </UButton>

          <UButton
            icon="i-lucide-download"
            color="neutral"
            variant="outline"
            :loading="metaSyncing"
            :disabled="metaChecking"
            @click="handleForceRefreshMeta"
          >
            强制重新拉取
          </UButton>

          <UButton
            icon="i-lucide-trash-2"
            color="neutral"
            variant="outline"
            :disabled="(gamedata?.cacheStats.avatarCount ?? 0) === 0"
            @click="handleClearImageCache"
          >
            清理图片缓存
          </UButton>
        </div>
      </div>
    </UCard>

    <UCard>
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-cloud" class="text-gray-500" />
          <span class="font-semibold">WebDAV 同步</span>
        </div>
      </template>

      <div class="space-y-4">
        <p class="text-sm text-gray-600 dark:text-gray-300">
          WebDAV 同步适用于跨设备同步，同步内容不包含账号凭证（Token）信息。
        </p>

        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <div class="space-y-1">
            <p class="text-xs text-gray-500">URL</p>
            <UInput v-model="webdavConfig.baseUrl" placeholder="https://example.com" class="w-full" />
          </div>

          <div class="space-y-1">
            <p class="text-xs text-gray-500">目录</p>
            <UInput v-model="webdavConfig.basePath" placeholder="/arkcat" class="w-full" />
          </div>

          <div class="space-y-1">
            <p class="text-xs text-gray-500">用户名</p>
            <UInput v-model="webdavConfig.username" placeholder="user" class="w-full" />
          </div>

          <div class="space-y-1">
            <p class="text-xs text-gray-500">密码</p>
            <UInput v-model="webdavConfig.password" type="password" placeholder="password" class="w-full" />
          </div>
        </div>

        <div class="overflow-hidden rounded-lg border border-gray-200 dark:border-gray-800">
          <div class="flex items-center justify-between gap-4 p-3">
            <div class="min-w-0">
              <p class="text-sm font-medium">自动同步</p>
              <p class="text-xs text-gray-500 dark:text-gray-400">
                开启后，新增账号信息或同步新的抽卡记录后，会自动同步有变化的账号到 WebDAV。
              </p>
            </div>

            <label class="inline-flex items-center gap-2 text-sm select-none">
              <USwitch v-model="webdavConfig.autoSync" />
            </label>
          </div>

          <div
            class="flex items-center justify-between gap-4 p-3 transition-opacity"
            :class="{ 'opacity-60': !webdavConfig.autoSync }"
          >
            <div class="min-w-0">
              <p class="text-sm font-medium">静默模式</p>
              <p class="text-xs text-gray-500 dark:text-gray-400">
                仅影响自动同步。开启后在后台完成，不弹出结果提示；关闭后会显示自动同步结果。
              </p>
            </div>

            <label class="inline-flex items-center gap-2 text-sm select-none">
              <USwitch v-model="webdavConfig.silentAutoSync" :disabled="!webdavConfig.autoSync" />
            </label>
          </div>
        </div>

        <div class="flex flex-wrap gap-2">
          <UButton
            icon="i-lucide-save"
            color="neutral"
            variant="outline"
            :loading="isSavingWebDav"
            @click="onSaveWebDavConfig"
          >
            保存配置
          </UButton>

          <UButton
            icon="i-lucide-plug-zap"
            color="neutral"
            variant="outline"
            :loading="isTestingWebDav"
            @click="onTestWebDav"
          >
            连接测试
          </UButton>

          <UButton
            icon="i-lucide-refresh-cw"
            color="primary"
            :loading="isSyncingAllWebDav"
            :disabled="!hasSyncableAccounts || isSyncingAllWebDav"
            @click="onSyncAllWebDav"
          >
            立即同步全部账号
          </UButton>

          <UButton
            icon="i-lucide-cloud-download"
            color="neutral"
            variant="outline"
            :loading="isOpeningRestore"
            @click="onOpenRestoreModal"
          >
            从 WebDAV 恢复
          </UButton>
        </div>
      </div>
    </UCard>

    <UCard>
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-file-spreadsheet" class="text-gray-500" />
          <span class="font-semibold">数据导出</span>
        </div>
      </template>

      <div class="space-y-3">
        <p class="text-sm text-muted">
          支持导入经典旧版工具箱 JSON（如 <code class="text-xs">39657655.json</code>）、ArkRecord v2.0 及 ArkCat 导出文件，自动按卡池与时间窗口去重合并。
        </p>

        <input
          ref="fileInputRef"
          type="file"
          accept=".json,application/json"
          class="hidden"
          @change="handleFileSelected"
        />

        <div class="flex flex-wrap gap-2">
          <UButton
            icon="i-lucide-upload"
            :loading="importing"
            @click="triggerFilePicker"
          >
            导入 JSON 记录
          </UButton>
          <UButton
            icon="i-lucide-download"
            variant="subtle"
            color="neutral"
            :loading="isExportingJson"
            :disabled="events.length === 0 || isExportingJson"
            @click="handleExportJson"
          >
            导出 JSON (v2.0)
          </UButton>
          <UButton
            icon="i-lucide-file-spreadsheet"
            variant="subtle"
            color="neutral"
            :loading="isExportingExcel"
            :disabled="events.length === 0 || isExportingExcel"
            @click="handleExportExcel"
          >
            导出 Excel (.xlsx)
          </UButton>
        </div>
      </div>
    </UCard>

    <ProxySettingsCard />

    <UCard>
      <template #header>
        <div class="flex items-center gap-2">
          <UIcon name="i-lucide-info" class="text-gray-500" />
          <span class="font-semibold">更多信息</span>
        </div>
      </template>

      <div class="space-y-4">
        <UAlert
          color="neutral"
          variant="subtle"
          icon="i-lucide-star"
          title="喜欢的话，给个 Star？"
          description="本工具为开源软件，源代码使用 MIT 协议授权。"
        />

        <div class="space-y-2 text-sm text-gray-600 dark:text-gray-300">
          <p>
            项目地址：
            <ULink class="text-primary cursor-pointer" @click="open('https://github.com/bhaoo/ArkCat')">
              https://github.com/bhaoo/ArkCat
            </ULink>
          </p>
          <p>
            本项目不会采集任何个人隐私。默认情况下，数据仅保存在本地
            <code class="px-1 py-0.5 rounded bg-gray-100 dark:bg-gray-800">userData/</code>；只有在你主动配置 WebDAV 后，数据才会同步到你指定的 WebDAV 服务端。
          </p>
        </div>

        <div class="flex flex-wrap gap-2">
          <UButton
            icon="i-lucide-scale"
            color="neutral"
            variant="outline"
            @click="open('https://github.com/bhaoo/ArkCat/blob/master/LICENSE')"
          >
            查看开源协议
          </UButton>
          <UButton
            icon="i-lucide-bug"
            color="neutral"
            variant="outline"
            @click="open('https://github.com/bhaoo/ArkCat/issues')"
          >
            反馈问题 / 建议
          </UButton>
        </div>
      </div>
    </UCard>

    <UModal v-model:open="isRestoreModalOpen" title="从 WebDAV 恢复">
      <template #body>
        <div class="space-y-3">
          <p class="text-sm text-gray-600 dark:text-gray-300">
            选择一个或多个远端账号恢复到本地。
          </p>

          <div
            v-if="remoteAccounts.length > 0"
            class="max-h-80 overflow-y-auto rounded-lg border border-gray-200 dark:border-gray-800 divide-y divide-gray-200 dark:divide-gray-800"
          >
            <div
              v-for="account in remoteAccounts"
              :key="account.key"
              class="p-3 hover:bg-gray-50 dark:hover:bg-gray-900"
            >
              <UCheckbox
                :model-value="selectedRestoreKeys.includes(account.key)"
                :ui="{
                  root: 'w-full',
                  wrapper: 'min-w-0',
                  label: 'text-sm font-medium break-all',
                  description: 'text-xs text-gray-500 dark:text-gray-400 break-all',
                }"
                @update:model-value="(checked) => toggleRestoreKey(account.key, Boolean(checked))"
              >
                <template #label>
                  {{ formatRestoreAccountLabel(account) }}
                </template>

                <template #description>
                  {{ formatRestoreAccountRegion(account) }} · UID {{ account.uid }} · {{
                    formatDateTime(account.updatedAt)
                  }}
                </template>
              </UCheckbox>
            </div>
          </div>

          <UAlert
            v-else
            color="neutral"
            variant="subtle"
            icon="i-lucide-folder-search"
            title="未发现可恢复账号"
            description="请确认远端目录中已有同步数据，或先执行一次“立即同步全部账号”。"
          />
        </div>
      </template>

      <template #footer>
        <div class="flex w-full justify-end gap-2">
          <UButton
            color="neutral"
            variant="ghost"
            :disabled="isRestoringWebDav"
            @click="() => { isRestoreModalOpen = false; }"
          >
            取消
          </UButton>

          <UButton
            color="primary"
            :loading="isRestoringWebDav"
            :disabled="selectedRestoreKeys.length === 0 || isRestoringWebDav"
            @click="onRestoreSelectedAccounts"
          >
            恢复选中账号
          </UButton>
        </div>
      </template>
    </UModal>
  </div>
</template>

<script setup lang="ts">
import { getVersion } from '@tauri-apps/api/app';
import { openUrl } from '@tauri-apps/plugin-opener';
import type { WebDavRestoreAccount } from '~/types/gacha';

const route = useRoute();
const toast = useToast();
const appVersion = ref<string>('');
const {
  updateState,
  latestVersion,
  latestReleaseUrl,
  updateError,
  checkForUpdate,
  updateAvailable,
} = useUpdate();

const backTarget = computed(() => {
  const from = route.query.from;
  return typeof from === 'string' && from.startsWith('/') ? from : '/';
});

const {
  currentAccount,
  events,
  isExportingJson,
  importJsonText,
  exportAccountJson,
} = useAkGacha();
const { isExporting: isExportingExcel, exportArknightsExcel } = useExcelExport();
const {
  gamedata,
  isLoading: metaLoading,
  isChecking: metaChecking,
  isSyncing: metaSyncing,
  lastError,
  manualCheckAndSync,
  forceRefreshMetadata,
  clearImageCache,
} = useMetadata();
const { setUpdateSeenVersion, webdavConfig } = useUserStore();
const {
  normalizeConfig,
  persistConfig,
  testConnection,
  syncAllAccounts,
  listRestoreAccounts,
  restoreAccounts,
  getSyncableAccountKeys,
  isBatchSyncing,
} = useWebDav();

const isSavingWebDav = ref(false);
const isTestingWebDav = ref(false);
const isOpeningRestore = ref(false);
const isRestoreModalOpen = ref(false);
const isRestoringWebDav = ref(false);
const remoteAccounts = ref<WebDavRestoreAccount[]>([]);
const selectedRestoreKeys = ref<string[]>([]);

const syncableAccountCount = computed(() => getSyncableAccountKeys().length);
const hasSyncableAccounts = computed(() => syncableAccountCount.value > 0);
const isSyncingAllWebDav = computed(() => isBatchSyncing.value);

onMounted(async () => {
  appVersion.value = await getVersion();

  // 进入设置页自动检查并清除已读红点
  checkForUpdate().catch(console.error);
});

watch(
  [updateAvailable, latestVersion],
  ([available, v]) => {
    if (available && v) setUpdateSeenVersion(v);
  },
  { immediate: true },
);

const open = async (url: string) => {
  try {
    await openUrl(url);
  } catch (error) {
    console.error(error);
  }
};

const onCheckUpdate = async () => {
  await checkForUpdate({ force: true });
  if (updateState.value === 'available') {
    toast.add({ title: '发现新版本', description: `最新版本 ${latestVersion.value}` });
  } else if (updateState.value === 'uptodate') {
    toast.add({ title: '已经是最新版本', description: `当前版本 ${appVersion.value}` });
  }
};

const updateAlertColor = computed<'primary' | 'success' | 'error' | 'neutral'>(() => {
  if (updateState.value === 'available') return 'primary';
  if (updateState.value === 'uptodate') return 'success';
  if (updateState.value === 'error') return 'error';
  return 'neutral';
});

const updateAlertIcon = computed(() => {
  if (updateState.value === 'available') return 'i-lucide-external-link';
  if (updateState.value === 'uptodate') return 'i-lucide-badge-check';
  if (updateState.value === 'error') return 'i-lucide-triangle-alert';
  return 'i-lucide-info';
});

const updateAlertTitle = computed(() => {
  if (updateState.value === 'available') return '发现新版本';
  if (updateState.value === 'uptodate') return '已经是最新版本';
  if (updateState.value === 'error') return '检查更新失败';
  return '';
});

const updateAlertDesc = computed(() => {
  if (updateState.value === 'available') {
    return `当前版本 ${appVersion.value}，最新版本 ${latestVersion.value}。请点击“打开发行页”前往发行页下载并安装。`;
  }
  if (updateState.value === 'uptodate') {
    return `当前版本 ${appVersion.value} 已是最新。`;
  }
  if (updateState.value === 'error') {
    return updateError.value;
  }
  return '';
});

const charCount = computed(() => Object.keys(gamedata.value?.chars ?? {}).length);
const poolCount = computed(() => Object.keys(gamedata.value?.pools ?? {}).length);

const fileInputRef = ref<HTMLInputElement | null>(null);
const importing = ref(false);

const triggerFilePicker = () => {
  fileInputRef.value?.click();
};

const handleFileSelected = async (e: Event) => {
  const input = e.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;

  importing.value = true;
  try {
    const text = await file.text();
    const res = await importJsonText(text);
    toast.add({
      title: '导入成功',
      description: `识别格式：${res.format}，共解析 ${res.totalParsed} 条，新增 ${res.added} 条${res.replacedLegacy > 0 ? `，替换旧版 ${res.replacedLegacy} 条` : ''}`,
      color: 'success',
    });
  } catch (err) {
    toast.add({
      title: '导入失败',
      description: err instanceof Error ? err.message : String(err),
      color: 'error',
    });
  } finally {
    importing.value = false;
    input.value = '';
  }
};

const handleExportJson = async () => {
  try {
    const result = await exportAccountJson();
    toast.add({
      title: 'JSON 导出成功',
      description: `${result.fileName} 已保存到下载目录（共 ${result.count} 条记录）`,
      color: 'success',
    });
  } catch (err) {
    toast.add({
      title: 'JSON 导出失败',
      description: err instanceof Error ? err.message : String(err || '导出 JSON 失败'),
      color: 'error',
    });
  }
};

const handleExportExcel = async () => {
  try {
    const label = currentAccount.value?.roleId?.nickName || currentAccount.value?.uid || 'arknights';
    const result = await exportArknightsExcel(events.value, label);
    toast.add({
      title: 'Excel 导出成功',
      description: `${result.fileName} 已保存到下载目录（共 ${result.count} 条记录）`,
      color: 'success',
    });
  } catch (err) {
    toast.add({
      title: 'Excel 导出失败',
      description: err instanceof Error ? err.message : String(err || '导出 Excel 失败'),
      color: 'error',
    });
  }
};

const handleCheckAndSyncMeta = async () => {
  try {
    await manualCheckAndSync();
  } catch (err) {
    toast.add({
      title: '检查或更新失败',
      description: err instanceof Error ? err.message : String(err),
      color: 'error',
    });
  }
};

const handleForceRefreshMeta = async () => {
  try {
    await forceRefreshMetadata();
  } catch (err) {
    toast.add({
      title: '重新拉取失败',
      description: err instanceof Error ? err.message : String(err),
      color: 'error',
    });
  }
};

const handleClearImageCache = async () => {
  await clearImageCache();
  toast.add({
    title: '图片缓存已清理',
    description: '已保留核心干员与卡池元数据，后续浏览时将按需重新拉取头像',
    color: 'success',
  });
};

const getErrorMessage = (error: unknown, fallback: string) => {
  if (typeof error === 'string') {
    const message = error.trim();
    return message || fallback;
  }

  if (error instanceof Error) {
    const message = String(error.message || '').trim();
    return message || fallback;
  }

  if (error && typeof error === 'object') {
    const message = Reflect.get(error, 'message');
    if (typeof message === 'string' && message.trim()) {
      return message.trim();
    }

    const cause = Reflect.get(error, 'cause');
    if (typeof cause === 'string' && cause.trim()) {
      return cause.trim();
    }

    const detail = Reflect.get(error, 'error');
    if (typeof detail === 'string' && detail.trim()) {
      return detail.trim();
    }
  }

  return fallback;
};

const onSaveWebDavConfig = async () => {
  isSavingWebDav.value = true;
  try {
    normalizeConfig();
    await persistConfig();
    toast.add({
      title: 'WebDAV 配置已保存',
      description: '后续连接测试、同步和恢复都会使用当前配置~',
      color: 'success',
    });
  } catch (error: unknown) {
    toast.add({
      title: '保存失败',
      description: getErrorMessage(error, '保存 WebDAV 配置失败'),
      color: 'error',
    });
  } finally {
    isSavingWebDav.value = false;
  }
};

const onTestWebDav = async () => {
  isTestingWebDav.value = true;
  try {
    await testConnection();
  } catch (error: unknown) {
    toast.add({
      title: '连接测试失败',
      description: getErrorMessage(error, 'WebDAV 连接测试失败'),
      color: 'error',
    });
  } finally {
    isTestingWebDav.value = false;
  }
};

const onSyncAllWebDav = async () => {
  if (!hasSyncableAccounts.value) {
    toast.add({
      title: '无法同步',
      description: '当前没有可同步的账号',
      color: 'warning',
    });
    return;
  }

  try {
    await syncAllAccounts();
  } catch (error: unknown) {
    toast.add({
      title: 'WebDAV 同步失败',
      description: getErrorMessage(error, 'WebDAV 全量同步失败'),
      color: 'error',
    });
  }
};

const formatRestoreAccountLabel = (account: WebDavRestoreAccount) => {
  const roleName = String(account.roleId?.nickName || '').trim();
  const roleId = String(account.roleId?.roleId || '').trim();
  if (roleName && roleId) return `${roleName}(${roleId})`;
  return account.key;
};

const formatRestoreAccountRegion = (account: WebDavRestoreAccount) => {
  const serverName = String(account.roleId?.serverName || '').trim();
  if (serverName) return serverName;
  return (account.provider as string) === 'gryphline' ? '国际服' : '官服';
};

const toggleRestoreKey = (key: string, checked?: boolean) => {
  const nextChecked = typeof checked === 'boolean'
    ? checked
    : !selectedRestoreKeys.value.includes(key);

  if (!nextChecked) {
    selectedRestoreKeys.value = selectedRestoreKeys.value.filter((item) => item !== key);
    return;
  }
  if (!selectedRestoreKeys.value.includes(key)) {
    selectedRestoreKeys.value = [...selectedRestoreKeys.value, key];
  }
};

const onOpenRestoreModal = async () => {
  isOpeningRestore.value = true;
  try {
    const accounts = await listRestoreAccounts();
    remoteAccounts.value = [...accounts].sort((a, b) =>
      String(b.updatedAt || '').localeCompare(String(a.updatedAt || '')),
    );
    selectedRestoreKeys.value = [];
    isRestoreModalOpen.value = true;
  } catch (error: unknown) {
    toast.add({
      title: '读取远端账号失败',
      description: getErrorMessage(error, '无法读取 WebDAV 远端账号列表'),
      color: 'error',
    });
  } finally {
    isOpeningRestore.value = false;
  }
};

const onRestoreSelectedAccounts = async () => {
  isRestoringWebDav.value = true;
  try {
    await restoreAccounts(selectedRestoreKeys.value);
    isRestoreModalOpen.value = false;
    selectedRestoreKeys.value = [];
  } catch (error: unknown) {
    toast.add({
      title: '恢复失败',
      description: getErrorMessage(error, '从 WebDAV 恢复账号失败'),
      color: 'error',
    });
  } finally {
    isRestoringWebDav.value = false;
  }
};

const formatBytes = (bytes: number) => {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
};

const formatDateTime = (value?: string) => {
  const raw = String(value || '').trim();
  if (!raw) return '暂无记录';
  const date = new Date(raw);
  if (Number.isNaN(date.getTime())) return raw;
  return date.toLocaleString('zh-CN', { hour12: false });
};
</script>
