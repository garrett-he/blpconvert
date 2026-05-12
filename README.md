# blpconvert

Converts Blizzard `BLP` textures — the container used by World of Warcraft,
Warcraft III and other games built on the same engine — to and from ordinary
images.

## Features

**Decoding** — `BLP1` and `BLP2` to PNG, BMP, JPG or TGA:

- `BLP2` with S3TC block compression (`DXT1`, `DXT3`, `DXT5`)
- `BLP2` with a 256-entry palette (0/1/4/8-bit alpha) and uncompressed BGRA
- `BLP1` with a palette and a 1-bit alpha plane, or a verbatim JPEG stream
- any individual mip level, not just the base one

**Encoding** — PNG, BMP, JPG or TGA to `BLP2`:

- lossless uncompressed BGRA (default)
- `DXT1`, `DXT3` or `DXT5` block compression
- optional mipmap chain down to 1x1

## Install

```sh
cargo install --path crates/blpconvert
```

Or build it locally:

```sh
just release      # target/release/blpconvert
```

## Usage

```sh
# BLP to PNG, output next to the input
blpconvert texture.blp

# pick a different output format
blpconvert -f bmp texture.blp

# batch convert a whole directory
blpconvert --output out textures/*.blp

# inspect metadata without converting
blpconvert --info --verbose texture.blp

# encode an image back into a BLP texture
blpconvert --encode icon.png
blpconvert --encode --compression dxt5 --mipmaps icon.png
```

```
Usage: blpconvert [OPTIONS] <FILE>...

Arguments:
  <FILE>...  Input files

Options:
  -f, --format <FORMAT>          Image format used when decoding BLP files [default: png]
                                 [possible values: png, bmp, jpg, tga]
  -o, --output <PATH>            Output file, or output directory when several inputs are given
  -l, --level <LEVEL>            Mip level to decode, 0 being the largest [default: 0]
  -i, --info                     Print BLP metadata instead of converting
  -e, --encode                   Encode images into BLP instead of decoding BLP
  -c, --compression <COMPRESSION>
                                 Block compression used when encoding [default: none]
                                 [possible values: none, dxt1, dxt3, dxt5]
  -m, --mipmaps                  Generate a mipmap chain when encoding
  -v, --verbose...               Print more detail; repeat for per-mip output
  -h, --help                     Print help
  -V, --version                  Print version
```

## Library

The `blp` crate is usable on its own:

```rust
let bytes = std::fs::read("texture.blp")?;
let image = blp::decode(&bytes)?;
println!("{}x{}", image.width, image.height);

let file = blp::encode(&image.rgba, image.width, image.height, &blp::EncodeOptions::new())?;
```

## Toolchain

Everything is driven through [`just`](https://github.com/casey/just):

```sh
just                # list every recipe
just check          # fmt-check + clippy + test + doc
just test           # cargo test --workspace
just clippy         # clippy with -D warnings
just fmt            # rustfmt
just run -- -f bmp texture.blp
just release        # optimised binaries
just coverage       # LCOV report (needs cargo-llvm-cov)
just audit          # advisory database (needs cargo-audit)
just deny           # licences and duplicates (needs cargo-deny)
just hooks          # install a pre-commit hook running `just check`
```

Pinned by `rust-toolchain.toml`, linted by `rustfmt.toml` / `clippy.toml`,
dependency policy in `deny.toml`, CI in `.github/workflows/`.

## Layout

```
crates/blp/             decoding and encoding, no CLI concerns
  src/header.rs         BLP1/BLP2 header parsing
  src/dxt.rs            S3TC block codec
  src/decode.rs         payload to RGBA8
  src/encode.rs         RGBA8 to BLP2
crates/blpconvert/      the command line front-end
```

## Testing

```sh
just test
```

`crates/blp/tests/roundtrip.rs` covers the lossless path, the DXT error bounds
and the error cases. `crates/blp/tests/synthetic.rs` builds `BLP1` and palettised
`BLP2` containers byte by byte, reaching the payload kinds the encoder never
writes — so the suite needs no binary fixtures.

## License

BSD 2-Clause, see [LICENSE](LICENSE).

The BLP format handling follows
[mitjafelicijan/blpconvert](https://github.com/mitjafelicijan/blpconvert) by
Mitja Felicijan.
