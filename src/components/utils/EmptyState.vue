<template>
  <div :class="['empty-state', { 'empty-state-muted': muted }]">
    <div v-if="$slots.icon || icon" class="empty-state-icon">
      <slot name="icon">
        <n-icon :size="64">
          <component :is="icon"/>
        </n-icon>
      </slot>
    </div>
    <h3 v-if="title" class="empty-state-title">{{ title }}</h3>
    <p v-if="description" class="empty-state-description">{{ description }}</p>
    <slot/>
  </div>
</template>

<script lang="ts" setup>
import type { Component } from "vue";

interface Props {
	title?: string;
	description?: string;
	icon?: Component;
	/** Muted = non-actionable state, e.g. "queue is empty" (not a dead end). */
	muted?: boolean;
}

withDefaults(defineProps<Props>(), {
	title: "",
	description: "",
	icon: undefined,
	muted: false,
});
</script>
