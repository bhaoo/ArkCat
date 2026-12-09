export interface UserRole {
  serverId: string;
  serverName: string;
  nickName: string;
  roleId: string;
}

export interface User {
  key?: string;
  uid: string;
  token: string;
  provider?: 'hypergryph';
  roleId?: UserRole;
  channelName?: string;
  isOfficial?: boolean;
  source?: 'login' | 'log' | 'remote';
}

export type ProxyMode = 'system' | 'custom' | 'direct';

export interface ProxyModulesConfig {
  metadata: boolean;
  update: boolean;
}

export interface ProxyConfig {
  mode: ProxyMode;
  url: string;
  modules: ProxyModulesConfig;
}

export interface ProxyTestResult {
  ok: boolean;
  mode: string;
  targetUrl: string;
  statusCode: number | null;
  latencyMs: number | null;
  error: string | null;
}

export interface WebDavConfig {
  baseUrl: string;
  username: string;
  password: string;
  basePath: string;
  autoSync: boolean;
  silentAutoSync: boolean;
}

export interface WebDavStateItem {
  lastLocalHash: string;
  lastRemoteHash: string;
  lastSyncAt: string;
}

export interface WebDavSyncResult {
  accountKey: string;
  status: 'noop' | 'uploaded' | 'downloaded' | 'merged';
  message: string;
  warning?: string;
  localChanged: boolean;
  manifestUpdated: boolean;
  updatedAt: string;
}

export interface WebDavRestoreAccount {
  key: string;
  provider: 'hypergryph';
  uid: string;
  roleId: UserRole;
  updatedAt: string;
}

export interface WebDavRestoreResult {
  restored: string[];
  currentUser?: string;
}

export interface WebDavBatchSyncResult {
  total: number;
  skipped: number;
  failed: Array<{
    accountKey: string;
    message: string;
  }>;
  results: WebDavSyncResult[];
}

export interface AppConfig {
  users: User[];
  currentUser?: string;
  theme?: 'system' | 'light' | 'dark';
  updateSeenVersion?: string;
  webdav?: WebDavConfig;
  webdavState?: Record<string, WebDavStateItem>;
  proxy?: ProxyConfig;
}

export interface AkCharMeta {
  id: string;
  name: string;
  rarity: number;
}

export interface AkPoolMeta {
  poolId: string;
  poolName: string;
  ruleType: string;
  openTime: number;
  endTime: number;
  up6Ids: string[];
  up5Ids: string[];
  limitedCharId?: string | null;
  weightUp6Ids?: string[];
  limitFreeCount?: number | null;
  linkageGuaranteeCount?: number | null;
  linkageGuaranteeLoop?: boolean | null;
}

export interface AkCacheStats {
  avatarCount: number;
  avatarBytes: number;
  dataBytes: number;
  totalBytes: number;
  lastCheckedAt: string;
  lastSyncedAt: string;
  lastError: string;
}

export interface AkGamedataBundle {
  hasLocalData: boolean;
  chars: Record<string, AkCharMeta>;
  pools: Record<string, AkPoolMeta>;
  cacheStats: AkCacheStats;
  warning?: string | null;
}

export interface MetadataCheckUpdateResult {
  hasUpdate: boolean;
  isFirstInit: boolean;
  charsNeedUpdate: boolean;
  poolsNeedUpdate: boolean;
  checkedAt: string;
  warning?: string | null;
}

export interface MetadataSyncCoreResult {
  updated: boolean;
  charsUpdated: boolean;
  poolsUpdated: boolean;
  charCount: number;
  poolCount: number;
  bundle: AkGamedataBundle;
}

export interface AkRawRecord {
  poolId: string;
  poolName: string;
  charId: string;
  charName: string;
  rarity: number;
  isNew: boolean;
  gachaTs: string;
  pos: number;
}

export interface AkPull {
  key: string;
  poolId: string | null;
  poolName: string;
  category?: string;
  charId: string | null;
  charName: string;
  /** 0-5 (5 = 6★) */
  rarity: number;
  isNew: boolean;
  /** 毫秒时间戳 */
  gachaTs: number;
  /** 秒级时间戳 */
  tsSec: number;
  pos: number;
  source: 'api' | 'legacy' | 'import';
}

export interface AkBindingRole {
  uid: string;
  nickName: string;
  channelName: string;
  channelMasterId: number;
  isOfficial: boolean;
  isDefault: boolean;
  isDeleted: boolean;
  isBanned: boolean;
}

export interface AkSession {
  uid: string;
  roleToken: string;
  akCookie: string;
}

export interface PullEvent {
  key: string;
  ts: number;
  order: number;
  /** 1-6 */
  star: number;
  charId: string | null;
  charName: string;
  poolId: string | null;
  poolName: string;
  ruleType: string;
  family: string;
  familyLabel: string;
  isolated: boolean;
  isNew: boolean;
  isUp: boolean | null;
  /** 出该 6★ 时距离上次出 6★ 的抽数（仅 6★ 有值） */
  pityCount?: number;
  /** 该抽在所属卡池内的累计抽数（从 1 开始） */
  poolPull?: number;
}

export interface SixStarHit {
  key: string;
  charId: string | null;
  charName: string;
  ts: number;
  poolId: string | null;
  poolName: string;
  pity: number;
  /** 出该 6★ 时在所属卡池内的累计抽数（从 1 开始） */
  poolPull: number;
  isUp: boolean | null;
  isNew: boolean;
}

export interface FamilyPityState {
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
  avgSixPity: number;
  upSixCount: number;
  offBannerSixCount: number;
  sixStars: SixStarHit[];
  lastPullTs: number;
}
