import { invoke } from "@tauri-apps/api/core";

export type AppPlatform = "windows" | "macos" | "linux" | "unknown";

const normalizePlatform = (raw: string | null | undefined): AppPlatform => {
  const v = String(raw ?? "")
    .trim()
    .toLowerCase();
  if (v === "windows" || v === "win32") return "windows";
  if (v === "macos" || v === "darwin" || v === "mac") return "macos";
  if (v === "linux") return "linux";
  return "unknown";
};

export const usePlatform = () => {
  const platform = useState<AppPlatform>("app-platform", () => "unknown");
  const ready = useState<boolean>("app-platform-ready", () => false);

  const isWindows = computed(() => platform.value === "windows");

  const detect = async (): Promise<AppPlatform> => {
    if (ready.value) return platform.value;
    const os = await invoke<string>("get_os");
    platform.value = normalizePlatform(os);
    ready.value = true;
    return platform.value;
  };

  return { platform, isWindows, detect };
};

