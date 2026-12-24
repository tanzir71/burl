# Get Burl

@windows@[Download for Windows x64](@installer@). The installer is unsigned. Follow the [Code signing policy](../signing/) to check its SHA-256 before opening it. It installs for your Windows user. Open Burl from Start. Choose Save and start or press Esc for the terminal. PowerShell 7 is required for guided steps.

## Build from source

macOS and Linux are source builds only.@else@There is no installer yet.@end@ You need Git, the latest stable Rust and the build tools for your operating system. On Windows, use the MSVC toolchain with the Visual Studio C++ build tools and Windows SDK.

```sh
git clone https://github.com/tanzir71/burl.git
cd burl
cargo build --locked
```

On Windows, run `cargo run -p burl` from the repository to open a [terminal window](../terminal/) with threads, split panes and saved command blocks. Install PowerShell 7 for guided requests. The runner starts each step in a fresh process without loading your profile. The Linux build passed on Ubuntu 24.04 under WSL2. Building and launching the full app on macOS remains unverified.

## Preview the site

Run `cargo xtask site` in the repository. If you have Python 3, run `python -m http.server 8000 --bind 127.0.0.1 --directory docs` and open localhost on port 8000.
