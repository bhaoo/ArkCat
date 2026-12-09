import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { downloadDir, join } from '@tauri-apps/api/path';
import { BaseDirectory, writeFile } from '@tauri-apps/plugin-fs';
import type {
  AkBindingRole,
  AkPull,
  PullEvent,
  User,
} from '~/types/gacha';
import {
  fetchAkCategories,
  fetchAkHistoryPage,
  fetchBindingList,
  fetchU8Token,
  grantOAuthToken,
  roleLogin,
  type AkHistoryPage,
} from './akApi';
import {
  mergeAkPulls,
  parseImportJson,
  rawToAkPull,
} from '~/utils/arknights/mergeAndImport';
import {
  calculateAkStats,
  normalizeAkPulls,
  type AkStatsSummary,
} from '~/utils/arknights/poolRules';

const MAX_PAGE_RETRY = 3;

const pad2 = (n: number) => String(n).padStart(2, '0');

const formatFileStamp = (d: Date) =>
  `${d.getFullYear()}${pad2(d.getMonth() + 1)}${pad2(d.getDate())}_${pad2(d.getHours())}${pad2(d.getMinutes())}${pad2(d.getSeconds())}`;

const sanitizeFilenamePart = (value: string) =>
  value
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_')
    .replace(/\s+/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 48) || 'arknights';

const delay = (min: number, max: number) => {
  const ms = Math.floor(Math.random() * (max - min + 1) + min);
  return new Promise((resolve) => setTimeout(resolve, ms));
};

export const useAkGacha = () => {
  const toast = useToast();
  const { userList, currentUser, getUserKey, addUser, loadConfig, saveConfig } = useUserStore();
  const { gamedata, loadLocalMetadata, syncCore } = useMetadata();
  const { scheduleAutoSync } = useWebDav();

  const recordsByAccount = useState<Record<string, Record<string, AkPull>>>(
    'ak-records-by-account',
    () => ({}),
  );
  const isSyncing = useState<boolean>('ak-syncing', () => false);
  const isExportingJson = useState<boolean>('ak-json-exporting', () => false);
  const syncProgress = useState<{ categoryName: string; page: number }>(
    'ak-sync-progress',
    () => ({ categoryName: '', page: 0 }),
  );

  const currentAccount = computed<User | null>(() => {
    const key = currentUser.value;
    if (!key || key === 'none') return null;
    return userList.value.find((u) => getUserKey(u) === key) ?? null;
  });

  const currentRecordsMap = computed<Record<string, AkPull>>(() => {
    const key = currentUser.value;
    if (!key || key === 'none') return {};
    return recordsByAccount.value[key] ?? {};
  });

  const events = computed<PullEvent[]>(() => {
    const pulls = Object.values(currentRecordsMap.value);
    return normalizeAkPulls(pulls, gamedata.value);
  });

  const stats = computed<AkStatsSummary>(() => calculateAkStats(events.value));

  const loadAccountRecords = async (accountKey: string) => {
    if (!accountKey || accountKey === 'none') return;
    try {
      const res = await invoke<{ records?: Record<string, AkPull> }>('read_ak_records', {
        accountKey,
      });
      recordsByAccount.value = {
        ...recordsByAccount.value,
        [accountKey]: res?.records && typeof res.records === 'object' ? res.records : {},
      };
    } catch (e) {
      console.error('[loadAccountRecords]', e);
    }
  };

  const saveAccountRecords = async (
    accountKey: string,
    records: Record<string, AkPull>,
  ) => {
    await invoke('save_ak_records', {
      accountKey,
      data: {
        updatedAt: new Date().toISOString(),
        records,
      },
    });
    recordsByAccount.value = {
      ...recordsByAccount.value,
      [accountKey]: records,
    };
  };

  const initializeApp = async () => {
    await loadConfig();
    await loadLocalMetadata();
    if (currentUser.value && currentUser.value !== 'none') {
      await loadAccountRecords(currentUser.value);
    }
  };

  const bindRolesFromToken = async (accountToken: string): Promise<AkBindingRole[]> => {
    const oauth = await grantOAuthToken(accountToken);
    const roles = await fetchBindingList(oauth);
    if (roles.length === 0) {
      throw new Error('该鹰角通行证下未找到绑定的明日方舟角色');
    }
    return roles;
  };

  const addBoundRole = async (accountToken: string, role: AkBindingRole): Promise<string> => {
    const key = role.uid;
    const user: User = {
      key,
      uid: role.uid,
      token: accountToken.trim(),
      provider: 'hypergryph',
      channelName: role.channelName,
      isOfficial: role.isOfficial,
      source: 'login',
      roleId: {
        roleId: role.uid,
        nickName: role.nickName,
        serverId: role.isOfficial ? '1' : '2',
        serverName: role.channelName,
      },
    };
    await addUser(user);
    currentUser.value = key;
    await saveConfig();
    await loadAccountRecords(key);
    return key;
  };

  const syncAccount = async (accountKey?: string, full = false) => {
    const key = accountKey || currentUser.value;
    if (!key || key === 'none') {
      toast.add({ title: '请先选择或添加账号', color: 'warning' });
      return;
    }
    const user = userList.value.find((u) => getUserKey(u) === key);
    if (!user?.token) {
      toast.add({ title: '账号缺少登录凭证，请重新登录', color: 'error' });
      return;
    }
    if (isSyncing.value) return;

    isSyncing.value = true;
    syncProgress.value = { categoryName: '', page: 0 };
    toast.add({
      title: full ? '全量同步开始' : '同步开始',
      description: full
        ? '将全量获取近 90 天寻访记录（耗时较长），用于补齐本地缺失的记录。'
        : '正在获取寻访记录...',
    });

    try {
      if (!gamedata.value?.hasLocalData) {
        await loadLocalMetadata();
      }
      const oauth = await grantOAuthToken(user.token);
      const u8 = await fetchU8Token(oauth, user.uid);
      const session = await roleLogin(user.uid, u8);

      const categories = await fetchAkCategories(session);

      const existingMap = recordsByAccount.value[key] ?? {};
      const existingKeys = new Set(Object.keys(existingMap));
      const collected: AkPull[] = [];
      let fetchedCount = 0;
      const actionLabel = full ? '全量同步' : '同步';
      const categoryResults: Array<{
        name: string;
        failed: boolean;
        successfulPages: number;
        failureReason?: string;
      }> = [];

      for (const cate of categories) {
        let cursor: { pos: number; gachaTs: string } | undefined;
        let cateFailed = false;
        let successfulPages = 0;
        let cateFailureReason = '';

        for (let page = 1; ; page++) {
          syncProgress.value = { categoryName: cate.name, page };

          let res: AkHistoryPage | null = null;
          for (let attempt = 1; attempt <= MAX_PAGE_RETRY; attempt++) {
            try {
              res = await fetchAkHistoryPage(session, cate.id, cursor, 50);
              break;
            } catch (err) {
              const msg = err instanceof Error ? err.message : String(err || '分页获取失败');
              console.error(
                `[useAkGacha] 拉取「${cate.name}」第 ${page} 页失败 (${attempt}/${MAX_PAGE_RETRY}):`,
                err,
              );
              if (attempt >= MAX_PAGE_RETRY) {
                cateFailed = true;
                cateFailureReason = msg;
                toast.add({
                  title: `${actionLabel}中出现分页失败`,
                  description: `「${cate.name}」第 ${page} 页重试 ${MAX_PAGE_RETRY} 次后仍失败。原因：${msg}`,
                  color: 'warning',
                });
              } else {
                await delay(500, 900);
              }
            }
          }

          if (!res) break;
          successfulPages++;
          fetchedCount += res.list.length;
          const pagePulls = res.list.map((raw) => rawToAkPull(raw, cate.id));
          const fresh = pagePulls.filter((p) => !existingKeys.has(p.key));
          for (const p of fresh) existingKeys.add(p.key);

          collected.push(...(full ? pagePulls : fresh));
          if (!full && fresh.length < pagePulls.length) break;
          const last = res.list.at(-1);
          if (!res.hasMore || !last) break;
          cursor = { pos: last.pos, gachaTs: last.gachaTs };
          await delay(500, 1000);
        }

        categoryResults.push({
          name: cate.name,
          failed: cateFailed,
          successfulPages,
          failureReason: cateFailureReason || undefined,
        });
      }

      const failedCategories = categoryResults.filter((c) => c.failed);
      const hasAnySucceededPage = categoryResults.some((c) => c.successfulPages > 0);
      const allFailed = failedCategories.length > 0 && !hasAnySucceededPage;

      let added = 0;
      let replacedLegacy = 0;
      if (collected.length > 0) {
        const mergedRes = mergeAkPulls(existingMap, collected);
        added = mergedRes.added;
        replacedLegacy = mergedRes.replacedLegacy;
        await saveAccountRecords(key, mergedRes.merged);

        // 若发现未收录的新卡池，后台刷新一次元数据
        const pools = gamedata.value?.pools ?? {};
        const hasUnknownPool = collected.some((p) => p.poolId && !pools[p.poolId]);
        if (hasUnknownPool) {
          void syncCore({ poolsNeedUpdate: true }).catch(console.warn);
        }

        if (added > 0 || replacedLegacy > 0) {
          scheduleAutoSync(key);
        }
      }

      const summaryText = `拉取 ${fetchedCount} 条，新增 ${added} 条${replacedLegacy > 0 ? `，升级替换旧版 ${replacedLegacy} 条` : ''}`;
      if (failedCategories.length === 0) {
        toast.add({
          title: `${actionLabel}完成`,
          description: summaryText,
          color: 'success',
        });
      } else {
        const failedNames = failedCategories.map((c) => c.name).join('、');
        const reasons = Array.from(
          new Set(failedCategories.map((c) => c.failureReason).filter(Boolean)),
        ).join('；');
        toast.add({
          title: allFailed ? `${actionLabel}全部失败` : `${actionLabel}部分失败`,
          description: `${summaryText}；失败分类：${failedNames}${reasons ? `；原因：${reasons}` : ''}`,
          color: allFailed ? 'error' : 'warning',
        });
      }
    } catch (e) {
      toast.add({
        title: '同步失败',
        description: e instanceof Error ? e.message : String(e),
        color: 'error',
      });
    } finally {
      isSyncing.value = false;
      syncProgress.value = { categoryName: '', page: 0 };
    }
  };

  const importJsonText = async (rawText: string) => {
    const key = currentUser.value;
    if (!key || key === 'none') {
      throw new Error('请先选择或创建一个账号再导入');
    }
    if (!gamedata.value?.hasLocalData) {
      await loadLocalMetadata();
    }
    const parsed = parseImportJson(rawText, gamedata.value);
    const incoming = parsed.accounts.flatMap((a) => a.pulls);
    const existingMap = recordsByAccount.value[key] ?? {};
    const { merged, added, replacedLegacy } = mergeAkPulls(existingMap, incoming);
    await saveAccountRecords(key, merged);
    scheduleAutoSync(key);
    return {
      format: parsed.format,
      totalParsed: incoming.length,
      added,
      replacedLegacy,
    };
  };

  const buildExportJson = async () => {
    const acc = currentAccount.value;
    const appVersion = await getVersion();
    const list = Object.values(currentRecordsMap.value)
      .sort((a, b) => a.gachaTs - b.gachaTs || a.pos - b.pos)
      .map((p) => ({
        poolId: p.poolId,
        poolName: p.poolName,
        charId: p.charId,
        charName: p.charName,
        rarity: p.rarity,
        isNew: p.isNew,
        gachaTs: String(p.gachaTs),
        pos: p.pos,
        category: p.category,
        source: p.source,
      }));

    return {
      info: {
        export_app: 'ArkCat',
        export_app_version: appVersion,
        export_timestamp: Math.floor(Date.now() / 1000),
        version: 'v2.0',
      },
      arknights: [
        {
          uid: acc?.uid ?? '',
          nickName: acc?.roleId?.nickName ?? acc?.uid ?? '',
          channelName: acc?.channelName ?? acc?.roleId?.serverName ?? '',
          timezone: 8,
          lang: 'zh-cn',
          list,
        },
      ],
    };
  };

  const exportAccountJson = async () => {
    if (Object.keys(currentRecordsMap.value).length === 0) {
      throw new Error('暂无可导出的抽卡记录');
    }
    if (isExportingJson.value) {
      throw new Error('正在导出中，请稍候');
    }

    isExportingJson.value = true;
    try {
      const payload = await buildExportJson();
      const count = payload.arknights[0]?.list.length ?? 0;
      const rawLabel =
        currentAccount.value?.roleId?.nickName ||
        currentAccount.value?.uid ||
        'arknights';
      const label = sanitizeFilenamePart(String(rawLabel).trim());
      const fileName = `ArkCat_${label}_${formatFileStamp(new Date())}.json`;
      const bytes = new TextEncoder().encode(JSON.stringify(payload, null, 2));

      await writeFile(fileName, bytes, {
        baseDir: BaseDirectory.Download,
      });

      const basePath = await downloadDir();
      const filePath = await join(basePath, fileName);

      return {
        fileName,
        filePath,
        count,
      };
    } finally {
      isExportingJson.value = false;
    }
  };

  return {
    currentAccount,
    currentRecordsMap,
    events,
    stats,
    isSyncing,
    isExportingJson,
    syncProgress,
    initializeApp,
    loadAccountRecords,
    bindRolesFromToken,
    addBoundRole,
    syncAccount,
    importJsonText,
    buildExportJson,
    exportAccountJson,
  };
};
