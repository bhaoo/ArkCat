<template>
  <UModal v-model:open="isOpen" title="添加账号">
    <UButton icon="i-lucide-user-round-plus" size="md" color="neutral" variant="outline" />

    <template #body>
      <div class="flex flex-col gap-4 p-2">
        <div class="flex flex-col items-center justify-center border-b border-gray-100 pb-5 dark:border-gray-800">
          <UButton
            size="xl"
            color="neutral"
            variant="outline"
            class="w-full justify-center"
            icon="i-heroicons-globe-alt"
            :loading="isLoggingIn"
            :disabled="isProcessing"
            @click="handleWebLogin"
          >
            {{ isLoggingIn ? '正在监听登录...' : '打开官网登录并自动获取' }}
          </UButton>
          <p class="mt-2 text-xs text-gray-400">
            推荐使用。将在应用内打开鹰角官网，登录后自动抓取 Token。
          </p>
        </div>

        <div class="space-y-3">
          <p class="text-sm font-bold text-gray-700 dark:text-gray-200">手动输入 Token</p>
          <div class="flex gap-2">
            <UInput
              v-model="token"
              placeholder="请粘贴 Token"
              class="flex-1"
              :disabled="isProcessing"
            />
            <UButton
              :loading="isProcessing"
              :disabled="!token.trim() || isProcessing"
              @click="handleManualAdd"
            >
              确定
            </UButton>
          </div>
          <p class="text-xs text-gray-400">
            * 选择手动输入 Token 时，请先在鹰角网络<ULink @click="open('https://user.hypergryph.com/')" class="text-primary">官网</ULink>登录账号后，通过<ULink @click="open('https://web-api.hypergryph.com/account/info/hg')" class="text-primary">接口</ULink>获取token。
          </p>
        </div>
      </div>
    </template>
  </UModal>
</template>

<script setup lang="ts">
import { openUrl } from '@tauri-apps/plugin-opener';

const emit = defineEmits<{
  (e: 'success', accountKey: string): void;
}>();

const toast = useToast();
const { bindRolesFromToken, addBoundRole } = useAkGacha();
const { scheduleAutoSync } = useWebDav();

const isOpen = ref(false);
const isLoggingIn = ref(false);
const isProcessing = ref(false);
const token = ref('');

const open = async (url: string) => {
  try {
    await openUrl(url);
  } catch (error) {
    console.error(error);
  }
};

const handleWebLogin = async () => {
  if (isLoggingIn.value) return;
  isLoggingIn.value = true;
  token.value = '';

  try {
    const gotToken = await openLoginWindow('hypergryph');
    if (gotToken) {
      token.value = gotToken;
      await processSave(gotToken);
    }
  } catch (error) {
    console.warn('登录失败', error);
    toast.add({ title: '错误', description: '无法打开登录窗口', color: 'error' });
  } finally {
    isLoggingIn.value = false;
  }
};

const handleManualAdd = async () => {
  const raw = token.value.trim();
  if (!raw) return;
  await processSave(raw);
};

const processSave = async (loginToken: string) => {
  isProcessing.value = true;
  try {
    const roles = await bindRolesFromToken(loginToken);
    let firstKey = '';
    for (const role of roles) {
      const key = await addBoundRole(loginToken, role);
      if (!firstKey) firstKey = key;
      scheduleAutoSync(key);
    }

    toast.add({
      title: '添加成功',
      description: `已添加 ${roles.length} 个角色`,
      color: 'success',
    });
    isOpen.value = false;
    token.value = '';
    if (firstKey) {
      emit('success', firstKey);
    }
  } catch (err) {
    toast.add({
      title: '识别失败',
      description: err instanceof Error ? err.message : '无法获取角色信息，Token 可能已失效',
      color: 'error',
    });
  } finally {
    isProcessing.value = false;
  }
};
</script>
