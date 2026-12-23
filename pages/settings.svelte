<script lang="ts">
  import { onMount } from 'svelte'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AppModal from '@/components/ui/AppModal.svelte'
  import { errorMessage, invoke, tryInvoke } from '@/lib/api'
  import { confirm } from '@/stores/confirm.svelte'
  import { toast } from '@/stores/toast.svelte'
  import { router } from '@/router.svelte'
  import type { AppInfo, BackupInfo, OcrModelInfo, Subject, Tag } from '@/shared/entities'
  import type { LegacyStatus, QuestionExportFile } from '@/shared/ipc'
  import type { QuestionInput } from '@/shared/question'
  import { legacyQuestionContent } from '@/shared/content'

  let info = $state<AppInfo | null>(null)
  let ocrModels = $state<OcrModelInfo[]>([])
  let backups = $state<BackupInfo[]>([])
  let legacy = $state<LegacyStatus | null>(null)
  let taxonomy = $state<{ subjects: Subject[]; tags: Tag[] }>({ subjects: [], tags: [] })
  let showBackups = $state(false)

  let newSubject = $state('')
  let newTag = $state('')

  type RenameKind = 'subject' | 'tag'
  let renameDialog = $state<{ open: boolean; kind: RenameKind; id: number; value: string; title: string }>({
    open: false,
    kind: 'subject',
    id: 0,
    value: '',
    title: '',
  })

  function openRename(kind: RenameKind, id: number, current: string): void {
    const titles: Record<RenameKind, string> = { subject: '重新命名科目', tag: '重新命名標籤' }
    renameDialog = { open: true, kind, id, value: current, title: titles[kind] }
  }

  async function submitRename(): Promise<void> {
    const { kind, id, value } = renameDialog
    const name = value.trim()
    if (!name) return
    try {
      if (kind === 'subject') await invoke('taxonomy:rename-subject', { id, name })
      else await invoke('taxonomy:rename-tag', { id, name })
      taxonomy = await invoke('taxonomy:list', undefined)
      renameDialog = { ...renameDialog, open: false }
      toast.success('名稱已更新')
    } catch (error) {
      toast.error('重新命名失敗', errorMessage(error))
    }
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
    if (bytes < 1024 * 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`
    return `${(bytes / 1024 / 1024 / 1024).toFixed(2)} GB`
  }

  function formatDateTime(iso: string): string {
    try {
      return new Date(iso).toLocaleString('zh-TW', { dateStyle: 'medium', timeStyle: 'short' })
    } catch {
      return iso
    }
  }

  function baseName(filePath: string): string {
    const parts = filePath.split(/[\\/]/)
    return parts[parts.length - 1] ?? filePath
  }

  async function loadAll(): Promise<void> {
    info = await tryInvoke('app:info', undefined)
    ocrModels = (await tryInvoke('ocr:models', undefined)) ?? []
    backups = (await tryInvoke('backup:list', undefined)) ?? []
    legacy = await tryInvoke('backup:legacy-status', undefined)
    taxonomy = (await tryInvoke('taxonomy:list', undefined)) ?? taxonomy
  }

  async function importModelPack(): Promise<void> {
    try {
      const model = await invoke('ocr:import-model-pack', undefined)
      if (model) {
        toast.success(`已匯入模型 ${model.name}`)
        ocrModels = await invoke('ocr:models', undefined)
      }
    } catch (error) {
      toast.error('匯入模型失敗', errorMessage(error))
    }
  }

  async function verifyModel(id: string): Promise<void> {
    try {
      const result = await invoke('ocr:verify-model', { id })
      if (result.ok) toast.success('模型檔案檢查通過')
      else toast.error('模型檔案有問題', result.problems.join('、'))
    } catch (error) {
      toast.error('檢查失敗', errorMessage(error))
    }
  }

  async function createBackup(): Promise<void> {
    try {
      const backup = await invoke('backup:create', undefined)
      if (backup) {
        toast.success('備份已建立')
        await refreshBackups()
        showBackups = true
      }
    } catch (error) {
      toast.error('備份失敗', errorMessage(error))
    }
  }

  async function refreshBackups(): Promise<void> {
    backups = (await tryInvoke('backup:list', undefined)) ?? []
  }

  async function restoreBackup(backupPath: string): Promise<void> {
    const confirmed = await confirm({
      title: '還原這份備份？',
      message: '目前的題庫、考卷與範本會被這份備份取代，軟體也會重新啟動。還原前會自動保留目前資料。要繼續嗎？',
      confirmLabel: '還原並重新啟動',
      danger: true,
    })
    if (!confirmed) return
    try {
      await invoke('backup:restore', { path: backupPath })
    } catch (error) {
      toast.error('還原失敗', errorMessage(error))
    }
  }

  async function exportQuestions(): Promise<void> {
    try {
      const questions = await invoke('questions:export-all', undefined)
      const file: QuestionExportFile = {
        format: 'examify-questions',
        version: 1,
        exportedAt: new Date().toISOString(),
        questions: questions.map((question) => ({
          type: question.type,
          stem: question.stem,
          options: question.options,
          answer: question.answer,
          explanation: question.explanation,
          tags: question.tags,
          subjectId: question.subjectId,
          legacyId: question.legacyId,
        })),
      }
      const data = new TextEncoder().encode(JSON.stringify(file, null, 2))
      const saved = await invoke('files:save', {
        defaultName: `quiz-questions-${new Date().toISOString().slice(0, 10)}.json`,
        filters: [{ name: 'JSON', extensions: ['json'] }],
        data,
      })
      if (saved) toast.success('題庫已匯出')
    } catch (error) {
      toast.error('匯出失敗', errorMessage(error))
    }
  }

  interface ImportedQuestionLike {
    type?: unknown
    stem?: unknown
    options?: unknown[]
    answer?: unknown
    tags?: unknown[]
    isMath?: boolean
    question?: string
  }

  async function importQuestions(): Promise<void> {
    try {
      const payload = await invoke('files:open-json', undefined)
      if (!payload) return
      const text = new TextDecoder().decode(payload.data)
      const parsed: unknown = JSON.parse(text)
      const entries: ImportedQuestionLike[] = Array.isArray(parsed)
        ? (parsed as ImportedQuestionLike[])
        : ((parsed as { questions?: ImportedQuestionLike[] }).questions ?? [])

      const questions: QuestionInput[] = []
      for (const entry of entries) {
        if (entry.type && entry.stem && entry.answer) {
          questions.push({
            type: entry.type as QuestionInput['type'],
            stem: entry.stem as QuestionInput['stem'],
            options: Array.isArray(entry.options) ? (entry.options as QuestionInput['options']) : [],
            answer: entry.answer as QuestionInput['answer'],
            explanation: null,
            tags: Array.isArray(entry.tags) ? entry.tags.filter((tag): tag is string => typeof tag === 'string') : [],
            subjectId: null,
          })
        } else if (typeof entry.question === 'string') {
          const optionTexts = Array.isArray(entry.options) ? entry.options.filter((option): option is string => typeof option === 'string') : []
          const options = optionTexts.map((optionText) => ({
            id: crypto.randomUUID(),
            content: legacyQuestionContent(optionText, Boolean(entry.isMath)),
          }))
          questions.push({
            type: options.length > 0 ? 'multiple_choice' : 'fill_blank',
            stem: legacyQuestionContent(entry.question, Boolean(entry.isMath)),
            options,
            answer: { kind: 'text', value: typeof entry.answer === 'string' ? entry.answer : String(entry.answer ?? '') },
            explanation: null,
            tags: Array.isArray(entry.tags) ? entry.tags.filter((tag): tag is string => typeof tag === 'string') : [],
            subjectId: null,
          })
        }
      }

      if (questions.length === 0) {
        toast.warning('檔案中沒有可匯入的題目')
        return
      }
      const result = await invoke('questions:import', { questions })
      toast.success(`已匯入 ${result.imported} 道題目`)
    } catch (error) {
      toast.error('匯入失敗', errorMessage(error))
    }
  }

  async function importLegacy(): Promise<void> {
    try {
      const result = await invoke('backup:import-legacy', { path: null })
      toast.success(`舊版資料匯入完成：新增 ${result.migrated} 題、略過 ${result.skipped} 題`)
      legacy = await tryInvoke('backup:legacy-status', undefined)
    } catch (error) {
      toast.error('匯入舊版資料庫失敗', errorMessage(error))
    }
  }

  async function addSubject(): Promise<void> {
    const name = newSubject.trim()
    if (!name) return
    try {
      await invoke('taxonomy:create-subject', { name })
      newSubject = ''
      taxonomy = await invoke('taxonomy:list', undefined)
    } catch (error) {
      toast.error('建立科目失敗', errorMessage(error))
    }
  }

  async function addTag(): Promise<void> {
    const name = newTag.trim()
    if (!name) return
    try {
      await invoke('taxonomy:create-tag', { name })
      newTag = ''
      taxonomy = await invoke('taxonomy:list', undefined)
    } catch (error) {
      toast.error('建立標籤失敗', errorMessage(error))
    }
  }

  async function deleteSubject(id: number): Promise<void> {
    const confirmed = await confirm({
      title: '刪除科目',
      message: '使用這個科目的題目不會被刪除，但會變成未分類。要繼續嗎？',
      confirmLabel: '刪除科目',
      danger: true,
    })
    if (!confirmed) return
    try {
      await invoke('taxonomy:delete-subject', { id })
      taxonomy = await invoke('taxonomy:list', undefined)
      toast.success('科目已刪除')
    } catch (error) {
      toast.error('刪除科目失敗', errorMessage(error))
    }
  }

  async function deleteTag(id: number): Promise<void> {
    const confirmed = await confirm({
      title: '刪除標籤',
      message: '這個標籤會從所有題目中移除，題目本身不會被刪除。要繼續嗎？',
      confirmLabel: '刪除標籤',
      danger: true,
    })
    if (!confirmed) return
    try {
      await invoke('taxonomy:delete-tag', { id })
      taxonomy = await invoke('taxonomy:list', undefined)
      toast.success('標籤已刪除')
    } catch (error) {
      toast.error('刪除標籤失敗', errorMessage(error))
    }
  }

  async function openDataFolder(): Promise<void> {
    await tryInvoke('app:open-data-folder', undefined)
  }

  onMount(() => {
    void loadAll()
  })
</script>

<div class="page">
  <header class="page-header">
    <div>
      <h1 class="page-title">設定</h1>
      <div class="page-subtitle">資料備份、題庫檔案與分類管理</div>
    </div>
  </header>

  <div class="page-scroll settings-scroll">
    <section class="settings-section card">
      <h2 class="section-title">資料備份與還原</h2>
      <p class="section-desc">備份會保存完整的題庫、考卷、範本與設定。建議在更新軟體前先建立一份。</p>

      <div class="action-row">
        <div class="action-main">
          <div class="action-title">建立備份</div>
          <div class="action-desc">將目前的題庫、考卷和範本儲存成一個備份檔案。</div>
        </div>
        <button class="btn btn-primary" onclick={() => void createBackup()}>
          <AppIcon name="save" size={13} /> 建立備份
        </button>
      </div>

      <div class="action-row">
        <div class="action-main">
          <div class="action-title">從備份還原</div>
          <div class="action-desc">將以前儲存的資料恢復到目前軟體。還原前會自動保留目前的資料。</div>
        </div>
        <button class="btn" disabled={backups.length === 0} onclick={() => (showBackups = !showBackups)}>
          {backups.length === 0 ? '尚無備份' : showBackups ? '收合備份' : '選擇備份'}
        </button>
      </div>

      {#if showBackups && backups.length > 0}
        <div class="backup-list">
          {#each backups as backup (backup.path)}
            <div class="backup-row">
              <div class="backup-main">
                <div class="backup-date">{formatDateTime(backup.createdAt)}</div>
                <div class="backup-meta">{formatBytes(backup.sizeBytes)} · {backup.fileName}</div>
              </div>
              <button class="btn btn-sm" onclick={() => void restoreBackup(backup.path)}>還原這份備份</button>
            </div>
          {/each}
        </div>
      {/if}
    </section>

    <section class="settings-section card">
      <h2 class="section-title">題庫檔案</h2>
      <p class="section-desc">需要把題庫帶到另一台電腦，或交給其他工具使用時，可以匯入或匯出題庫檔案。</p>

      <div class="action-row">
        <div class="action-main">
          <div class="action-title">匯出題庫</div>
          <div class="action-desc">把目前所有題目存成 JSON 檔案，方便備份或移轉。</div>
        </div>
        <button class="btn" onclick={() => void exportQuestions()}>
          <AppIcon name="download" size={13} /> 匯出題庫
        </button>
      </div>

      <div class="action-row">
        <div class="action-main">
          <div class="action-title">匯入題庫</div>
          <div class="action-desc">從 JSON 檔案新增題目。既有的題目不會被覆蓋或刪除。</div>
        </div>
        <button class="btn" onclick={() => void importQuestions()}>
          <AppIcon name="upload" size={13} /> 匯入題庫
        </button>
      </div>
    </section>

    <section class="settings-section card">
      <h2 class="section-title">題庫分類</h2>
      <p class="section-desc">科目適合大分類；標籤適合標記章節、題型或難度。刪除分類不會刪除題目。</p>

      <div class="taxonomy-grid">
        <div class="taxonomy-column">
          <div class="taxonomy-head">科目</div>
          <div class="taxonomy-add">
            <input
              bind:value={newSubject}
              class="input"
              placeholder="例如：數學"
              aria-label="新增科目名稱"
              onkeydown={(event) => {
                if (event.key === 'Enter') void addSubject()
              }}
            />
            <button class="btn btn-sm" onclick={() => void addSubject()}>新增</button>
          </div>
          {#each taxonomy.subjects as subject (subject.id)}
            <div class="taxonomy-row">
              <span>{subject.name}</span>
              <div class="spacer"></div>
              <button class="btn btn-sm btn-ghost" title="重新命名" onclick={() => openRename('subject', subject.id, subject.name)}>
                <AppIcon name="edit" size={11} />
              </button>
              <button class="btn btn-sm btn-ghost" title="刪除" onclick={() => void deleteSubject(subject.id)}>
                <AppIcon name="trash" size={11} />
              </button>
            </div>
          {/each}
          {#if taxonomy.subjects.length === 0}
            <div class="muted">尚未建立科目</div>
          {/if}
        </div>

        <div class="taxonomy-column">
          <div class="taxonomy-head">標籤</div>
          <div class="taxonomy-add">
            <input
              bind:value={newTag}
              class="input"
              placeholder="例如：三角函數"
              aria-label="新增標籤名稱"
              onkeydown={(event) => {
                if (event.key === 'Enter') void addTag()
              }}
            />
            <button class="btn btn-sm" onclick={() => void addTag()}>新增</button>
          </div>
          {#each taxonomy.tags as tag (tag.id)}
            <div class="taxonomy-row">
              <span class="badge badge-accent">{tag.name}</span>
              <div class="spacer"></div>
              <button class="btn btn-sm btn-ghost" title="重新命名" onclick={() => openRename('tag', tag.id, tag.name)}>
                <AppIcon name="edit" size={11} />
              </button>
              <button class="btn btn-sm btn-ghost" title="刪除" onclick={() => void deleteTag(tag.id)}>
                <AppIcon name="trash" size={11} />
              </button>
            </div>
          {/each}
          {#if taxonomy.tags.length === 0}
            <div class="muted">尚未建立標籤</div>
          {/if}
        </div>
      </div>
    </section>

    <details class="settings-section card advanced">
      <summary class="advanced-summary">進階設定（一般情況不需要調整）</summary>
      <div class="advanced-body">
        <section class="advanced-block">
          <div class="advanced-head">
            <h3 class="advanced-title">OCR 公式辨識模型</h3>
            <span class="badge {ocrModels.every((model) => model.installed) ? 'badge-success' : 'badge-warning'}">
              {ocrModels.length === 0 ? '找不到模型' : ocrModels.every((model) => model.installed) ? '可離線使用' : '需要檢查'}
            </span>
          </div>
          <p class="section-desc">公式辨識在您的電腦上離線執行。一般不需要更動這裡的設定。</p>
          {#each ocrModels as model (model.id)}
            <div class="model-row">
              <div class="model-main">
                <span class="model-name">{model.name}</span>
                <span class="muted">版本 {model.version} · {formatBytes(model.totalSizeBytes)}</span>
              </div>
              <button class="btn btn-sm" onclick={() => void verifyModel(model.id)}>檢查檔案</button>
            </div>
          {/each}
          <div class="row advanced-actions">
            <button class="btn btn-sm" onclick={() => void importModelPack()}>
              <AppIcon name="upload" size={12} /> 匯入模型包
            </button>
          </div>
          {#if ocrModels.length > 0}
            <details class="nested-details">
              <summary>模型檔案與位置</summary>
              {#each ocrModels as model (model.id)}
                <div class="model-files-block">
                  <div class="model-name">{model.name}</div>
                  <div class="model-files">
                    {#each model.files as file (file.name)}
                      <span class="badge {file.present ? '' : 'badge-danger'}">
                        {file.name} · {formatBytes(file.sizeBytes)}
                      </span>
                    {/each}
                  </div>
                  <div class="model-dir mono">{model.directory}</div>
                </div>
              {/each}
            </details>
          {/if}
        </section>

        {#if legacy?.foundPath || legacy?.migratedAt}
          <section class="advanced-block">
            <h3 class="advanced-title">舊版題庫</h3>
            <p class="section-desc">
              偵測到舊版軟體留下的題庫{legacy?.foundPath ? `（${baseName(legacy.foundPath)}）` : ''}。匯入時會先備份原始檔，不會修改或刪除它。
            </p>
            {#if legacy?.migratedAt}
              <div class="muted">上次匯入：{formatDateTime(legacy.migratedAt)}</div>
            {/if}
            <button class="btn btn-sm" onclick={() => void importLegacy()}>
              <AppIcon name="database" size={12} /> 匯入舊版題目
            </button>
          </section>
        {/if}

        <section class="advanced-block">
          <h3 class="advanced-title">軟體資訊</h3>
          <div class="about-line">版本 {info?.version ?? '–'}</div>
          <div class="row advanced-actions">
            <button class="btn btn-sm" onclick={() => void openDataFolder()}>
              <AppIcon name="folder" size={12} /> 開啟資料資料夾
            </button>
            <button class="btn btn-sm btn-ghost" onclick={() => void router.navigate('/introduction')}>開發者資訊</button>
          </div>
          <details class="nested-details">
            <summary>系統資訊</summary>
            <div class="about-grid">
              <span class="muted">Tauri</span><span>{info?.tauri || '–'}</span>
              <span class="muted">WebView</span><span>{info?.webview || '–'}</span>
              <span class="muted">Rust</span><span>{info?.rust || '–'}</span>
              <span class="muted">平台</span><span>{info?.platform ?? '–'}</span>
              <span class="muted">資料庫</span><span class="mono">{info?.databasePath ?? '–'}</span>
            </div>
          </details>
        </section>

        <p class="about-note muted">
          本軟體是協助教師出題與整理題庫的桌面工具。所有資料都保存在本機，不會上傳到任何伺服器。
        </p>
      </div>
    </details>
  </div>

  <AppModal open={renameDialog.open} title={renameDialog.title} size="sm" onClose={() => (renameDialog = { ...renameDialog, open: false })}>
    <input
      bind:value={renameDialog.value}
      class="input"
      aria-label="新名稱"
      onkeydown={(event) => {
        if (event.key === 'Enter') void submitRename()
      }}
    />
    {#snippet footer()}
      <button class="btn" onclick={() => (renameDialog = { ...renameDialog, open: false })}>取消</button>
      <button class="btn btn-primary" onclick={() => void submitRename()}>儲存</button>
    {/snippet}
  </AppModal>
</div>

<style>
  .settings-scroll {
    width: 100%;
    max-width: 860px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding-bottom: 48px;
  }

  .settings-section {
    padding: 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .section-title {
    font-size: 15px;
    font-weight: 650;
  }

  .section-desc {
    margin: 0;
    color: var(--ink-2);
    font-size: 12.5px;
    line-height: 1.6;
  }

  .action-row {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 12px 0;
    border-top: 1px solid var(--line);
  }

  .action-row:first-of-type {
    border-top: none;
    padding-top: 2px;
  }

  .action-main {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .action-title {
    font-size: 13px;
    font-weight: 600;
  }

  .action-desc {
    color: var(--ink-2);
    font-size: 12px;
    line-height: 1.5;
  }

  .action-row .btn {
    flex: 0 0 auto;
  }

  .backup-list {
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }

  .backup-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line);
  }

  .backup-row:last-child {
    border-bottom: none;
  }

  .backup-main {
    min-width: 0;
  }

  .backup-date {
    font-size: 12.5px;
    font-weight: 600;
  }

  .backup-meta {
    color: var(--ink-3);
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .taxonomy-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 20px;
  }

  .taxonomy-column {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .taxonomy-head {
    font-size: 12px;
    font-weight: 650;
    color: var(--ink-2);
  }

  .taxonomy-add {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .taxonomy-add .input {
    min-width: 0;
    flex: 1;
  }

  .taxonomy-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 2px 4px;
    border-radius: 4px;
    font-size: 12.5px;
  }

  .taxonomy-row:hover {
    background: var(--surface-2);
  }

  .advanced {
    padding: 0;
  }

  .advanced-summary {
    padding: 16px 20px;
    font-size: 13.5px;
    font-weight: 600;
    color: var(--ink-2);
    cursor: pointer;
  }

  .advanced-summary:hover {
    color: var(--ink);
  }

  .advanced-body {
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 0 20px 18px;
    border-top: 1px solid var(--line);
    padding-top: 16px;
  }

  .advanced-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .advanced-head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .advanced-title {
    font-size: 13px;
    font-weight: 650;
  }

  .advanced-actions {
    margin-top: 2px;
    flex-wrap: wrap;
  }

  .model-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }

  .model-main {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
    flex: 1;
    font-size: 12px;
  }

  .model-name {
    font-weight: 650;
  }

  .nested-details {
    border-top: 1px dashed var(--line);
    padding-top: 8px;
    font-size: 12px;
  }

  .nested-details summary {
    cursor: pointer;
    color: var(--ink-3);
  }

  .model-files-block {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 0;
  }

  .model-files {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .model-dir {
    color: var(--ink-3);
    font-size: 11px;
    overflow-wrap: anywhere;
  }

  .about-line {
    font-size: 12.5px;
    color: var(--ink-2);
  }

  .about-grid {
    display: grid;
    grid-template-columns: 100px 1fr;
    gap: 4px 12px;
    margin-top: 8px;
    font-size: 12px;
  }

  .about-grid .mono {
    overflow-wrap: anywhere;
  }

  .about-note {
    font-size: 11.5px;
    line-height: 1.6;
  }

  @media (max-width: 900px) {
    .taxonomy-grid {
      grid-template-columns: 1fr;
    }

    .action-row {
      align-items: flex-start;
      flex-direction: column;
      gap: 8px;
    }
  }
</style>
