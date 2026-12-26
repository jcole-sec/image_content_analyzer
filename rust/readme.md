# The Rust build

The source of `image_analyzer`, the program that the [main readme](../readme.md) describes. This page is for those who change it.

## Parts

```mermaid
flowchart LR
    M[main.rs:<br>options and output] --> I[images.rs:<br>finds and reads images]
    M --> K[keywords.rs:<br>keyword file and search]
    M --> O[ocr.rs:<br>image to text]
    O -->|built in| C[ocrs crate<br>with two models]
    O -->|or| T[Tesseract program]
```

The built-in OCR is the [ocrs](https://github.com/robertknight/ocrs) crate. Its models are not part of this repository. `ocr.rs` holds the address they are downloaded from and the SHA-256 of the versions that the tests ran with.

## Build

Needs [Rust](https://rustup.rs/) 1.94 or later, which the ocrs crate asks for.

```
cargo build --release
```

The OCR is very slow without optimization, so `Cargo.toml` turns it on for the crates that the program uses, also in test builds.

## Tests

```
cargo test
```

Two more tests read the images in `test_images` with each OCR engine. They are skipped unless asked for:

```
cargo run -- --download-models --models models
IMAGE_ANALYZER_MODELS="$PWD/models" cargo test --test cli -- --ignored built_in
cargo test --test cli -- --ignored tesseract
```

The first needs the models, and the second the Tesseract program.
