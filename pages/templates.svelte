<script lang="ts">
  import { onMount } from 'svelte'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AppModal from '@/components/ui/AppModal.svelte'
  import ExamSettingsPanel from '@/components/exam/ExamSettingsPanel.svelte'
  import { errorMessage, invoke } from '@/lib/api'
  import { confirm } from '@/stores/confirm.svelte'
  import { toast } from '@/stores/toast.svelte'
  import type { ExamSettings, ExamTemplate } from '@/shared/exam'
  import { createDefaultExamSettings } from '@/shared/defaults'

  let templates = $state<ExamTemplate[]>([])
  let loading = $state(true)
  let modalOpen = $state(false)
  let editingTemplate = $state<ExamTemplate | null>(null)
  let draftName = $state('')
  let draftIsDefault = $state(false)
  let draftSettings = $state<ExamSettings>(createDefaultExamSettings())

  function summarize(template: ExamTemplate): string {
    const s = template.settings
    const orientation = s.page.orientation === 'portrait' ? '直式' : '橫向'
    return `${s.page.size} ${orientation} · ${s.typography.fontFamily} ${s.typography.bodySize}pt · 每行 ${s.layout.optionsPerRow} 選項 · 行距 ${s.typography.lineSpacing}`
  }

  async function load(): Promise<void> {
    loading = true
    try {
      templates = await invoke('templates:list', undefined)
    } catch (error) {
      toast.error('無法載入範本', errorMessage(error))
    } finally {
      loading = false
    }
  }

  function openCreate(): void {
    editingTemplate = null
    draftName = ''
    draftIsDefault = templates.length === 0
    draftSettings = createDefaultExamSettings()
    modalOpen = true
  }

  function openEdit(template: ExamTemplate): void {
    editingTemplate = template
    draftName = template.name
    draftIsDefault = template.isDefault
    draftSettings = JSON.parse(JSON.stringify(template.settings)) as ExamSettings
    modalOpen = true
  }

  async function saveTemplate(): Promise<void> {
    try {
      const payload = {
        name: draftName.trim(),
        settings: draftSettings,
        isDefault: draftIsDefault,
      }
      if (editingTemplate) {
        await invoke('templates:update', { id: editingTemplate.id, data: payload })
        toast.success('範本已更新')
      } else {
        await invoke('templates:create', payload)
        toast.success('範本已建立')
      }
      modalOpen = false
      await load()
    } catch (error) {
      toast.error('儲存範本失敗', errorMessage(error))
    }
  }

  async function duplicate(id: number): Promise<void> {
    try {
      await invoke('templates:duplicate', { id })
      toast.success('範本已複製')
      await load()
    } catch (error) {
      toast.error('複製失敗', errorMessage(error))
    }
  }

  async function setDefault(id: number): Promise<void> {
    try {
      await invoke('templates:set-default', { id })
      await load()
    } catch (error) {
      toast.error('設定預設失敗', errorMessage(error))
    }
  }

  async function remove(template: ExamTemplate): Promise<void> {
    const confirmed = await confirm({
      title: '刪除範本',
      message: `確定要刪除範本「${template.name}」嗎？已建立的考卷不會受影響。`,
      confirmLabel: '刪除',
      danger: true,
    })
    if (!confirmed) return
    try {
      await invoke('templates:delete', { id: template.id })
      toast.success('範本已刪除')
      await load()
    } catch (error) {
      toast.error('刪除失敗', errorMessage(error))
    }
  }

  onMount(() => {
    void load()
  })
</script>

<div class="page">
  <header class="page-header">
    <div>
      <h1 class="page-title">考卷範本</h1>
      <div class="page-subtitle">可重複套用的完整排版設定</div>
    </div>
    <button class="btn btn-primary" onclick={openCreate}>
      <AppIcon name="plus" size={14} /> 建立範本
    </button>
  </header>

  <div class="page-scroll">
    {#if loading}
      <div class="card empty-state">載入範本中…</div>
    {:else if templates.length === 0}
      <div class="card empty-state">
        <div class="empty-state-title">尚無範本</div>
        <div>建立範本後，可在考卷編輯器快速套用相同的版面設定。</div>
      </div>
    {:else}
      <div class="template-grid">
        {#each templates as template (template.id)}
          <div class="card template-card">
            <div class="template-head">
              <span class="template-name">{template.name}</span>
              {#if template.isDefault}
                <span class="badge badge-accent">預設</span>
              {/if}
            </div>
            <div class="template-summary">{summarize(template)}</div>
            <div class="template-actions">
              <button class="btn btn-sm" onclick={() => openEdit(template)}><AppIcon name="edit" size={12} /> 編輯</button>
              <button class="btn btn-sm" onclick={() => void duplicate(template.id)}><AppIcon name="copy" size={12} /> 複製</button>
              {#if !template.isDefault}
                <button class="btn btn-sm" onclick={() => void setDefault(template.id)}>設為預設</button>
              {/if}
              <div class="spacer"></div>
              <button class="btn btn-sm btn-ghost template-delete" title="刪除範本" aria-label="刪除範本" onclick={() => void remove(template)}>
                <AppIcon name="trash" size={12} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <AppModal open={modalOpen} title={editingTemplate ? '編輯範本' : '建立範本'} size="lg" onClose={() => (modalOpen = false)}>
    <div class="template-modal">
      <div class="field">
        <label class="field-label" for="template-name">範本名稱</label>
        <input id="template-name" bind:value={draftName} class="input" placeholder="例如：月考標準版" />
      </div>
      <label class="check"><input bind:checked={draftIsDefault} type="checkbox" /> 設為預設範本</label>
      <ExamSettingsPanel bind:settings={draftSettings} />
    </div>
    {#snippet footer()}
      <button class="btn" onclick={() => (modalOpen = false)}>取消</button>
      <button class="btn btn-primary" disabled={!draftName.trim()} onclick={() => void saveTemplate()}>
        {editingTemplate ? '儲存變更' : '建立範本'}
      </button>
    {/snippet}
  </AppModal>
</div>

<style>
  .template-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 12px;
  }

  .template-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 14px;
  }

  .template-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .template-name {
    font-size: 14px;
    font-weight: 650;
  }

  .template-summary {
    flex: 1;
    font-size: 12px;
    color: var(--ink-3);
    min-height: 32px;
  }

  .template-actions {
    display: flex;
    gap: 4px;
    align-items: center;
    flex-wrap: wrap;
  }

  .template-delete:hover {
    color: var(--danger);
    background: var(--danger-soft);
  }

  .template-modal {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .check {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12.5px;
    cursor: pointer;
  }
</style>
