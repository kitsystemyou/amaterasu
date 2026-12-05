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
 └── amaterasu-core (Signal / Computed / Dispatcher / Geometry / Theme / Paint / A11y / Events)
```

---

## 2. リアクティブグラフ・テーマ・SDF ラスタライザ (`amaterasu-core`)

### 2.1 `Signal<T>` と `Computed<T>`
- `Signal<T>` は `Rc<RefCell<SignalInner<T>>>` で値を保持し、変更のたびに内部バージョンとスレッドローカルな `GLOBAL_GENERATION` をインクリメントします。
- `Computed<T>` はクロージャ実行中にスレッドローカルの依存記録スタック（`TRACKING_STACK`）を有効化し、読み取られた `Signal` のバージョンセルを自動収集します。
- 次回 `Computed::get()` 呼び出し時は、記録済み依存のバージョンに変化がなければ計算を実行せずキャッシュ値を返します。

### 2.2 スレッドセーフ `Dispatcher<M>`
- バックグラウンド処理から UI 状態を更新する際は `Dispatcher<M>`（内部は `Arc<Mutex<VecDeque<M>>>`）を利用します。
- `Win32Backend` 起動時には `PostMessageW(main_hwnd, WM_AMATERASU_WAKEUP, 0, 0)` を wakeup フックとして登録するため、ブロッキング中の `GetMessageW` を即座に起床させられます。

### 2.3 角丸スタイル・バリアント・Fluent インタラクティブ色トークン (`theme.rs`)
コントロールの形状、意味的バリアント、およびインタラクティブ状態に応じた配色をバックエンド非依存で解決するため、以下の型を提供しています。

- **`CornerStyle`**: コントロールやサーフェスコンテナの角丸形状を定義します。
  - `Sharp`: 直角（半径 `0.0` px）
  - `Rounded(u16)`: DIP 単位の角丸半径を指定（DPI スケールに応じて物理ピクセルへ変換し、短辺の半分以下にクランプ）
  - `Pill`: 短辺の半分を半径とするカプセル／スタジアム形状
  - `Circle`: 短辺の半分を半径とする真円形状
  - `CornerStyle::resolve_radius_px(width_px, height_px, dpi)` により、物理ピクセルサイズと `DpiScale` から描画用の物理半径を算出します。
- **`VisualVariant`**: コントロールの意味的スタイルを定義します。
  - `Standard`: 標準サーフェス塗り + 1 DIP 境界線
  - `Accent`: アクセントカラー塗り + 境界線なし
  - `Subtle`: 通常時は透明背景、ホバー／押下時のみハイライト
  - `Outline`: 透明背景 + 1 DIP 境界線
- **`ControlState` と `ControlPalette`**:
  - `ControlState` は `Normal` / `Hovered` / `Pressed` / `Disabled` の 4 状態を表します。
  - `FluentTokens::resolve_palette(variant, state)` は、`VisualVariant` と `ControlState` の組み合わせから `ControlPalette { fill, border, text, border_width_dip }` を解決します。
- **`FluentTokens` のインタラクティブ色トークン**:
  - ライト／ダークそれぞれのテーマ（`FluentTokens::for_theme(SystemTheme)`）に対し、基本トークン（`background`, `surface`, `accent`, `text_primary`, `text_secondary`, `border`, `focus_ring`）に加えて以下の状態別トークンを定義しています。
    - ホバー・押下（標準）: `surface_hover`, `surface_pressed`
    - ホバー・押下（アクセント）: `accent_hover`, `accent_pressed`
    - アクセント上テキスト: `text_on_accent`（ライト時は白 `rgb(255, 255, 255)`、ダーク時は明度の高いシアン系 `accent` 背景に対して十分なコントラストを確保するため濃色 `rgb(18, 24, 30)` を採用）
    - ホバー・押下（サブトル／アウトライン）: `subtle_hover`, `subtle_pressed`
    - 無効化状態: `disabled_bg`, `disabled_text`

### 2.4 純粋 Rust SDF アンチエイリアスラスタライザ (`paint.rs`)
標準 GDI の `RoundRect` 等で生じるジャギーを回避し、外部クレート依存なしで滑らかな角丸・ピル・円形を描画するため、`amaterasu-core/src/paint.rs` に純粋 Rust 製の符号付き距離場（Signed Distance Field: SDF）ラスタライザを実装しています。

- **`RoundedShapeSpec`**: 幅・高さ（物理ピクセル）、背景色 `backdrop`、塗り色 `fill`、境界線色 `border_color`、角丸半径 `corner_radius_px`、境界線幅 `border_width_px`、真円フラグ `is_circle`、および任意のフォーカスリング色 `focus_ring: Option<Color>` を指定します。
- **`rasterize_rounded_shape(spec, out_bgra)`**:
  - 各ピクセル中心 `(x + 0.5 - cx, y + 0.5 - cy)` において、円形（`px.hypot(py) - radius`）または角丸矩形（`rounded_box_sdf`）の符号付き距離 `dist` を評価します。
  - 境界幅 1px の範囲から外周カバレッジ `outer_cov`・内側カバレッジ `inner_cov`・境界線カバレッジ `border_cov` を算出し、`Color::blend_over` によって `backdrop` 上へ塗り・境界線・フォーカスリング（指定時はインセット `1.5` px、非指定時は `0.5` px）をアンチエイリアス合成します。
  - 出力は 32bpp リトルエンディアン BGRA（`0xAARRGGBB`、`Color::to_bgra_u32()`）として `out_bgra` バッファへ書き込まれます。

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

## 4. 宣言的ウィジェットと仮想ネイティブツリー Reconciler (`amaterasu-ui`)

### 4.1 角丸・バリアント・サーフェスウィジェット (`widget.rs`)
`NativeProps` には `corner_style: CornerStyle`、`variant: VisualVariant`、`surface_fill: bool` が含まれ、以下のウィジェットビルダー関数および `ViewNode` メソッドによって宣言的に指定できます。

- **ウィジェットビルダー**:
  - `button(text)`: デフォルトで `CornerStyle::Rounded(6)` を設定したプッシュボタン
  - `pill_button(text)`: `button(text).pill()` によるカプセル型ボタン
  - `circle_button(text, diameter_dip)`: `button(text).circle(diameter_dip)` による固定 DIP 直径の真円ボタン
  - `card()`: `v_stack().rounded(12).card_surface().padding(16.0)` による角丸 12 DIP のサーフェスカードコンテナ
  - `badge(text)`: `label(text).pill().card_surface()` によるピル型ステータスバッジ
  - `v_splitter()` / `h_splitter()`: ペイン分割用のドラッグ可能スプリッタ（`WidgetKind::Splitter`、`NativeProps::vertical` で垂直バー／水平バーを指定）。`on_drag(delta_dip)` / `on_drag_end()` ハンドラを備え、バックエンドからは `UiEvent::SplitterDragged { target, delta_dip }` / `UiEvent::SplitterDragEnded { target }` が発行されます。
  - `text_input(value)` / `checkbox(label, checked)`: それぞれ `CornerStyle::Rounded(6)` / `CornerStyle::Rounded(5)` を既定値として保持
- **`ViewNode` スタイル修飾メソッド**:
  - 形状系: `.rounded(radius_dip)`, `.pill()`, `.circle(diameter_dip)`, `.sharp()`, `.corner_style(CornerStyle)`
  - バリアント系: `.accent()`, `.subtle()`, `.outline()`, `.variant(VisualVariant)`
  - サーフェス系: `.card_surface()`（`props.surface_fill = true` を設定し、コンテナやラベルに背景カード／バッジ描画を有効化）

### 4.2 差分照合 (`Reconciler`)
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
| `card` / `badge` (`surface_fill`) | 子 `HWND` を生成せず、親ウィンドウの `WM_PAINT` 内で 32bpp `CreateDIBSection` + `rasterize_rounded_shape`（バッジ文字は `DrawTextW`）により描画 |
| `Label` / `Divider` | `STATIC` (`SS_ETCHEDHORZ` for Divider、通常 `Label` のみ生成) |
| `Button` (`button` / `pill_button` / `circle_button`) | `BUTTON` (`BS_OWNERDRAW`) + `GWLP_WNDPROC` サブクラス化 + `WM_DRAWITEM` で SDF + 32bpp `CreateDIBSection` 描画 |
| `Checkbox` | `BUTTON` (`BS_AUTOCHECKBOX`) |
| `TextInput` | `EDIT` (`ES_AUTOHSCROLL`, ネイティブ IME 対応) |
| `ListView` | `LISTBOX` (`LBS_NOTIFY` + `WS_VSCROLL`) |
| `Splitter` (`v_splitter` / `h_splitter`) | カスタムクラス `AmaterasuSplitterClass` (`splitter_wnd_proc` による `SetCapture` / `IDC_SIZEWE` / `IDC_SIZENS` ドラッグ) |
| レイアウト一括反映 | `BeginDeferWindowPos` / `DeferWindowPos` / `EndDeferWindowPos` + `RedrawWindow(..., RDW_ALLCHILDREN)` |
| UI フォント | `CreateFontW` (`Yu Gothic UI`, `CLEARTYPE_QUALITY`, DPI 連動高さ) + `WM_SETFONT` |
| `TrayIconSpec` | `Shell_NotifyIconW` (`NIM_ADD` / `NIM_MODIFY` / `NIM_DELETE`) |
| `HotkeySpec` | `RegisterHotKey` / `UnregisterHotKey` (`WM_HOTKEY`) |
| アクセシビリティ | ネイティブ HWND の標準 UI Automation プロバイダ + `NativeProps::effective_a11y_label()` |

### 5.1 オーナードローボタンとサブクラス化によるホバー追跡
- `WidgetKind::Button` は `BS_OWNERDRAW` スタイル付き `BUTTON` として生成し、`GWLP_WNDPROC` を `button_subclass_proc` へ差し替えてサブクラス化します（元のプロシージャと `NodeId`、`Arc<SharedBridge>` は `ButtonSubclassData` として `GWLP_USERDATA` に保持し、`WM_NCDESTROY` で解放します）。
- **ホバー追跡とカーソル制御**:
  - `WM_MOUSEMOVE`: 未ホバー状態からホバー状態へ遷移した際に `hovered = true` を設定し、`TrackMouseEvent`（`TME_LEAVE`）を登録したうえで `InvalidateRect` により再描画をトリガします。
  - `WM_MOUSELEAVE`: `hovered = false` に戻し、`InvalidateRect` で通常状態へ再描画します。
  - `WM_SETCURSOR`: 有効状態（`!props.disabled`）のボタンに対してハンドカーソル（`IDC_HAND`）を適用します。
- **オーナードロー描画 (`WM_DRAWITEM` -> `paint_owner_draw_button`)**:
  - `DRAWITEMSTRUCT` の `itemState`（`ODS_DISABLED`, `ODS_SELECTED`, `ODS_FOCUS`）と `hovered` フラグから `ControlState` とフォーカスリングの有無を決定します。
  - `find_backdrop_color` で親コンテナ（`card` 等）の背景色を解決し、`rasterize_rounded_shape` によって角丸・ピル・真円形状をアンチエイリアス付きで生成します。

### 5.2 32bpp `CreateDIBSection` ダブルバッファ描画・背景ブラシ切替・バッチ配置
- ウィンドウ背景およびボタン描画では、いずれもトップダウン 32bpp `BI_RGB` の DIB（`create_topdown_dib` による `CreateDIBSection`）とメモリ DC（`CreateCompatibleDC`）を用いたダブルバッファリングを行い、`WM_ERASEBKGND` で `1` を返して背景消去によるチラつきを抑制しています。
- **角丸カード・ピルバッジ (`WM_PAINT` -> `paint_main_window`)**:
  - `surface_fill == true` の `Container`（`card`）および `Label`（`badge`）は子 `HWND` を持たず、`SharedState::draw_order` に従って親ウィンドウのフレームバッファ（`frame_buf`）へ `rasterize_rounded_shape` + `blit_bgra_rect` で順番に合成されます。
  - ピルバッジのテキストは、フレームバッファを `CreateDIBSection` へコピーした後、メモリ DC 上で `SetBkMode(TRANSPARENT)` と `DrawTextW`（`DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS`）を用いて描画し、最後に `BitBlt(..., SRCCOPY)` で一括転送します。
  - ボタン側も同様に、SDF ラスタライズ結果を 32bpp DIB へコピーし、メモリ DC 上で `DrawTextW` によりラベルを描画してから `BitBlt` で `dis.hDC` へ転送します。
- **`WM_CTLCOLORSTATIC` / `WM_CTLCOLORBTN` によるカード内背景ブラシ切替と `WM_DRAWITEM` の両立**:
  - `SharedState` はライト／ダーク別のウィンドウ背景ブラシ（`light_bg_brush`, `dark_bg_brush`）およびカードサーフェスブラシ（`light_surface_brush`, `dark_surface_brush`）を保持しています。
  - `WM_CTLCOLORSTATIC | WM_CTLCOLORBTN` では、対象コントロールの `HWND` を `hwnd_to_node` から解決し、`find_backdrop_color` により `surface_fill == true` の祖先コンテナ（カード）内に配置されているかを判定します。カード内であれば `surface` 用ブラシと `tokens.surface` 背景色、カード外であれば `background` 用ブラシと `tokens.background` 背景色を返却することで、標準 `Label` や `Checkbox` の背景が親カードと一致します。
  - 一方、`Button` は `BS_OWNERDRAW` により `WM_DRAWITEM`（`paint_owner_draw_button`）で SDF + 32bpp `CreateDIBSection` 描画を行いますが、ここでも同一の `find_backdrop_color` を参照して `RoundedShapeSpec::backdrop` に `tokens.surface` または `tokens.background` を渡すため、カード内でもボタンのアンチエイリアス境界が破綻せず `WM_CTLCOLORBTN` の背景制御とシームレスに両立します。
- **`BeginDeferWindowPos` によるバッチレイアウト更新**:
  - `Win32Backend::apply_patches` では `Patch::SetLayout` を `layout_updates` へ収集し、`BeginDeferWindowPos` / `DeferWindowPos` / `EndDeferWindowPos`（`SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOCOPYBITS`）によって複数コントロールの移動・リサイズを単一トランザクションで適用します（`BeginDeferWindowPos` 失敗時は `SetWindowPos` へフォールバック）。更新完了後は `RedrawWindow(..., RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN)` で再描画を行います。

### 5.3 DPI 連動 `Yu Gothic UI` `HFONT`
- `create_dpi_font(dpi)` は `CreateFontW` を用いて `Yu Gothic UI`（`FW_NORMAL`, `DEFAULT_CHARSET`, `CLEARTYPE_QUALITY`）のフォントを生成します。フォント高さは `-((14.0 * dpi.scale_factor()).round() as i32).max(10)` として算出されます。
- コントロール生成時に `WM_SETFONT` で適用されるほか、`WM_DPICHANGED` を受信すると `refresh_dpi_font` が新しい DPI 用フォントを作成して全子コントロールへ `WM_SETFONT` を再送し、旧 `HFONT` を `DeleteObject` で破棄します。

### 5.4 `AmaterasuSplitterClass` によるドラッグ可能スプリッタ
- `WidgetKind::Splitter` は `Win32Backend::new` 時に登録した独自ウィンドウクラス `AmaterasuSplitterClass`（プロシージャ: `splitter_wnd_proc`）として生成し、`GWLP_USERDATA` に `SplitterHwndState`（`node_id`, `vertical_bar`, `dragging`, `hovered`, `last_screen_pos`）を保持します（`WM_NCDESTROY` で解放）。
- **カーソル・ドラッグ処理**:
  - `WM_SETCURSOR`: 有効時は `vertical_bar` に応じて `IDC_SIZEWE`（左右リサイズ）または `IDC_SIZENS`（上下リサイズ）、無効時は `IDC_ARROW` を設定します。
  - `WM_LBUTTONDOWN` / `WM_MOUSEMOVE` / `WM_LBUTTONUP` / `WM_CAPTURECHANGED`: `SetCapture` によりウィンドウ外へのドラッグを追跡し、スクリーン座標差分を `dpi.scale_factor()` で除算して `UiEvent::SplitterDragged { target, delta_dip }` を発行します。ドラッグ終了またはキャプチャ喪失時に `ReleaseCapture` および `UiEvent::SplitterDragEnded { target }` を発行し、ライブ再レイアウト用フック（`LIVE_STEP_HOOK`）を通じてモーダルドラッグ中も追従更新を行います。
  - `WM_MOUSEMOVE` / `WM_MOUSELEAVE` / `WM_PAINT`: `TrackMouseEvent(TME_LEAVE)` によるホバー追跡を行い、状態に応じた色（ドラッグ中は `tokens.accent`）と DPI 連動幅（通常 2 DIP、ホバー／ドラッグ中は 3 DIP）で中央グリップを描画します。

---

## 6. デュアルバックエンドによるテスト戦略

`PlatformBackend` トレイトにより、アプリケーションコードと `Win32Backend` が疎結合になっています。
`HeadlessBackend` と `TestSession` を利用することで、実ウィンドウを表示せずに以下を決定論的に検証できます。

1. ボタンクリック・チェックボックス切替・リスト選択・日本語テキスト入力時の状態遷移
2. `WidgetKey` 変更時の最小パッチ適用とコントロール存続
3. DPI 変更時（例: 96 DPI -> 144 DPI）の物理ピクセル再計算精度
4. OS ダーク/ライトテーマ切替時の `FluentTokens` 更新
5. 全操作可能コントロールの UI Automation ラベル設定有無
