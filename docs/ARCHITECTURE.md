# Amaterasu アーキテクチャ設計書

本書では、**Amaterasu** の内部設計および各クレートの責務、Win32/DWM/Shell API とのマッピング仕様、デュアルバックエンドによるテスト戦略について解説します。

---

## 1. クレート構成と依存関係

Amaterasu は外部クレート依存を一切持たず、純粋な `std` のみで構成された 5 つのクレートに責務を分離しています。

```text
amaterasu (ファサード / App ランナー / TestSession)
 ├── amaterasu-backend (PlatformBackend / HeadlessBackend / Win32Backend)
 ├── amaterasu-ui (ViewNode / WindowView / Reconciler / Patch)
 ├── amaterasu-layout (LayoutStyle / Flexbox Solver)
 └── amaterasu-core (Signal / Computed / Dispatcher / Geometry / Theme / A11y / Events)
```

---

## 2. 細粒度リアクティブグラフ (`amaterasu-core`)

### 2.1 `Signal<T>` と `Computed<T>`
- `Signal<T>` は `Rc<RefCell<SignalInner<T>>>` で値を保持し、変更のたびに内部バージョンとスレッドローカルな `GLOBAL_GENERATION` をインクリメントします。
- `Computed<T>` はクロージャ実行中にスレッドローカルの依存記録スタック（`TRACKING_STACK`）を有効化し、読み取られた `Signal` のバージョンセルを自動収集します。
- 次回 `Computed::get()` 呼び出し時は、記録済み依存のバージョンに変化がなければ計算を実行せずキャッシュ値を返します。

### 2.2 スレッドセーフ `Dispatcher<M>`
- バックグラウンド処理から UI 状態を更新する際は `Dispatcher<M>`（内部は `Arc<Mutex<VecDeque<M>>>`）を利用します。
- `Win32Backend` 起動時には `PostMessageW(main_hwnd, WM_AMATERASU_WAKEUP, 0, 0)` を wakeup フックとして登録するため、ブロッキング中の `GetMessageW` を即座に起床させられます。

---

## 3. Flexbox レイアウトと Per-Monitor DPI v2 (`amaterasu-layout`)

- すべての宣言的寸法は **96 DPI を基準とした論理ピクセル（DIP）** で記述します。
- `compute_layout(root, viewport)` は以下を解決します。
  - `FlexDirection::Row` / `Column`
  - `Dimension::Auto` / `Px(f32)` / `Percent(f32)`
  - `padding`、`margin`、`gap`
  - 余剰空間の `flex_grow` 配分および不足空間の `flex_shrink` 縮小
  - `JustifyContent`（`Start`, `Center`, `End`, `SpaceBetween`, `SpaceAround`）
  - `AlignItems`（`Start`, `Center`, `End`, `Stretch`）
- 算出された論理矩形 `Rect` は、`DpiScale::rect_to_physical` によってモニターの DPI（96 / 120 / 144 / 192 DPI 等）に応じた物理ピクセル矩形 `PhysicalRect` へ変換されます。

---

## 4. 仮想ネイティブツリー Reconciler (`amaterasu-ui`)

- `Reconciler::reconcile` は前回のツリー `ReconciledNode` と新しい `WindowView` を比較し、最小限の `Vec<Patch>` を生成します。
- **キー付き照合 (`WidgetKey`)**: 兄弟要素の追加・削除・並び替えが発生しても、同じ `WidgetKey` と `WidgetKind` を持つノードは同一 `NodeId`（つまり Win32 上では同一の `HWND`）を維持します。これによりテキスト入力中の IME 変換状態やフォーカスが失われません。
- **レイアウト差分抑制**: 計算結果の `(Rect, PhysicalRect)` が前回値と完全一致する場合、`SetLayout` パッチは出力されません。

---

## 5. Win32 / DWM / Shell / UIA マッピング (`amaterasu-backend`)

Windows 環境（`#[cfg(target_os = "windows")]`）では、`Win32Backend` が `Patch` を直接 Win32 API 呼び出しへ変換します。

| Amaterasu 要素 | Win32 / OS API マッピング |
| :--- | :--- |
| トップレベルウィンドウ | `RegisterClassExW` + `CreateWindowExW` + `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)` |
| `Backdrop` | `DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE (38), ...)` (`Mica=2`, `Acrylic=3`, `MicaAlt=4`) |
| `ThemeMode` | `DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE (20), ...)` + `FluentTokens` |
| `Label` / `Divider` | `STATIC` (`SS_ETCHEDHORZ` for Divider) |
| `Button` / `Checkbox` | `BUTTON` (`BS_PUSHBUTTON` / `BS_AUTOCHECKBOX`) |
| `TextInput` | `EDIT` (`ES_AUTOHSCROLL`, ネイティブ IME 対応) |
| `ListView` | `LISTBOX` (`LBS_NOTIFY` + `WS_VSCROLL`) |
| `TrayIconSpec` | `Shell_NotifyIconW` (`NIM_ADD` / `NIM_MODIFY` / `NIM_DELETE`) |
| `HotkeySpec` | `RegisterHotKey` / `UnregisterHotKey` (`WM_HOTKEY`) |
| アクセシビリティ | ネイティブ HWND の標準 UI Automation プロバイダ + `NativeProps::effective_a11y_label()` |

---

## 6. デュアルバックエンドによるテスト戦略

`PlatformBackend` トレイトにより、アプリケーションコードと `Win32Backend` が疎結合になっています。
`HeadlessBackend` と `TestSession` を利用することで、実ウィンドウを表示せずに以下を決定論的に検証できます。

1. ボタンクリック・チェックボックス切替・リスト選択・日本語テキスト入力時の状態遷移
2. `WidgetKey` 変更時の最小パッチ適用とコントロール存続
3. DPI 変更時（例: 96 DPI -> 144 DPI）の物理ピクセル再計算精度
4. OS ダーク/ライトテーマ切替時の `FluentTokens` 更新
5. 全操作可能コントロールの UI Automation ラベル設定有無
