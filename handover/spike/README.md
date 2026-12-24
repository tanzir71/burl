# Spike

Two small programs that prove the stack. Take from them freely, then leave this folder alone.

```
cargo run                    one shell in one window. Prints each mark it sees to stderr
cargo run --bin composer     the input box. Typeface follows the mode, Enter prints what it would do
cargo test                   the marks scanner
```

Linux needs `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libvulkan-dev` and `libfontconfig-dev`, or the names your system gives them. Windows needs the Visual Studio Build Tools and PowerShell 7.

| | |
|---|---|
| ![Terminal](terminal.png) | ![Composer](composer.png) |

**Left out on purpose:** wide characters, the 256-colour table, selection, scrollback, mouse, most keys, blocks. `TextAreaSizeRequest` answers with a fixed size. The nonce comes from the clock here and must come from the system's random source in the app. The composer guesses its mode from a list of six program names.
