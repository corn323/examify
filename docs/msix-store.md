# MSIX 與 Microsoft Store 建置／提交手冊

本文件說明 Examify Studio 的 MSIX 套件產生方式、正式 Microsoft Store Identity、與 NSIS／GitHub Release 的關係，以及提交上架的人工步驟。

**狀態（重要）**：商店名稱 Examify 已被占用，維護者於 2026-12-24 在 Partner Center 保留 **Examify Studio** 並取得產品身分；**已於 2026-12-25 上架**（https://apps.microsoft.com/detail/9PFMRVJ8JBK1）。上架主因是避開 Smart App Control（SAC）對未簽章 NSIS 安裝包的直接阻擋；商店交付版由微軟重新簽章，是「下載即受信任」的管道。GitHub Releases 保留為其他平台（macOS DMG、Linux AppImage）與 Windows NSIS 的下載管道，原流程不變。本專案自行產出的任何 MSIX（未簽署提交套件、開發自簽套件）都不是微軟簽章——只有經商店交付給使用者的版本才是。

打包方式沿用同發行商已上架的 fan-interactify 流程：Tauri release exe + 資源目錄組裝成 staged layout，以 Microsoft WinApp CLI `winapp pack` 打包（[官方 Tauri 指南](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/guides/tauri)）。

## 正式 Microsoft Store Identity（唯一正確來源）

維護者已完成 Partner Center 名稱保留；以下值來自「產品管理 → 產品身分證明（Product management → Product identity）」，逐字使用、區分大小寫，不得自行修改或互相代填：

| 項目 | 值 | 用途／注意事項 |
|---|---|---|
| Identity Name | `corn323.ExamifyStudio` | `Package.appxmanifest` 的 `Identity/@Name` |
| Publisher | `CN=28872353-F7BD-4081-9A07-F78441E64297` | `Identity/@Publisher`，完整 DN 字串 |
| PublisherDisplayName | `corn323` | `Properties/PublisherDisplayName`（商店顯示的發行商名稱） |
| Package Family Name | `corn323.ExamifyStudio_xyb6xbqgc9rce` | 由 Windows 以 Name+Publisher 衍生，僅供安裝後以 `Get-AppxPackage` 對照；**不得**填入 Identity Name |
| Store ID | `9PFMRVJ8JBK1` | 產品識別，僅供 Partner Center／商店連結使用；不得填入 Publisher 或 Identity Name |
| Store URL | https://apps.microsoft.com/detail/9PFMRVJ8JBK1 | 已上架的商店頁面（2026-12-25），Windows 一般使用者的主要下載管道 |

設定位置：`msix/Package.appxmanifest`（正式身分）。`scripts/pack-msix.mjs` 在正式模式下會逐字比對上表三項，不符即拒絕打包；`.github/workflows/msix-build.yml` 也驗證套件內 manifest 的身分。Tauri 的 `identifier`（`quiz-generator`）**不**改：它刻意沿用以保持既有資料目錄位置，與 MSIX Identity 是不同概念。app 內 productName／視窗標題／UI 品牌名已於 2026-12-24 全面對齊 Examify Studio（repo 亦改名 corn323/examify-studio）；Cargo package/binary 名維持 `examify`（exe 檔名不變），identifier 維持 `quiz-generator`。productName 變更的影響：NSIS 安裝目錄與開始功能表捷徑名稱、安裝檔檔名（`Examify Studio_<版>_x64-setup.exe`）、macOS `.app` 名稱改為 Examify Studio，舊版 NSIS 捷徑可能殘留需手動移除；MSIX DisplayName 本來就是 Examify Studio，不受影響。資料目錄由 identifier 衍生、不隨 productName 移動，既有使用者資料不會消失；`src-tauri/src/paths.rs` 的 legacy 搜尋名單另加入 `Examify`／`examify` 作為保險。既有 v4.0.0 GitHub Release 不更名。

暫時開發身分（`ExamifyStudioDevTemporary` / `CN=Examify Studio Dev Temporary` / `Examify Studio Dev (Temporary)`）在獨立檔案 `msix/Package.Dev.appxmanifest`，僅供開發自簽側載測試。兩個身分刻意分離，避免把開發套件誤交商店、或把正式身分套件誤裝到開發機。

## 目前能產出什麼

| 套件 | 產生方式 | 身分 | 簽章 | 用途 |
|---|---|---|---|---|
| `ExamifyStudio_<版>_x64_UnsignedForStore.msix` | `pnpm pack:msix:store`（`pack-msix.mjs --no-sign`） | 正式 Store 身分 | **未簽章**（Store 審核後重新簽章；MSIX 提交不需自備憑證） | 上傳 Partner Center |
| `ExamifyStudio_<版>_x64_StoreIdentityDevSignedLocalOnly.msix` | `pack-msix.mjs --store-dev-sign` | 正式 Store 身分 | 開發自簽（憑證主體 = 正式 Publisher，檔案 `msix/store-devcert.pfx`） | **僅**本機安裝冒煙／Windows App Certification Kit 驗證，不得作為提交產物 |
| `ExamifyStudio_<版>_x64_DevSelfSigned.msix` | `pnpm pack:msix`（預設） | 暫時開發身分 | 開發自簽（`msix/devcert.pfx`） | 僅本機/CI 側載驗證，須先信任開發憑證（管理員），一般使用者不要用這個安裝 |

**架構：僅 x64。** `resources/onnxruntime/manifest.json` 沒有 Windows ARM64 目標，ARM64 套件會缺 OCR runtime；ARM64 使用者改用 GitHub Release 的 NSIS 版，商店清單系統需求須明示 x64。之後若補上 ONNX Runtime Windows ARM64 目標，再擴充打包腳本與 workflow。

## 套件內容

staged layout 與 NSIS 安裝目錄同構（Rust 以 `resource_dir()` 解析 `ocr/`、`onnxruntime/`，MSIX 下即套件安裝目錄，無需為 MSIX 改程式）：

| 套件內路徑 | 來源 | 用途 |
|---|---|---|
| `examify.exe` | `src-tauri/target/x86_64-pc-windows-msvc/release/`（Tauri release 建置，`--no-bundle`）；打包前驗證 PE Machine 為 x64（0x8664） | 主程式 |
| `ocr/` | `resources/ocr`（模型由 `scripts/fetch-ocr-models.mjs` 下載、SHA 驗證，不進版控） | OCR 模型與 manifest |
| `onnxruntime/` | `resources/onnxruntime`（`scripts/fetch-onnxruntime.mjs` 下載官方 ONNX Runtime 1.22、SHA 驗證） | `<target>/onnxruntime.dll` + manifest |
| `Assets/*.png` | `src-tauri/icons` 的 StoreLogo / Square150x150Logo / Square44x44Logo / Square310x310Logo | Store Logo 與開始功能表磚 |
| `Package.appxmanifest` | `msix/Package.appxmanifest`（或開發版） | 套件身分、Capabilities、相依性 |
| `LICENSE.txt` | 根目錄 `LICENSE` | 本專案授權（MIT） |
| `THIRD-PARTY-NOTICES.txt` | `msix/THIRD-PARTY-NOTICES.txt` | ONNX Runtime（MIT）、OCR 模型（MIT／Apache-2.0）授權揭露 |

Capabilities 只宣告 `runFullTrust`（封裝的完整信任桌面程式，與 NSIS 版相同）；本程式完全離線，**不宣告 `internetClient`**。

## VC++ runtime 處理（與 NSIS 版的差異）

`onnxruntime.dll` 連結 MSVC runtime（MSVCP140 / VCRUNTIME140 / VCRUNTIME140_1），乾淨的 Windows 沒有內建。NSIS 版靠安裝時執行 `vc_redist.x64.exe`（`scripts/fetch-vcredist.mjs` 下載並驗證微軟簽章）；**MSIX 不能在安裝時執行安裝程式**，因此 manifest 改宣告微軟官方 framework dependency：

```xml
<PackageDependency
  Name="Microsoft.VCLibs.140.00.UWPDesktop"
  MinVersion="14.0.30704.0"
  Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" />
```

商店安裝時會自動一併交付該 framework 套件，使用者無需另外安裝 VC++ Redistributable。本機/CI 側載測試（開發身分或正式身分 dev 簽）前需先安裝它：從微軟官方連結 <https://aka.ms/Microsoft.VCLibs.x64.14.00.Desktop.appx> 下載後 `Add-AppxPackage`，CI 的 msix-build workflow 已自動處理。選 framework dependency 而非 app-local DLL 的理由：這是商店封裝桌面程式的正規做法、由微軟維護更新、且不需在套件內再散布一份 runtime DLL 並自行追蹤版本。

另外 Tauri 需要 WebView2 runtime：Windows 11 與多數 Windows 10 已內建；系統需求在商店清單中明示（見 `docs/store-listing.md`）。

## 本機建置

前置：Windows、Node 24、pnpm、Rust stable、WinApp CLI，以及已抓取的 OCR 模型與 ONNX Runtime。

```powershell
winget install Microsoft.WinAppCli --source winget
pnpm install
pnpm models:fetch
node scripts/fetch-onnxruntime.mjs --target x86_64-pc-windows-msvc
pnpm vcredist:fetch   # tauri.windows.conf.json 的資源檢查需要；MSIX 本身不打包它
pnpm pack:msix          # 建置 x64 release exe + 開發自簽（暫時身分，僅側載測試）
pnpm pack:msix:store    # 建置 x64 + 正式身分未簽署套件（提交用）
# 或已有建置產物時：
node scripts/pack-msix.mjs --skip-build --no-sign
# 本機安裝冒煙（正式身分 + 開發憑證；產物僅本機測試，勿提交）：
node scripts/pack-msix.mjs --skip-build --store-dev-sign
```

產物在 `msix/*.msix`；開發憑證 `msix/*.pfx` 已 gitignore，**不可提交**。staged 目錄 `msix-staging-x64/` 亦已 gitignore。

本機安裝驗證（需管理員）：

```powershell
# 先裝 VCLibs framework dependency（若尚未安裝）
Invoke-WebRequest https://aka.ms/Microsoft.VCLibs.x64.14.00.Desktop.appx -OutFile $env:TEMP\VCLibs.appx
Add-AppxPackage $env:TEMP\VCLibs.appx

# 開發身分套件（CI 同路徑）：
winapp cert install msix/devcert.pfx   # 管理員 PowerShell
Add-AppxPackage msix/ExamifyStudio_4.0.0.0_x64_DevSelfSigned.msix
Get-AppxPackage -Name ExamifyStudioDevTemporary
# 從開始功能表啟動 Examify Studio，確認視窗與 OCR 正常；結束後：
Get-AppxPackage -Name ExamifyStudioDevTemporary | Remove-AppxPackage

# 正式身分本機冒煙（--store-dev-sign 產物；安裝後對照正式 Package Family Name）：
winapp cert install msix/store-devcert.pfx
Add-AppxPackage msix/ExamifyStudio_4.0.0.0_x64_StoreIdentityDevSignedLocalOnly.msix
Get-AppxPackage -Name corn323.ExamifyStudio   # PackageFamilyName 應為 corn323.ExamifyStudio_xyb6xbqgc9rce
```

暫時身分與正式身分屬不同 Package Family，同一台機器可並存安裝（開始功能表會出現兩個同名入口），本機測試正式身分套件前建議先解除安裝暫時身分套件，避免混淆。

## CI

`.github/workflows/msix-build.yml` 與 CI／Release 流程完全獨立，失敗不影響 NSIS 發布。push 到 main（docs-only 變更除外）、PR 或手動觸發時，在 windows-latest 上：抓 OCR 模型與 ONNX Runtime、建置 Tauri release exe、打包開發自簽套件並驗證內容、打包正式未簽署套件並驗證套件內身分、安裝 VCLibs 相依後實際安裝→啟動開發身分套件→解除安裝，再以正式身分 dev 簽套件做安裝冒煙並核對衍生的 Package Family Name。產物 artifacts：

- `examify-studio-msix-store-unsigned-x64`：**提交用**未簽署套件，下載後上傳 Partner Center（保留 30 天）。
- `examify-studio-msix-devselfsigned-x64`：開發自簽測試套件，僅側載驗證，**不要上傳商店**。

## 提交步驟（維護者人工操作）

1. 到 GitHub Actions 的 MSIX Build workflow 下載 `examify-studio-msix-store-unsigned-x64` artifact，取出 `ExamifyStudio_<版>_x64_UnsignedForStore.msix`。
2. Partner Center → Examify Studio 產品 → 建立提交（Submission）→ 套件（Packages）上傳該 `.msix`。不要上傳 DevSelfSigned 或 StoreIdentityDevSignedLocalOnly 套件。
3. 商店清單（Store listings）依 `docs/store-listing.md` 草稿填寫：說明、功能、系統需求、隱私、年齡分級、認證備註；截圖需在 Windows 上實際截取（見該文件清單）。
4. 年齡分級問卷、定價與可用性（免費）、產品宣告依實際狀況填寫後送審。
5. 審核被退時把理由記錄下來，修正後重新打包（版本號需遞增：`package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 與兩份 manifest 的 Version 四段式同步）再提交。

## 資料目錄注意事項

- MSIX 版的資料目錄受 Windows 套件虛擬化管理，與 NSIS 版的使用者資料目錄**不互通、不會自動移轉**；從 NSIS 版換到商店版（或反之）前，請先用程式內的備份／題庫 JSON 匯出功能備份，再於新版匯入。商店清單與認證備註已明示此點。
- 解除安裝商店版時，套件資料目錄會一併移除；重要題庫請定期備份到套件外的位置。
- Tauri `identifier` 維持 `quiz-generator` 不變，NSIS 版既有資料目錄沿用邏輯不受 MSIX 影響。

## 版本同步

發新版時以下版本必須一致（manifest 為四段式 `<semver>.0`），`pack-msix.mjs` 會驗證 manifest 與 `tauri.conf.json`，不一致即拒絕打包：

- `package.json` version
- `src-tauri/tauri.conf.json` version
- `src-tauri/Cargo.toml` version
- `msix/Package.appxmanifest` 與 `msix/Package.Dev.appxmanifest` 的 `Identity/@Version`
