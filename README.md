# Wox.Plugin.WordCount

Count words and text statistics (words, characters, non-space characters, lines, paragraphs) from typed text or the current selection. Rust WASM plugin for [Wox](https://github.com/Wox-launcher/Wox).

## Usage

- `wc <text>` or `wordcount <text>`: show statistics for the typed text.
- Select text and run Wox's selection query: shows statistics with the text as preview.
- Enter copies the statistics summary to the clipboard.
- Exposes the `count_text` plugin tool (input `text`, returns the counts).

## Build

```
cargo test
cargo build --target wasm32-wasip1 --release
make package
```

Requires Wox 2.5.2+.
