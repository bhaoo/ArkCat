import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  ProxyConfig,
  User,
  WebDavConfig,
  WebDavStateItem,
} from "~/types/gacha";

const createDefaultWebDavConfig = (): WebDavConfig => ({
  baseUrl: "",
  username: "",
  password: "",
  basePath: "/arkcat",
  autoSync: false,
  silentAutoSync: true,
});

const createDefaultProxyConfig = (): ProxyConfig => ({
  mode: "system",
  url: "",
  modules: {
    metadata: true,
    update: true,
  },
});

export const useUserStore = () => {
  const userList = useState<User[]>("global-user-list", () => []);
  const updateSeenVersion = useState<string>("global-update-seen-version", () => "");
  const currentUser = useState<string>("current-uid", () => "none");
  const savabled = useState<boolean>("global-savabled", () => false);
  const webdavConfig = useState<WebDavConfig>("global-webdav-config", createDefaultWebDavConfig);
  const webdavState = useState<Record<string, WebDavStateItem>>("global-webdav-state", () => ({}));
  const proxyConfig = useState<ProxyConfig>("global-proxy-config", createDefaultProxyConfig);

  const getUserKey = (u: User) =>
    u.key ||
    (u.roleId?.roleId && u.roleId.roleId !== u.uid
      ? `${u.uid}_${u.roleId.roleId}`
      : u.uid);

  const shouldShowInAccountSelect = (u: User) => {
    const hasUid = Boolean(String(u.uid || "").trim());
    const hasRoleId = Boolean(String(u.roleId?.roleId || "").trim());
    return !hasUid || hasRoleId;
  };

  const uidList = computed(() =>
    userList.value
      .filter(shouldShowInAccountSelect)
      .map((u) => ({
        label:
          u.roleId?.nickName && u.roleId?.roleId
            ? `${u.roleId.nickName} (${u.roleId.roleId})`
            : u.uid,
        value: getUserKey(u),
      })),
  );

  const colorMode = useColorMode();
  const currentTheme = useState<"system" | "light" | "dark">(
    "global-theme",
    () => "system",
  );

  const loadConfig = async () => {
    savabled.value = false;
    try {
      await usePlatform().detect();
      const config = await invoke<AppConfig>("read_config");
      userList.value = Array.isArray(config.users)
        ? config.users.map((u) => ({
            ...u,
            provider: u.provider || "hypergryph",
            source: u.source || (u.token ? "login" : "log"),
            key: getUserKey(u),
          }))
        : [];

      if (config.currentUser) {
        currentUser.value = config.currentUser;
      }

      const savedTheme = config.theme || "system";
      currentTheme.value = savedTheme;
      colorMode.preference = savedTheme;

      updateSeenVersion.value = config.updateSeenVersion || "";
      webdavConfig.value = {
        ...createDefaultWebDavConfig(),
        ...(config.webdav || {}),
      };
      webdavState.value = config.webdavState || {};
      proxyConfig.value = {
        ...createDefaultProxyConfig(),
        ...(config.proxy || {}),
        modules: {
          ...createDefaultProxyConfig().modules,
          ...(config.proxy?.modules || {}),
        },
      };
    } catch (e) {
      console.error("加载配置失败", e);
      userList.value = [];
      currentTheme.value = "system";
      updateSeenVersion.value = "";
      webdavConfig.value = createDefaultWebDavConfig();
      webdavState.value = {};
      proxyConfig.value = createDefaultProxyConfig();
    } finally {
      savabled.value = true;
    }
  };

  const saveConfig = async (): Promise<boolean> => {
    if (!savabled.value) {
      console.log("当前状态不允许保存配置");
      return false;
    }
    try {
      const rawProxy = toRaw(proxyConfig.value) || createDefaultProxyConfig();
      const configData: AppConfig = {
        users: toRaw(userList.value),
        currentUser: currentUser.value,
        theme: currentTheme.value,
        updateSeenVersion: updateSeenVersion.value || "",
        webdav: {
          ...createDefaultWebDavConfig(),
          ...(toRaw(webdavConfig.value) || {}),
        },
        webdavState: toRaw(webdavState.value) || {},
        proxy: {
          ...createDefaultProxyConfig(),
          ...rawProxy,
          url: String(rawProxy.url || "").trim(),
          modules: {
            ...createDefaultProxyConfig().modules,
            ...(toRaw(rawProxy.modules) || {}),
          },
        },
      };
      await invoke("save_config", { data: configData });
      console.log("配置已同步到硬盘");
      return true;
    } catch (e) {
      console.error("保存配置失败:", e);
      return false;
    }
  };

  watch(currentUser, async (newVal, oldVal) => {
    if (newVal !== oldVal) {
      await saveConfig();
    }
  });

  const setTheme = async (newTheme: "system" | "light" | "dark") => {
    if (currentTheme.value === newTheme) return;

    currentTheme.value = newTheme;
    colorMode.preference = newTheme;

    await saveConfig();
  };

  const setUpdateSeenVersion = async (version: string) => {
    updateSeenVersion.value = String(version || "").trim();
    await saveConfig();
  };

  const addUser = async (newUser: User): Promise<boolean> => {
    const normalized: User = {
      ...newUser,
      provider: newUser.provider || "hypergryph",
      source: newUser.source || (newUser.token ? "login" : "log"),
      key: getUserKey(newUser),
    };
    const index = userList.value.findIndex((u) => getUserKey(u) === normalized.key);
    if (index !== -1) {
      userList.value[index] = normalized;
    } else {
      userList.value.push(normalized);
    }

    return await saveConfig();
  };

  return {
    userList,
    uidList,
    currentUser,
    loadConfig,
    addUser,
    updateSeenVersion,
    setUpdateSeenVersion,
    currentTheme,
    setTheme,
    saveConfig,
    webdavConfig,
    webdavState,
    proxyConfig,
    getUserKey,
  };
};
