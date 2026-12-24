# Build from source

There is no installer yet. You need Git, the latest stable Rust and the build tools for your operating system. On Windows, use the MSVC toolchain with the Visual Studio C++ build tools and Windows SDK.

```sh
git clone https://github.com/tanzir71/burl.git
cd burl
cargo build --locked
```

The workspace currently builds the project skeleton and the site generator. To try the experimental terminal separately, see the [terminal spike](https://github.com/tanzir71/burl/tree/main/handover/spike).

## Preview the site

Run `cargo xtask site` in the repository. If you have Python 3, run `python -m http.server 8000 --bind 127.0.0.1 --directory docs` and open localhost on port 8000.
