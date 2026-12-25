# Microsoft Store 商店清單草稿（Examify Studio）

> 用途：Partner Center 提交時逐欄複製貼上。商店名 **Examify Studio**（Examify 已被占用），Store ID `9PFMRVJ8JBK1`，已於 2026-12-25 上架。
> 截圖無法在此產生，需維護者在 Windows 上實際截取（清單見文末）。

## 基本欄位建議

| 欄位 | 建議值 |
|---|---|
| 產品名稱 | Examify Studio |
| 類別 | 教育（Education） |
| 定價 | 免費 |
| 年齡分級 | 3+（問卷全答「否」：無暴力、無性內容、無賭博、無使用者生成內容分享、無位置/個資收集） |
| 支援語言 | 繁體中文（主要）、英文（介面文案以繁中為主，清單可先只做繁中） |

## 簡短說明（Short description，繁中）

老師出題工具：題庫管理、數學公式 OCR 辨識、考卷編輯與 DOCX 匯出，完全離線運作。

## 完整說明（Description，繁中）

Examify Studio 是給老師使用的出題工具，把題庫管理、公式輸入、OCR 辨識與考卷排版整合在同一個桌面應用程式裡，完全在本機離線運作，不需要帳號、不上傳任何資料。

主要功能：

- 題庫管理：關鍵字搜尋、標籤／題型／科目篩選、批次刪除、批次加入考卷。
- 題目編輯器：文字與 LaTeX 公式混合的區塊式內容（文字／行內公式／獨立公式／圖片），選項、答案、解析、標籤、科目一次編好。
- 本機 OCR：從圖片、剪貼簿或 PDF 辨識數學公式為 LaTeX，可裁切辨識區域、編輯結果、預覽後插入題目。純 CPU 推論、完全離線，圖片不會離開你的電腦。
- 考卷編輯器：從題庫挑題、調整順序、打亂選項、逐題編輯，即時多頁 A4 預覽。
- 範本系統：頁面尺寸／方向／邊界、字型字級、行距、題號與選項樣式、配分與答案頁、頁首頁尾等完整排版設定，可儲存、複製、設為預設。
- DOCX 匯出：產生真正的 Word 原生 Office Math（OMML）公式，匯出後在 Word 裡仍可編輯，不是圖片。
- 資料安全：題庫保存在本機，支援備份／還原與題庫 JSON 匯入匯出。

注意：商店版與 GitHub 的 NSIS 安裝版資料目錄不互通。從 NSIS 版換到商店版前，請先在舊版用備份或題庫 JSON 匯出，再於商店版匯入。

## 功能條列（Features，每行一項）

- 題庫管理與標籤／題型／科目篩選
- LaTeX 公式編輯器（MathLive 虛擬數學鍵盤）
- 本機離線 OCR：圖片／剪貼簿／PDF 公式辨識為 LaTeX
- 考卷編輯器與即時 A4 多頁預覽
- 可自訂版面的範本系統與答案頁
- DOCX 匯出（Word 原生 Office Math 公式，可再編輯）
- 備份／還原與題庫 JSON 匯入匯出
- 完全離線，不需帳號，不收集資料

## 系統需求

| 項目 | 需求 |
|---|---|
| 作業系統 | Windows 10 版本 18362.0（1903）或更高，64 位元（x64） |
| 處理器 | x64（不支援 ARM64；ARM64 使用者請改用 GitHub Release 的 NSIS 版） |
| 記憶體 | 建議 4 GB 以上（OCR 推論時） |
| 儲存空間 | 約 500 MB（含 OCR 模型） |
| 其他 | Microsoft Edge WebView2 Runtime（Windows 11 與多數 Windows 10 已內建）；Visual C++ Runtime 由商店透過相依套件自動安裝 |

## 隱私說明

Examify Studio 完全在本機離線運作：

- 不收集、不傳輸、不分享任何個人資料；沒有帳號系統、沒有分析追蹤、沒有廣告。
- 題庫、考卷、範本與備份只保存在使用者自己的電腦上。
- OCR 在本機以 CPU 推論，圖片與文件內容不會上傳到任何伺服器。
- 程式不宣告網路存取能力（manifest 未宣告 internetClient）。

Partner Center 若要求隱私政策 URL，可使用 GitHub repo 內的本文件連結：
https://github.com/corn323/examify-studio/blob/main/docs/store-listing.md
（或維護者自有網站的隱私頁面，內容以上述說明為準。）

## 認證備註（Notes for certification）

- 本程式是封裝的完整信任桌面應用程式（Tauri 2 + Rust），功能與 GitHub Release 的 NSIS 版相同；上架主因是避開 Smart App Control 對未簽章安裝包的阻擋。
- 完全離線：無帳號、無伺服器、無網路行為，manifest 未宣告 internetClient。所有功能（題庫、OCR、考卷編輯、DOCX 匯出）不需登入即可完整測試。
- OCR 模型（RapidLaTeXOCR，MIT／Apache-2.0）與 ONNX Runtime 1.22（MIT）隨套件附帶，授權揭露在套件內 THIRD-PARTY-NOTICES.txt；OCR 為本機 CPU 推論，不下載任何程式碼或模型。
- MSVC runtime 透過 manifest 宣告的 Microsoft.VCLibs.140.00.UWPDesktop framework dependency 由商店交付，套件內不執行任何安裝程式。
- 資料保存在本機套件資料目錄；與 NSIS 版資料不互通，清單說明已提醒使用者先備份再匯入。
- 僅提供 x64 套件（ONNX Runtime 無 Windows ARM64 目標），系統需求已明示。

## 截圖清單（維護者在 Windows 上截取）

商店至少需要 1 張，建議 4–5 張，PNG、1366×768 或 1920×1080，實際操作畫面、不要用假資料敏感內容：

1. 題庫列表（有幾道範例題、標籤篩選）
2. 題目編輯器（公式編輯中，MathLive 鍵盤開啟）
3. OCR 工作區（圖片辨識結果與 LaTeX 預覽）
4. 考卷編輯器（A4 多頁預覽）
5. 範本／版面設定

另外商店圖示用 repo 內 `src-tauri/icons/StoreLogo.png`（300×300 需求時以 `icon.png` 縮放產生）。
