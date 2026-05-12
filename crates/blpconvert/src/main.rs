//! Command line front-end for the [`blp`] crate.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};

/// Convert Blizzard BLP textures to PNG, BMP, JPG or TGA, and back again.
///
/// By default every input is treated as a BLP texture and decoded to the format
/// selected with `--format`. Pass `--encode` to run the conversion the other
/// way and pack an ordinary image into a BLP2 container.
///
/// Examples:
///
///   blpconvert texture.blp
///   blpconvert -f bmp samples/*.blp
///   blpconvert --encode -c dxt5 -m icon.png
///   blpconvert --info samples/Ability_Ambush.blp
#[derive(Debug, Parser)]
#[command(name = "blpconvert", version, about, long_about = None)]
struct Cli {
    /// Input files.
    #[arg(required = true, value_name = "FILE")]
    files: Vec<PathBuf>,

    /// Image format used when decoding BLP files.
    #[arg(short, long, value_enum, default_value = "png")]
    format: OutputFormat,

    /// Output file, or output directory when several inputs are given.
    #[arg(short, long, value_name = "PATH")]
    output: Option<PathBuf>,

    /// Mip level to decode, 0 being the largest.
    #[arg(short = 'l', long, default_value_t = 0)]
    level: usize,

    /// Print BLP metadata instead of converting.
    #[arg(short, long)]
    info: bool,

    /// Encode images into BLP instead of decoding BLP.
    #[arg(short, long)]
    encode: bool,

    /// Block compression used when encoding.
    #[arg(short = 'c', long, value_enum, default_value = "none")]
    compression: Compression,

    /// Generate a mipmap chain when encoding.
    #[arg(short, long)]
    mipmaps: bool,

    /// Print more detail; repeat for per-mip output.
    #[arg(short, long, action = clap::ArgAction::Count)]
    verbose: u8,
}

/// Image formats the decoder can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    /// Portable Network Graphics.
    Png,
    /// Windows bitmap.
    Bmp,
    /// JPEG.
    Jpg,
    /// Truevision TGA.
    Tga,
}

impl OutputFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Bmp => "bmp",
            Self::Jpg => "jpg",
            Self::Tga => "tga",
        }
    }
}

impl From<OutputFormat> for image::ImageFormat {
    fn from(format: OutputFormat) -> Self {
        match format {
            OutputFormat::Png => Self::Png,
            OutputFormat::Bmp => Self::Bmp,
            OutputFormat::Jpg => Self::Jpeg,
            OutputFormat::Tga => Self::Tga,
        }
    }
}

/// Pixel encodings the encoder can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Compression {
    /// Raw BGRA, lossless.
    #[value(name = "none", alias = "raw", alias = "uncompressed")]
    Uncompressed,
    /// DXT1, no alpha channel.
    #[value(name = "dxt1")]
    Dxt1,
    /// DXT3, explicit 4-bit alpha.
    #[value(name = "dxt3")]
    Dxt3,
    /// DXT5, interpolated 8-bit alpha.
    #[value(name = "dxt5")]
    Dxt5,
}

impl From<Compression> for blp::EncoderCompression {
    fn from(compression: Compression) -> Self {
        match compression {
            Compression::Uncompressed => Self::Uncompressed,
            Compression::Dxt1 => Self::Dxt1,
            Compression::Dxt3 => Self::Dxt3,
            Compression::Dxt5 => Self::Dxt5,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("blpconvert: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<()> {
    let mut failed = 0usize;

    for path in &cli.files {
        if let Err(error) = handle(path, cli) {
            eprintln!("blpconvert: {}: {error:#}", path.display());
            failed += 1;
        }
    }

    if failed > 0 {
        bail!("{failed} of {} file(s) failed", cli.files.len());
    }

    Ok(())
}

fn handle(path: &Path, cli: &Cli) -> Result<()> {
    let bytes = fs::read(path).with_context(|| format!("failed to read {}", path.display()))?;

    if cli.info {
        print_info(path, &bytes, cli.verbose)?;
        return Ok(());
    }

    if cli.encode { encode_file(path, &bytes, cli) } else { decode_file(path, &bytes, cli) }
}

fn decode_file(path: &Path, bytes: &[u8], cli: &Cli) -> Result<()> {
    let decoded = blp::decode_mip(bytes, cli.level)?;

    if cli.verbose > 0 {
        println!(
            "{}: {}x{} level {}, {} source bytes",
            path.display(),
            decoded.width,
            decoded.height,
            decoded.level,
            bytes.len()
        );
    }

    let target = output_path(path, cli, cli.format.extension())?;
    let image = image::RgbaImage::from_raw(decoded.width, decoded.height, decoded.rgba)
        .context("decoder produced a buffer that does not match the image size")?;

    let format: image::ImageFormat = cli.format.into();
    if format == image::ImageFormat::Jpeg {
        // The JPEG encoder has no alpha channel and rejects RGBA input.
        image::DynamicImage::ImageRgba8(image)
            .to_rgb8()
            .save_with_format(&target, format)
            .with_context(|| format!("failed to write {}", target.display()))?;
    } else {
        image
            .save_with_format(&target, format)
            .with_context(|| format!("failed to write {}", target.display()))?;
    }

    if cli.verbose > 0 {
        println!("wrote {}", target.display());
    }

    Ok(())
}

fn encode_file(path: &Path, bytes: &[u8], cli: &Cli) -> Result<()> {
    let source = image::load_from_memory(bytes)
        .with_context(|| format!("failed to decode {} as an image", path.display()))?
        .to_rgba8();
    let (width, height) = source.dimensions();

    let options = blp::EncodeOptions {
        compression: cli.compression.into(),
        mipmaps: if cli.mipmaps { blp::MipmapMode::Generate } else { blp::MipmapMode::None },
    };

    let file = blp::encode(source.as_raw(), width, height, &options)?;
    let target = output_path(path, cli, "blp")?;
    fs::write(&target, &file).with_context(|| format!("failed to write {}", target.display()))?;

    if cli.verbose > 0 {
        println!(
            "wrote {} ({}x{}, {:?}, {} bytes)",
            target.display(),
            width,
            height,
            options.compression,
            file.len()
        );
    }

    Ok(())
}

fn print_info(path: &Path, bytes: &[u8], verbose: u8) -> Result<()> {
    let info = blp::BlpInfo::parse(bytes)?;

    println!("{}", path.display());
    println!("  container : {}", if info.version == 1 { "BLP1" } else { "BLP2" });
    println!("  content   : {}", describe(&info));
    println!("  size      : {}x{}", info.width, info.height);
    println!("  alpha     : depth {}, type {}", info.alpha_depth, info.alpha_type);
    println!("  mip levels: {}", info.mip_levels);

    if verbose > 0 {
        for level in 0..info.mip_levels {
            let (width, height) = info.level_dimensions(level);
            println!(
                "    [{level:>2}] {width}x{height} at {} ({} bytes)",
                info.offsets[level], info.lengths[level]
            );
        }
    }

    Ok(())
}

fn describe(info: &blp::BlpInfo) -> String {
    match info.content {
        blp::Content::Jpeg => "JPEG stream".to_owned(),
        blp::Content::Palette => format!("palette, {} bit alpha", info.alpha_depth),
        blp::Content::Uncompressed => format!("uncompressed BGRA, {} bit alpha", info.alpha_depth),
        blp::Content::Dxt(kind) => {
            let name = match kind {
                blp::DxtKind::Dxt1 => "DXT1",
                blp::DxtKind::Dxt3 => "DXT3",
                blp::DxtKind::Dxt5 => "DXT5",
            };
            format!("{name}, {} bit alpha", info.alpha_depth)
        }
    }
}

fn output_path(input: &Path, cli: &Cli, extension: &str) -> Result<PathBuf> {
    let Some(output) = &cli.output else {
        return Ok(input.with_extension(extension));
    };

    if cli.files.len() > 1 || output.is_dir() {
        fs::create_dir_all(output)
            .with_context(|| format!("failed to create {}", output.display()))?;
        let stem = input.file_stem().context("input file has no name")?;
        return Ok(output.join(stem).with_extension(extension));
    }

    Ok(output.clone())
}
