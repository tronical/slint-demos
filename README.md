# slint-demos
Various demos showcasing UIs built with Slint

- [Flight Tracker](flight-tracker/): follow a flight across a globe of the earth that wgpu renders under a Slint UI.

## Web Builds

The demos run in the browser at <https://tronical.github.io/slint-demos/>, each under the name of its directory.

A push to `main` publishes them with GitHub Actions.
A directory with a `Cargo.toml` and an `index.html` is a demo, and `scripts/build-wasm.sh` builds it with `wasm-pack`.
A demo is built again only when a file in its directory changes.
