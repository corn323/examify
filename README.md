# Examify Studio

給老師使用的出題工具：題庫管理、數學公式輸入、**本機離線 OCR**，以及可自訂版面的考卷產生器（DOCX，含 Word 原生 Office Math 公式）。

目前版本：**4.0.0**（安裝檔請見 [GitHub Releases](https://github.com/corn323/examify-studio/releases)）。

> **Windows 使用者建議從 [Microsoft Store](https://apps.microsoft.com/detail/9PFMRVJ8JBK1) 安裝**：商店版由微軟重新簽章，不會被 Smart App Control 阻擋；下方 GitHub 的 NSIS 安裝包未簽章，可能被 Smart App Control 直接擋下（沒有「仍要執行」可點），這也是上架商店的主因。MSIX 打包與提交流程見 [docs/msix-store.md](docs/msix-store.md)。

> 4.0.0：桌面外殼為 **Tauri 2**，原生層（資料庫、檔案、備份、OCR、視窗生命週期）以 Rust 實作；前端為 **Svelte 5 + Vite + TypeScript strict**，路由是自行實作的 Hash Router。這是純桌面應用程式，不需要 SEO、SSR 或雲端後端，因此不使用 Nuxt／Nitro、Vue Router 或 SvelteKit。
>
> 本版未重新設計介面：UI、設計系統與操作流程維持既有版本，重點是架構遷移與可靠性修正。更早的版本使用 Electron 桌面外殼與 Nuxt／Vue 前端；應用程式會自動沿用既有資料目錄並移轉舊版資料（見「資料位置與版本升級」）。

## 主要功能

- **題庫管理**：關鍵字搜尋、標籤／題型／科目篩選、批次刪除、批次加入考卷。
- **題目編輯器**：文字與 LaTeX 公式混合的區塊式內容（Text / Inline Math / Display Math / Image）、選項、答案、解析、標籤、科目。
- **本機 OCR**：從圖片、剪貼簿或 PDF 辨識數學公式為 LaTeX；可裁切辨識區域、編輯結果、預覽、插入題目。純 CPU 推論、完全離線、不會阻塞 UI。
- **考卷編輯器**：從題庫挑題、調整順序、打亂選項、逐題編輯、即時多頁 A4 預覽。
- **範本系統**：頁面尺寸／方向／邊界、字型字級、行距、題號與選項樣式、配分與答案頁、頁首頁尾等完整排版設定，可儲存、複製、設為預設。
- **DOCX 匯出**：以 temml（LaTeX → MathML）＋ mathml2omml 產生真正的 OMML，公式在 Word 中可編輯；MathLive 專用指令會先正規化，單一公式轉換失敗時會保留原文並繼續匯出整份考卷。預覽計算的分頁位置會同步套用到輸出。
- **資料安全**：資料庫位於使用者資料目錄、備份／還原、題庫 JSON 匯入匯出、舊版 Prisma `questions.db` 自動移轉（原始檔先備份）。

## 技術架構

| 層 | 技術 |
|---|---|
| 桌面外殼 | Tauri 2（Rust；使用系統 WebView：Windows WebView2、macOS WKWebView、Linux WebKitGTK） |
| 前端 | Svelte 5 / Vite / TypeScript strict、自訂 Hash Router、自訂 CSS 設計系統、KaTeX、MathLive |
| 資料庫 | Rust `rusqlite`（bundled SQLite）、WAL、Foreign Keys、版本化 Migration、Migration 前自動備份 |
| IPC | `window.api.invoke(channel, payload)` 相容層 → Tauri `invoke` → Rust 驗證與處理，回傳 `{ ok, data } / { ok, error }` |
| OCR | Rust `ort`（ONNX Runtime 1.22，動態載入）＋ RapidLaTeXOCR 模型，於背景工作執行緒推論 |
| 文件 | docx（OMML 注入）、temml、mathml2omml（前端 TypeScript） |

## 數學公式

公式從輸入到輸出都經過同一份 LaTeX 正規化（`shared/math/latex.ts`）：

- **輸入**：MathLive（編輯器與虛擬數學鍵盤）。
- **畫面顯示**：KaTeX（題庫、題目編輯器、考卷預覽、OCR 預覽）。
- **DOCX 匯出**：Temml → MathML → OMML；若 Temml 不支援，改用 KaTeX 的 MathML 輸出再轉換，仍失敗時才在文件中以原文標示，不會中斷整份考卷的匯出。

MathLive 專用指令（`\exponentialE`、`\imaginaryI`、`\differentialD`、`\placeholder` 等）會先轉成標準 LaTeX，再交給顯示與匯出引擎。支援範圍以 KaTeX 與 Temml 共同支援的語法為準；`tests/math.test.ts` 逐一驗證這些公式的畫面渲染與 DOCX 轉換。遇到不支援的指令時，畫面會顯示明確的錯誤提示與原始 LaTeX，不會讓整個題目消失。

### 目錄結構

```
index.html          Vite 入口（先載入 tauri-api.js 與 theme-init.js）
main.ts             Svelte 應用啟動
App.svelte          根元件（Topbar、目前頁面、Toast、Confirm）
router.svelte.ts    自製 Hash Router（路由表、參數解析、返回／前進、離開確認）
pages/              頁面（題庫、考卷、範本、OCR、設定）
components/         Svelte 5 元件（runes、snippets、attachments）
stores/             共用前端狀態（主題、通知、確認對話框、視窗控制）
lib/                IPC 包裝、DOCX 匯出、數學虛擬鍵盤
assets/             樣式與靜態資源
public/tauri-api.js Tauri ↔ window.api 相容橋接（瀏覽器環境下不啟用）
public/theme-init.js 在首次繪製前套用佈景主題的獨立腳本
shared/             共用型別、zod schema、內容模型、DOCX 產生器（前端與 Rust 契約）
vite.config.ts      Vite 設定（`@` 指向專案根目錄、正式建置注入 CSP）
src-tauri/
  src/main.rs       Tauri 應用入口
  src/lib.rs        應用啟動、視窗外殼、事件與生命週期
  src/commands.rs   IPC dispatcher 與各領域 command
  src/db/           SQLite 開啟、Migration、Repository、舊版資料移轉
  src/ocr/          OCR 引擎（前處理、Resize、Tokenizer、ONNX 推論、工作佇列、模型管理）
  src/validation.rs 所有 IPC 輸入的型別與範圍驗證
  tests/            Rust 整合測試（資料庫、備份還原、舊資料移轉、OCR 引擎與工作管理、原生重新啟動）
scripts/            建置輔助、UI smoke 與功能 E2E 測試
tests/              Vitest 單元測試（共用前端邏輯）
resources/ocr/      OCR 模型與 manifest（模型檔不進版控）
resources/onnxruntime/ ONNX Runtime 函式庫與 manifest（函式庫不進版控）
```

## 支援平台與系統需求

| 平台 | 建置目標 | 最低系統需求 |
|---|---|---|
| Windows x64 | `x86_64-pc-windows-msvc`（NSIS 安裝程式） | Windows 10 1809+（WebView2）。ONNX Runtime 需要的 Microsoft Visual C++ 2015-2022 x64 Runtime 由安裝程式在缺少或過舊時自動安裝（隨附 Microsoft 官方 `vc_redist.x64.exe`，已驗證數位簽章） |
| macOS Intel x64 | `x86_64-apple-darwin`（DMG） | macOS 13.3+ |
| macOS Apple Silicon arm64 | `aarch64-apple-darwin`（DMG） | macOS 13.3+ |
| Linux x64 | `x86_64-unknown-linux-gnu`（AppImage） | glibc 2.35+（Ubuntu 22.04+）、WebKitGTK 4.1 |

- x86-64 版本以 SSE2 為基準，**不需要 AVX2 / x86-64-v3**；ONNX Runtime 在執行時依 CPUID 選擇可用的加速核心。
- macOS 最低版本 13.3 來自官方 ONNX Runtime 1.22 預建函式庫的部署目標（Intel 與 Apple Silicon 相同）。
- Linux 的 glibc 下限來自建置環境（Ubuntu 22.04）與 Tauri 2 所需的 WebKitGTK 4.1；ONNX Runtime 本身只需 glibc 2.27。
- 安裝檔是否提供，以該平台在 Release Workflow 完成建置、安裝包內容驗證與啟動／OCR smoke test 為準。

GitHub 安裝檔目前**未簽章**：Windows 可能顯示 SmartScreen 警告，開啟 Smart App Control 的電腦會直接阻擋 NSIS 安裝包（請改從 [Microsoft Store](https://apps.microsoft.com/detail/9PFMRVJ8JBK1) 安裝，不要關閉 Smart App Control）；macOS 可能被 Gatekeeper 阻擋（右鍵「打開」或在系統設定中允許）。商店版與 NSIS 版資料不互通，換版前先備份題庫並用匯入功能移轉。安裝或升級前建議先備份題庫資料。

## 資料位置與版本升級

- 題庫、考卷、範本、備份與 OCR 模型都保存在本機的使用者資料目錄，不會上傳到伺服器。
- 應用程式識別碼沿用 `quiz-generator`，因此升級後資料目錄位置不變。先前的版本曾使用不同的應用程式名稱；新版啟動時會自動沿用既有資料目錄（包含舊 Electron 版本的 `quiz-app-nuxt` 目錄與更早的 `Quiz Studio` 等），不會建立空白題庫，也不會刪除原有資料。
- 資料庫檔名沿用 `quiz_generator.db`（若只有舊的 `quiz-studio.db` 則直接沿用該檔）。
- 舊版 Prisma `questions.db` 會在啟動時自動匯入（原始檔先備份）。也可以在設定的進階區域手動匯入。
- 需要資料庫結構升級時，會先將原始資料庫複製到 `backups/` 再執行 Migration。
- 還原備份前會先驗證備份是有效的 SQLite 資料庫，複製到資料庫旁的暫存檔並再次驗證，通過後才替換正式資料庫。替換過程會寫入 journal：若中途當機或被強制結束，下次啟動會自動復原原始資料庫（或已還原的副本），不會建立空白資料庫；還原後驗證失敗會回滾原始資料庫，原始檔也會保留在 `backups/`。

## 開發

需求：Node.js 22+、pnpm 10、Rust stable，以及 Tauri 對應平台的系統依賴（Windows 需 WebView2；Linux 需 WebKitGTK 4.1 等，詳見 Tauri 文件）。

```bash
pnpm install
pnpm models:fetch   # 下載並驗證 OCR 模型
pnpm ort:fetch      # 下載並驗證目前平台的 ONNX Runtime 函式庫
pnpm vcredist:fetch # 僅 Windows：下載並驗證 Microsoft 官方 VC++ Redistributable（見下方說明）
pnpm dev            # tauri dev：啟動 Vite dev server 與 Tauri 視窗
```

在 Windows 上，`pnpm dev` 前也必須先執行 `pnpm vcredist:fetch`：Tauri 會自動合併平台專屬設定 `src-tauri/tauri.windows.conf.json`（含 `tauri dev`），而該設定宣告的 `resources/vcredist/vc_redist.x64.exe`（gitignored，不進版控）會在 Rust 編譯期就被檢查存在性，缺少時直接以 `resource path ... doesn't exist` 終止編譯。安裝程式本身也需要這個檔案（NSIS hook 會在缺少 VC++ 執行期時安裝它）。

常用指令：

```bash
pnpm typecheck      # svelte-check 型別檢查
pnpm lint           # ESLint
pnpm test           # Vitest
pnpm build:renderer # vite build → dist/
pnpm build          # tauri build（依目前平台產生安裝檔）
pnpm smoke:ui       # Playwright UI smoke（3 種視窗尺寸 × 深／淺色 × 主要頁面）
pnpm test:e2e       # Playwright 功能 E2E（模擬 IPC：題目 CRUD、考卷、DOCX/OMML、範本、備份、OCR）
pnpm models:fetch   # 下載並驗證 OCR 模型（大小與 SHA-256）
pnpm ort:fetch      # 下載並驗證 ONNX Runtime（大小與 SHA-256）
pnpm verify:bundle  # 驗證安裝檔內的 OCR 模型、ONNX Runtime 與執行檔（需傳入 --bundle/--platform/--version）
pnpm smoke:packaged # 安裝／解開安裝檔後執行啟動與 OCR smoke test（需傳入 --bundle/--platform）

cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

端對端 smoke（真實 Tauri shell、IPC、OCR）：

```powershell
$env:QUIZ_SMOKE='1'; src-tauri\target\release\examify.exe
Get-Content "$env:TEMP\examify-smoke\smoke.log"
```

CI：`.github/workflows/ci.yml` 在 push 與 PR 至 `main` 時執行前端 typecheck／lint／test／renderer build／UI smoke／功能 E2E、Rust fmt／clippy／test（含實際 OCR 推論與 14 個樣本基準），並於 Windows x64、macOS x64（Intel runner）、macOS arm64、Linux x64 建置 Tauri 安裝檔、驗證打包內容與原生相容性、執行啟動／OCR smoke test。`.github/workflows/release.yml` 必須先通過相同的 check（含 UI smoke、Rust fmt、Clippy 與完整測試）與四平台打包驗證，才會建立 GitHub Release。

## OCR 模型

模型不進版控。執行 `pnpm models:fetch` 會依 manifest 下載並驗證模型；也可手動將下列檔案放入 `resources/ocr/models/rapid-latex-ocr/`（可由 RapidLaTeXOCR 的 ONNX release 或
`https://huggingface.co/inYourOwnBrowser/rapid-latex-ocr-onnx` 取得）：

```
image_resizer.onnx
encoder.onnx
decoder.onnx
tokenizer.json
```

`resources/ocr/models/manifest.json` 記錄版本、授權與每個檔案的 SHA-256；設定頁面可驗證完整性，亦可匯入外部模型包資料夾。
應用程式在模型缺失時會顯示明確錯誤，不會在背景下載模型。

模型本身約 170 MiB，是安裝檔大小的主要來源（AppImage 約 240 MiB）。這些權重是 OCR 品質的必要資料，因此不做量化或刪減；安裝檔其餘部分是 ONNX Runtime、應用程式與前端資源。

ONNX Runtime 亦不進版控：`pnpm ort:fetch` 會依 `resources/onnxruntime/manifest.json` 下載 Microsoft 官方 ONNX Runtime 1.22.0 共用函式庫，並驗證壓縮檔與函式庫的 SHA-256。應用程式啟動時只會載入與目前執行檔相同目標平台的函式庫；若函式庫或它的系統相依缺失，應用程式仍可啟動，OCR 會回報明確錯誤。

OCR session 會明確註冊 CPU Execution Provider，並刻意以 `ort` 的 API 21 介面建置：ONNX Runtime 1.22 的 API 22 會預設設定自動 EP 選擇政策（`MaxEfficiency`，或改成 `PreferCPU` 後仍要求裝置清單中存在 CPU EP），而 POSIX 裝置探索（Linux／macOS）可能回報空清單，讓政策對空向量取值而中止。使用 API 21 時不會設定任何選擇政策，三個 Session（resizer、encoder、decoder）都只使用 CPU。`cargo test --test ocr_engine` 會實際載入模型驗證這條路徑與辨識品質。

OCR 基準測試（需要模型與 ONNX Runtime；`ocr-samples/` 樣本已進版控）：

```bash
cd src-tauri
cargo test --test ocr_engine -- --nocapture
```

測試會實際載入模型並推論，輸出每個樣本的 LaTeX、辨識時間、與標準答案的相似度、結構 F1、與 Electron 時期參考實作的一致率，以及模型載入時間、平均／中位數／P90、峰值記憶體與釋放後的 Working Set；門檻低於實測值時測試會失敗。

## 授權

本專案程式碼見 [LICENSE](LICENSE)。OCR 模型：LaTeX-OCR 為 MIT、RapidLaTeXOCR 為 Apache-2.0。ONNX Runtime 為 MIT（Microsoft）。

## 聯絡方式

- 作者：玉米（corn323）
- Email: contact@corn323.com
- 網站: https://web.corn323.com
- Repository: https://github.com/corn323/examify-studio
