import { invoke } from '@tauri-apps/api/core';
import type {
  AkCacheStats,
  AkGamedataBundle,
  MetadataCheckUpdateResult,
  MetadataSyncCoreResult,
} from '~/types/gacha';

const getErrorMessage = (error: unknown, fallback: string) => {
  if (typeof error === 'string' && error.trim()) return error.trim();
  if (error instanceof Error && error.message.trim()) return error.message.trim();
  if (error && typeof error === 'object') {
    const msg = Reflect.get(error, 'message');
    if (typeof msg === 'string' && msg.trim()) return msg.trim();
  }
  return fallback;
};

export const useMetadata = () => {
  const toast = useToast();
  const { isWindows, detect: detectPlatform } = usePlatform();

  const gamedata = useState<AkGamedataBundle | null>('ak-gamedata-bundle', () => null);
  const isChecking = useState<boolean>('ak-metadata-checking', () => false);
  const isSyncing = useState<boolean>('ak-metadata-syncing', () => false);
  const lastError = useState<string>('ak-gamedata-error', () => '');
  const startupChecked = useState<boolean>('ak-metadata-startup-checked', () => false);
  const failedAvatars = useState<Record<string, boolean>>('ak-failed-avatars', () => ({}));

  const isLoading = computed(() => isChecking.value || isSyncing.value);

  const assetOrigin = computed(() =>
    isWindows.value ? 'http://arkcat.localhost' : 'arkcat://localhost',
  );

  const loadLocalMetadata = async (): Promise<AkGamedataBundle | null> => {
    try {
      await detectPlatform();
      const bundle = await invoke<AkGamedataBundle>('metadata_load_local');
      gamedata.value = bundle;
      lastError.value = bundle.warning || '';
      return bundle;
    } catch (e) {
      lastError.value = getErrorMessage(e, '加载本地元数据失败');
      return gamedata.value;
    }
  };

  const refreshCacheStats = async (): Promise<AkCacheStats | null> => {
    try {
      const stats = await invoke<AkCacheStats>('metadata_cache_stats');
      if (gamedata.value) {
        gamedata.value = { ...gamedata.value, cacheStats: stats };
      }
      return stats;
    } catch {
      return null;
    }
  };

  const checkUpdate = async (): Promise<MetadataCheckUpdateResult> => {
    isChecking.value = true;
    try {
      const result = await invoke<MetadataCheckUpdateResult>('metadata_check_update');
      lastError.value = result.warning || '';
      await refreshCacheStats();
      return result;
    } catch (e) {
      lastError.value = getErrorMessage(e, '检查元数据更新失败');
      await refreshCacheStats();
      throw e;
    } finally {
      isChecking.value = false;
    }
  };

  const syncCore = async (options?: {
    force?: boolean;
    charsNeedUpdate?: boolean;
    poolsNeedUpdate?: boolean;
  }): Promise<MetadataSyncCoreResult> => {
    isSyncing.value = true;
    try {
      await detectPlatform();
      const result = await invoke<MetadataSyncCoreResult>('metadata_sync_core', {
        force: options?.force,
        charsNeedUpdate: options?.charsNeedUpdate,
        poolsNeedUpdate: options?.poolsNeedUpdate,
      });
      gamedata.value = result.bundle;
      lastError.value = result.bundle.warning || '';
      failedAvatars.value = {};
      return result;
    } catch (e) {
      lastError.value = getErrorMessage(e, '同步远端元数据失败');
      await refreshCacheStats();
      throw e;
    } finally {
      isSyncing.value = false;
    }
  };

  const checkAndSyncOnStartup = async () => {
    if (startupChecked.value) return;
    startupChecked.value = true;

    await loadLocalMetadata();

    let checkRes: MetadataCheckUpdateResult;
    try {
      checkRes = await checkUpdate();
    } catch (err) {
      console.warn('[metadata] 启动检查元数据更新失败（将使用本地缓存）:', err);
      await loadLocalMetadata();
      return;
    }

    if (!checkRes.hasUpdate) {
      return;
    }

    const updatingToast = toast.add({
      title: '检测到资源更新',
      description: '正在从远端拉取并清洗元数据...',
      icon: 'i-lucide-refresh-cw',
      color: 'primary',
      duration: 0,
    });

    try {
      const syncRes = await syncCore({
        charsNeedUpdate: checkRes.charsNeedUpdate,
        poolsNeedUpdate: checkRes.poolsNeedUpdate,
      });
      toast.remove(updatingToast.id);
      const detailParts: string[] = [];
      if (syncRes.charsUpdated) detailParts.push(`干员 ${syncRes.charCount} 位`);
      if (syncRes.poolsUpdated) detailParts.push(`卡池 ${syncRes.poolCount} 个`);
      toast.add({
        title: '元数据已更新',
        description:
          detailParts.length > 0
            ? detailParts.join(' · ')
            : `干员 ${syncRes.charCount} 位 · 卡池 ${syncRes.poolCount} 个`,
        icon: 'i-lucide-badge-check',
        color: 'success',
      });
    } catch (err) {
      toast.remove(updatingToast.id);
      await loadLocalMetadata();
      toast.add({
        title: '元数据更新失败',
        description: getErrorMessage(err, '拉取远端元数据失败，请稍后在设置页重试'),
        icon: 'i-lucide-triangle-alert',
        color: 'error',
      });
    }
  };

  const manualCheckAndSync = async () => {
    const checkRes = await checkUpdate();
    if (!checkRes.hasUpdate) {
      toast.add({
        title: '元数据已是最新',
        description: `当前已加载 ${Object.keys(gamedata.value?.chars ?? {}).length} 位干员、${Object.keys(gamedata.value?.pools ?? {}).length} 个卡池`,
        icon: 'i-lucide-badge-check',
        color: 'success',
      });
      return { updated: false, checkRes };
    }

    const updatingToast = toast.add({
      title: '检测到资源更新',
      description: '正在从远端拉取并清洗元数据...',
      icon: 'i-lucide-refresh-cw',
      color: 'primary',
      duration: 0,
    });

    try {
      const syncRes = await syncCore({
        charsNeedUpdate: checkRes.charsNeedUpdate,
        poolsNeedUpdate: checkRes.poolsNeedUpdate,
      });
      toast.remove(updatingToast.id);
      toast.add({
        title: '元数据已更新',
        description: `干员 ${syncRes.charCount} 位 · 卡池 ${syncRes.poolCount} 个`,
        icon: 'i-lucide-badge-check',
        color: 'success',
      });
      return { updated: true, checkRes, syncRes };
    } catch (err) {
      toast.remove(updatingToast.id);
      await loadLocalMetadata();
      throw err;
    }
  };

  const forceRefreshMetadata = async () => {
    const syncRes = await syncCore({ force: true });
    toast.add({
      title: '元数据已重新拉取',
      description: `干员 ${syncRes.charCount} 位 · 卡池 ${syncRes.poolCount} 个`,
      icon: 'i-lucide-badge-check',
      color: 'success',
    });
    return syncRes;
  };

  const clearImageCache = async () => {
    const stats = await invoke<AkCacheStats>('metadata_clear_image_cache');
    failedAvatars.value = {};
    if (gamedata.value) {
      gamedata.value = { ...gamedata.value, cacheStats: stats };
    }
    return stats;
  };

  const getCharAvatarUrl = (charId?: string | null): string => {
    const id = String(charId || '').trim();
    if (!id || !id.startsWith('char_') || failedAvatars.value[id]) return '';
    return `${assetOrigin.value}/arknights/images/character/icon/${encodeURIComponent(id)}`;
  };

  const markAvatarFailed = (charId?: string | null) => {
    const id = String(charId || '').trim();
    if (!id || failedAvatars.value[id]) return;
    failedAvatars.value = { ...failedAvatars.value, [id]: true };
  };

  return {
    gamedata,
    isLoading,
    isChecking,
    isSyncing,
    lastError,
    loadLocalMetadata,
    checkUpdate,
    syncCore,
    checkAndSyncOnStartup,
    manualCheckAndSync,
    forceRefreshMetadata,
    refreshCacheStats,
    clearImageCache,
    getCharAvatarUrl,
    markAvatarFailed,
  };
};
