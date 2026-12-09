<template>
  <USelect v-model="uid" :items="uidList" placeholder="选择账号" :disabled="uidList.length === 0" />
</template>

<script setup lang="ts">
const uid = defineModel<string>({ required: true });
const { uidList } = useUserStore();

const ensureSelected = () => {
  if (uidList.value.length === 0) {
    uid.value = 'none';
    return;
  }
  const hasValidSelection = uidList.value.some((item) => item.value === uid.value);
  if ((!uid.value || uid.value === 'none' || !hasValidSelection) && uidList.value.length > 0) {
    uid.value = uidList.value[0]!.value;
  }
};

onMounted(() => {
  ensureSelected();
});

watch(uidList, () => {
  ensureSelected();
});
</script>
