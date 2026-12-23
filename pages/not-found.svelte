<script lang="ts">
  import { router } from '@/router.svelte'
</script>

<div class="page">
  <div class="page-scroll">
    <div class="card empty-state">
      <div class="empty-state-title">找不到這個頁面</div>
      <div>路徑「{router.path}」不存在，可能已移動或刪除。</div>
      <button class="btn" onclick={() => void router.navigate('/')}>回到首頁</button>
    </div>
  </div>
</div>
