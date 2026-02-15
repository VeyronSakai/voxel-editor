# Voxel Editor

MagicaVoxel ライクなボクセルエディタ。Rust + wgpu + egui で構築。

## プロジェクト仕様

詳細な仕様は `docs/spec.md` を参照すること。

## ルール

- Rust Edition 2021、stable toolchain を使用
- `cargo fmt` と `cargo clippy` を常に通すこと
- pub な関数・構造体には `///` ドキュメントコメントを付ける
- エラー処理は Result 型で行い、unwrap() はテストコードに限定
- unsafe は最小限にし、理由をコメントで記載

## 技術スタック

wgpu, egui/eframe, glam, dot_vox, serde, bincode, tracing, anyhow, thiserror, rfd, bytemuck
