<template>
  <header class="page-header">
    <slot name="title"/>
    <div class="page-actions">
      <slot name="actions"/>
    </div>
  </header>
  <n-flex :size="24" vertical>
    <slot/>
  </n-flex>
</template>

<script lang="ts" setup>
// TitledPage renders a header row + a vertical content stack.
// - `title` slot: an <h1> element owned by the consuming view.
// - `actions` slot: page-level buttons (e.g. profile switcher, refresh).
// - default slot: the page body.
</script>
