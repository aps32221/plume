# Plume（輕羽）

[English](README.md) | **繁體中文**

Plume 是用 Rust 從頭寫的瀏覽器渲染核心。給它 HTML、CSS 和 JavaScript，它會產生畫面，也可以提供能操作的 DOM。

裡面沒有 Blink、Gecko 或 WebKit 的程式碼。HTML 剖析、CSS、排版、繪圖、SVG 和 Canvas 2D 都是自己寫的，總共約 4 萬行，讀得完也改得動。

![由 Plume 畫出的頁面，包含多國文字、表情符號、flexbox、grid、表格、表單元件與 SVG](docs/sample.png)

*由 Plume 繪製，原始頁面是 [bench/pages/first.html](bench/pages/first.html)。*

## 為什麼用 Plume

- **體積小**：命令列工具是約 10 MB 的單一檔案，已包含引擎、JavaScript 與 WebAssembly。
- **容易嵌入**：核心直接把畫面寫進 `&mut [u32]` 緩衝區，不需要視窗、GPU 或網路。頁面對外的需求都經過 `Host` 這個介面，頁面能做什麼由你的程式決定。
- **節省記憶體**：在五個測試頁面上，用 Plume 製作的瀏覽器只用了 Edge 的 1/4 到 1/8。符合相同規則的元素共用同一份樣式，字型以記憶體映射讀取，圖片與字形快取都有上限。
- **成績公開**：下方列出官方 web-platform-tests 的結果，弱項也一併列出。測試版本固定，任何人都能重跑。
- **部分程式有證明**：像素混色、圖片索引、MP4 讀取與圖片記憶體上限的 Rust 程式碼，本身就以 Verus 證明。另有九個演算法的模型以 Lean 4 證明，大部分和記憶體與速度有關，包括快取上限、樣式共用、局部重算、模糊與執行緒分工，其中多數再以隨機測試和 Rust 程式比對。
- **自由使用**：MIT 或 Apache-2.0 任選，可以商業使用。

適合的用途包括把 HTML 轉成圖片、用 HTML 寫應用程式介面、自動檢查網頁，以及學習瀏覽器的運作方式。目前是 0.1 版，**還不能取代 Chrome 或 Firefox**，大型網站可能會排版不同或缺少功能，詳見[尚未支援](#尚未支援)。

## 快速開始

需要 [Rust](https://rustup.rs) 和 C 編譯器（用來編譯 QuickJS）。

```sh
git clone https://github.com/aps32221/plume
cd plume
cargo build --release      # 約 5 分鐘，改用 --profile fast 會快一些

# 把網頁轉成圖片（不執行腳本）
target/release/plume render 頁面.html -o 圖.png --size 1280x800

# 載入網頁並執行腳本，再計算一個運算式
target/release/plume run 頁面.html -e "document.title"
```

使用 `--profile fast` 時，執行檔在 `target/fast`。

## 當作函式庫使用

```toml
[dependencies]
plume = { git = "https://github.com/aps32221/plume" }
```

```rust
use plume::{css::media::MediaEnv, page::Page, paint::list::IRect, text::FontCx};
use std::rc::Rc;

fn main() {
    let env = MediaEnv { width: 800.0, height: 600.0, dppx: 1.0, dark: false };
    let html = "<h1 style='color:teal'>你好</h1>".as_bytes();
    let mut page = Page::from_bytes(
        html, "text/html;charset=utf-8", "about:blank".parse().unwrap(),
        Rc::new(FontCx::new()), env, false,
    );
    let mut pixels = vec![0u32; 800 * 600]; // 0x__RRGGBB
    page.render(&mut pixels, IRect::new(0, 0, 800, 600), 800, 1.0);
}
```

需要腳本、輸入事件或 iframe 時，請使用 `plume-js` 的 `View` 與 `Host`。

| Crate | 內容 |
|---|---|
| `crates/plume` | 剖析、樣式、排版與繪圖，不含腳本與網路 |
| `crates/plume-js` | DOM 與 Web API、事件、iframe、WebAssembly，以及嵌入用的介面 |
| `crates/plume-media` | 播放 MP4（H.264 與 AAC），使用 Windows 內建的解碼器 |
| `crates/plume-cli` | `plume` 指令：畫圖、執行腳本、執行測試 |

## 已支援的功能

- **HTML 與 XML**：完整的 WHATWG 斷詞與樹建構，以及各種舊式編碼
- **排版**：區塊、行內、浮動、flexbox、grid、表格、定位、由右至左的文字
- **繪圖**：漸層、陰影、濾鏡、遮罩、混合、變形、網頁字型、彩色表情符號
- **圖片**：PNG、JPEG、GIF、WebP、BMP、ICO 與 SVG，GIF、PNG 和 WebP 可播放動畫
- **腳本**：DOM、事件、`fetch`、WebSocket、Canvas 2D、自訂元素、各種 Observer、串流、WebAssembly

開發與本頁所有數字都在 Windows 上完成。字型搜尋已寫入 Linux 與 macOS 的路徑，但這兩個系統還沒有測試過，也不能播放影音。

## 標準符合度

測於 2026 年 12 月 25 日，使用固定版本的 web-platform-tests，範圍只含 [tools/fetch-testdata.sh](tools/fetch-testdata.sh) 列出的目錄。

| 測試 | 通過 | 比率 |
|---|---:|---:|
| HTML 斷詞（html5lib） | 7,042 / 7,042 | 100% |
| HTML 樹建構 | 3,898 / 3,898 | 100% |
| 排版：CSS 2 | 5,612 / 5,938 | 94.5% |
| 排版：較新的 CSS 模組 | 5,794 / 9,899 | 58.5% |
| 腳本：`url` | 9,553 / 10,690 | 89.4% |
| 腳本：`dom` | 9,591 / 12,138 | 79.0% |
| 腳本：`wasm/jsapi` | 843 / 1,079 | 78.1% |
| 腳本：`html/webappapis` | 754 / 1,448 | 52.1% |
| 腳本：`encoding` | 372,311 / 1,139,932 | 32.7% |
| 腳本：`domparsing` | 318 / 2,868 | 11.1% |

排版測試的做法是比對測試頁與參考頁的畫面，過程中沒有當機或逾時；`html/webappapis` 則有 3 個檔案當機。另有 2,925 項排版測試因為需要腳本或缺少參考頁而略過，不計入比率。較新的模組中，flexbox 為 79%，grid 為 36%。

## 速度與記憶體

Plume 的記憶體用量遠低於 Edge。建立頁面與改變樣式的時間和 Edge 相近，改變寬度或只改一處文字則比較慢。

比較對象是 Edge 160（Blink），環境為 Intel Core i5-9400F 與 Windows 11。每格為 Plume / Edge，數字越低越好。

| 頁面 | 元素數 | 記憶體（MB） | 建立（ms） | 改樣式（ms） | 改寬度（ms） | 改一處文字（ms） |
|---|---:|---:|---:|---:|---:|---:|
| 長篇文字 | 3,473 | **33** / 273 | **44** / 53 | **40** / 54 | 43 / **11** | 35 / **0.5** |
| 深層 DOM | 35,161 | **75** / 321 | 176 / **164** | **154** / 163 | 159 / **58** | 72 / **<0.1** |
| Flexbox 與 grid | 16,507 | **47** / 298 | 108 / **101** | 99 / **80** | 98 / **29** | 75 / **2.6** |
| 大型表格 | 18,008 | **51** / 357 | **106** / 140 | **94** / 125 | 97 / **63** | 67 / **57** |
| 維基百科條目 | 9,595 | **41** / 259 | 132 / **94** | 86 / **64** | 93 / **24** | 38 / **<0.1** |

- 每個頁面在兩個引擎中的元素數與 body 高度都相同。
- 記憶體是開啟該頁面時，整個瀏覽器的私有記憶體。Plume 這邊量的是以它製作的瀏覽器 Petrel，目前尚未公開。Edge 以無視窗模式執行，並分成多個互相隔離的行程，會多用記憶體，換來較高的安全性。
- Edge 的小幅更新快很多，因為它只重排受影響的部分。Plume 會縮小重算樣式的範圍，但仍會重新排版整頁。

重跑時間測試：`python bench/pages.py && python bench/compare.py`。腳本在 Windows 上執行，需要 Python 的 `playwright`，並先以 `playwright install` 安裝 Firefox 與 WebKit，因為它也會比較這兩個引擎。

## 尚未支援

- Shadow DOM、CSS 動畫與轉場、subgrid、直書
- Web Worker、WebGL、`contenteditable`、XPath、SVG 的 DOM 介面
- WebM、以 `<object>` 內嵌的文件、跨文件的 Blob

JavaScript 以直譯器執行，沒有 JIT，所以腳本很重的網頁會明顯比 V8 慢。

## 形式化證明

證明分成兩種，各自的範圍與仍需信任的部分寫在 [proofs/README.md](proofs/README.md)（英文）。

**程式碼本身**：[crates/plume-kernel](crates/plume-kernel/src/lib.rs) 收錄引擎實際執行的小函式，契約由 [Verus](https://github.com/verus-lang/verus) 直接對 Rust 原始碼檢查。做法參考 Anthropic 的 [Rattle](https://github.com/anthropics/rattle)。

| 函式 | 對所有符合前提的輸入都成立 |
|---|---|
| 像素混色 | 不用除法的快速算法，結果等於精確值四捨五入，而且色版之間不會溢位 |
| 圖片索引與分工 | 索引一定落在圖片內，每一列恰好屬於一條橫帶 |
| 在 MP4 檔中找出數字、區塊與取樣 | 任何內容都不會造成 panic，也不會讀到檔案外 |
| 圖片記憶體上限 | 除非單一畫面本身就需要更多，否則不超過預算；最久沒用的先丟，也不會多丟 |

**模型**：[proofs/Plume.lean](proofs/Plume.lean) 證明了九個演算法**模型**的性質，大部分和記憶體與速度有關，沒有使用 `sorry`。

**記憶體**

| 定理 | 內容 |
|---|---|
| `Sharing.same`、`Sharing.fewest` | 共用樣式不會改變結果；每種「規則與父元素」的組合只存一份，已經是最少 |
| `Caches.ceiling` | 不論程式跑多久，字形與文字快取最多只比上限多一筆 |
| `Budget.ceiling`、`Budget.keeps` | 解碼後的圖片不會超過預算，除非單一畫面本身就需要更多；畫面正在用的圖片不會被丟掉 |
| `Budget.oldest_first`、`Budget.lazy` | 最久沒用的圖片先丟，而且不會多丟 |
| `Lines.must_remember` | 單趟斷行必須記住目前已用的寬度，這個狀態省不掉 |

**速度**

| 定理 | 內容 |
|---|---|
| `Restyle.same`、`Restyle.local_work` | 局部重算樣式的結果和全部重算相同，計算次數不超過受影響範圍內的元素數 |
| `Restyle.stops` | 如果元素的新樣式對子元素來說沒有差別，重算就到此為止 |
| `Blur.same`、`Blur.linear` | 滑動加總的結果就是模糊的定義，每一趟中每個取樣最多 2 次加減，與半徑無關 |
| `Threads.even`、`Threads.twice` | 讓先做完的執行緒領下一條橫帶，完成時間最多是最佳分法的 2 倍 |
| `Caches.rare` | 新加入的內容超過整個快取的上限後，快取才會清空一次 |
| `Lines.must_read` | 斷行必須看過每個項目，所以線性時間無法再低 |

**正確性**

| 定理 | 內容 |
|---|---|
| `Lines.fewest`、`Lines.valid` | 貪婪斷行一定合法，而且行數最少 |
| `Margins.collapse_spec`、`Margins.strut_eq` | 只記兩個數，結果就等於 CSS 規範定義的邊界，不論巢狀多深 |
| `Bands.one_owner` | 多執行緒繪圖時，每一列像素恰好屬於一條橫帶 |

這些證明的範圍有限：

- 除了 `plume-kernel`，Rust 程式碼本身沒有經過證明，由 [crates/plume/tests/model.rs](crates/plume/tests/model.rs) 的隨機測試和模型比對。執行緒的分工與實際工作量不在測試範圍內。
- 模型經過簡化。模糊以整數計算，不含浮點誤差；執行緒模型不計啟動成本；`Restyle` 假設需要更新的樣式都已正確標記。
- 沒有證明整個引擎最快或最省記憶體，這部分請看上面的實測。

## 開發與測試

```sh
sh tools/fetch-testdata.sh                      # 下載測試資料，約 1.5 GB
cargo test --profile fast                       # 單元、模型與 html5lib 測試
cargo build --profile fast -p plume-cli
target/fast/plume reftest testdata/wpt          # 全部排版測試
target/fast/plume wpt testdata/wpt dom          # 單一目錄的腳本測試
bash tools/verify.sh                            # 檢查證明，使用 Verus 與 Lean 4
```

## 使用的其他專案

以下部分使用現成的專案：[QuickJS-ng](https://github.com/quickjs-ng/quickjs)（JavaScript，經 `rquickjs`）、`wasmi`（WebAssembly）、`swash`（字形輪廓與排列），以及 `unicode-bidi`、`encoding_rs`、`image`、`wuff`、`url` 和 `memmap2`。

## 授權

採用 [Apache License 2.0](LICENSE-APACHE) 或 [MIT](LICENSE-MIT) 雙授權，由使用者任選其一。只要保留著作權與授權聲明，就可以使用、修改和散布 Plume，包括用在商業產品。

除非另外聲明，提交到本專案的貢獻也會以這兩種授權釋出，不附加其他條件。
