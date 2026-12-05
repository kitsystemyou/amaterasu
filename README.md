# Amaterasu

[![CI](https://github.com/kitsystemyou/amaterasu/actions/workflows/ci.yml/badge.svg)](https://github.com/kitsystemyou/amaterasu/actions/workflows/ci.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#ライセンス)

**Amaterasu** は、WebView を使わず、純粋な Rust の宣言的・リアクティブ API で Windows 11 ネイティブアプリケーションを構築するためのフレームワークです。

Win32 ネイティブコントロール（HWND）を仮想ツリー差分エンジン（Reconciler）で最小更新し、**日本語 IME・UI Automation アクセシビリティ・極小バイナリ**と、**Flexbox レイアウト・Mica/Acrylic・Per-Monitor DPI v2・ヘッドレス UI 自動テスト**を両立します。

---

## なぜ Amaterasu なのか？（既存フレームワークとの比較）

| 特徴 | WinUI 3 (`windows-rs`) | WinSafe / NWG | GPUI / egui | Slint | Tauri | **Amaterasu** |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 描画基盤 | XAML / WinRT | Win32 HWND | GPU 独自描画 | 独自描画 / DSL | WebView2 | **Win32 HWND (最小差分適用)** |
| 記述スタイル | 命令的 COM/WinRT | 命令的メッセージ処理 | Rust 宣言的 | `.slint` 独自 DSL | HTML / CSS / JS | **純粋 Rust 宣言的 + Signal** |
| 外部クレート依存 | 多い (WinRT バインディング) | あり | 多い | あり (商用時ライセンス考慮) | 非常に多い | **ゼロ（`std` + 直接 Win32 FFI）** |
| 日本語 IME / UIA | 標準対応 | 標準対応 | 要カスタム実装 | 対応 | WebView 依存 | **ネイティブ標準対応** |
| Windows 11 統合 | 標準対応 | 手動 `unsafe` | 手動 `unsafe` | 限定的 | JS プラグイン経由 | **宣言的 API (Mica/Dark/Tray/Hotkey)** |
| ヘッドレス UI テスト | 困難 | 困難 | 限定的 | 一部可 | E2E ブラウザ必要 | **組込 `TestSession` で決定論的検証** |

---

## アーキテクチャ概要

```text
+-----------------------------------------------------------------------+
|                       Application Code (Pure Rust)                    |
|   Signal<T> / Computed<T> / Dispatcher<M> / WindowView / TestSession  |
+-----------------------------------+-----------------------------------+
                                    |
                                    v
+-----------------------------------------------------------------------+
|                         amaterasu-ui (Reconciler)                     |
|   ViewNode Diffing (WidgetKey)  --->  Patch Stream (Create/Update)    |
+-------------------+-----------------------------------+---------------+
                    |                                   |
                    v                                   v
+-----------------------------------+   +-------------------------------+
|      amaterasu-layout (DIP)       |   |       amaterasu-core          |
|  Pure-Rust Flexbox + DPI v2 Scale |   | Signals, FluentTokens, A11y   |
+-------------------+---------------+   +---------------+---------------+
                    |                                   |
                    +-----------------+-----------------+
                                      |
                                      v
+-----------------------------------------------------------------------+
|                      amaterasu-backend (PlatformBackend)              |
+----------------------------------+------------------------------------+
|       Win32Backend (Windows)     |      HeadlessBackend (CI / Linux)  |
|  user32 / dwmapi / shell32 FFI   |  In-memory tree, DPI/Theme/IME sim |
+----------------------------------+------------------------------------+
```

---

## 主な機能

1. **細粒度リアクティブ状態管理 (`amaterasu-core`)**
   - `Signal<T>` と自動依存追跡付きメモ化 `Computed<T>`。
   - ワーカースレッドから UI スレッドへ安全にメッセージを送る `Dispatcher<M>`（Windows では `PostMessageW` でメッセージループを即座に起床）。
2. **Per-Monitor DPI v2 対応 Flexbox エンジン (`amaterasu-layout`)**
   - 96 DPI 基準の論理ピクセル（DIP）で `v_stack` / `h_stack` / `flex_grow` / `padding` / `gap` / `JustifyContent` / `AlignItems` を計算し、モニターごとの物理ピクセル矩形へ自動変換。
3. **ネイティブ仮想ツリー Reconciler (`amaterasu-ui`)**
   - `WidgetKey` による安定したコントロール再利用。入力中フォーカスの破壊や不要な HWND 再生成を防ぎます。
4. **Windows 11 OS 統合の宣言的サポート**
   - `Backdrop::Mica` / `MicaAlt` / `Acrylic`、`ThemeMode::System` と `FluentTokens`、`TrayIconSpec`、`HotkeySpec` を `WindowView` に宣言するだけで統合。
5. **デュアルバックエンド (`Win32Backend` + `HeadlessBackend`)**
   - `TestSession` を使うことで、Linux/WSL や CI 環境でもクリック・日本語 IME 入力・DPI 変化・ダークモード切替・アクセシビリティラベルを高速に自動検証できます。

---

## 導入方法（外部プロジェクトから crate として利用する）

`Cargo.toml` に Git 依存として `amaterasu` を追加するだけで利用できます（外部クレート依存ゼロ・MSRV Rust 1.85 / Edition 2024）。

```toml
[dependencies]
amaterasu = { git = "https://github.com/kitsystemyou/amaterasu", branch = "main" }
```

必要なサブクレートのみを個別に利用することも可能です（例: `amaterasu-core`, `amaterasu-layout`, `amaterasu-ui`, `amaterasu-backend`）。

---

## クイックスタート

```rust
use amaterasu::prelude::*;

fn main() -> Result<(), BackendError> {
    let count = Signal::new(0);

    App::new(count, |count, ctx| {
        let inc = count.clone();
        WindowView::new(
            "Amaterasu Counter",
            400.0,
            220.0,
            v_stack()
                .padding(16.0)
                .gap(12.0)
                .child(label(format!("Count: {} (DPI {})", count.get(), ctx.dpi.dpi())).key("lbl"))
                .child(
                    button("Increment")
                        .key("inc")
                        .a11y_label("Increment counter")
                        .on_click(move || inc.update(|n| *n += 1)),
                ),
        )
        .backdrop(Backdrop::Mica)
        .theme_mode(ThemeMode::System)
    })
    .run()
}
```

---

## モダンな丸形デザイン・Fluent バリアント

`button` はデフォルトで 6 DIP の角丸が適用され、用途に応じてピル型・正円型・角丸カード・ピルバッジを宣言的に組み合わせることができます。Windows 上では純粋 Rust の SDF（符号付き距離場）ラスタライザと `CreateDIBSection` により、ジャギーのない滑らかな輪郭とホバー／押下エフェクトを描画します。

```rust
use amaterasu::prelude::*;

let ui = card() // 12 DIP 角丸の Fluent サーフェスカード
    .gap(12.0)
    .child(badge("Ready").accent()) // ピル型ステータスバッジ
    .child(
        h_stack()
            .gap(8.0)
            .child(circle_button("▶", 40.0).accent()) // 正円ボタン
            .child(pill_button("Generate").accent())   // カプセル型ボタン
            .child(pill_button("0.75x").subtle())      // ホバー時ハイライト
            .child(button("Cancel").rounded(8).outline()),
    );
```

---

## ビルド・テストコマンド

```bash
# ワークスペース全体のテスト実行（ユニットテスト・統合テスト・Docテスト）
cargo test --workspace

# フォーマット・Clippy・ドキュメント生成チェック
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# サンプルアプリの実行（Linux/WSL 環境ではヘッドレスプレビューとして動作）
cargo run --example counter
cargo run --example todo_app
cargo run --example headless_test_demo
cargo run --example modern_rounded
```

---

## ドキュメント

- [アーキテクチャ設計書](docs/ARCHITECTURE.md)
- [初期構築コスト試算レポート](docs/INITIAL_BUILD_COST_REPORT.md)

---

## ライセンス

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
