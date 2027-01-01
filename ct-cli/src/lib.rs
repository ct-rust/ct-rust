//! Command-line tools for CT volumes.
use clap::{
    Parser, Subcommand,
    builder::{PossibleValuesParser, TypedValueParser},
};
use ct_nifti::{Result, read, write};
use ct_process::{Plane, Projection};
use std::{path::PathBuf, process::ExitCode};

#[derive(Parser)]
#[command(
    name = "ct",
    bin_name = "ct",
    version,
    about = "Import classic and Enhanced DICOM CT and process 3-D NIfTI volumes",
    after_help = "Use .nii or .nii.gz for volumes and .png for previews. Output files must be new."
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate a synthetic CT phantom without patient data
    #[command(after_help = "Example: ct fake --seed 42 --shape 64,64,32 --output sample.nii.gz")]
    Fake {
        /// New .nii or .nii.gz file
        #[arg(short, long, default_value = "phantom.nii.gz")]
        output: PathBuf,
        /// Dimensions in voxels, in x,y,z order
        #[arg(long,value_name="X,Y,Z",default_value="128,128,64",value_parser=parse_shape)]
        shape: Shape,
        /// Repeatable noise seed
        #[arg(long, default_value_t = 0)]
        seed: u64,
    },
    /// Convert a CT file or single-series directory to NIfTI
    #[command(
        after_help = "Accepts native little-endian, RLE and JPEG Lossless CT. Use a dedicated directory with one regular stack. This does not anonymize pixel data."
    )]
    Import { input: PathBuf, output: PathBuf },
    /// Resample to an isotropic RAS+ grid with axes increasing right, anterior, superior
    Resample {
        input: PathBuf,
        output: PathBuf,
        /// Target spacing in millimetres
        #[arg(long)]
        spacing: f32,
        /// Sample discrete labels by nearest neighbour instead of linear interpolation
        #[arg(long)]
        labels: bool,
        /// Outside value (default -1000 for CT, 0 for labels)
        #[arg(long, allow_negative_numbers = true)]
        fill: Option<f32>,
    },
    /// Export a binary mask on the original CT grid as source-referenced DICOM SEG
    #[command(
        after_help = "Verify that the mask belongs to this source. Output contains linkable study, series, instance and frame identifiers."
    )]
    Seg {
        /// Original DICOM file or single-series directory
        source: PathBuf,
        /// NIfTI mask on the imported grid, before resampling
        mask: PathBuf,
        output: PathBuf,
        /// Use manual for hand-drawn masks or name the automatic algorithm
        #[arg(long)]
        algorithm: String,
    },
    /// Summarize intensities selected by a binary mask on the same grid
    Measure {
        input: PathBuf,
        mask: PathBuf,
        /// Emit a JSON object with null for unavailable measurements
        #[arg(long)]
        json: bool,
    },
    /// Show dimensions, voxel spacing and intensity statistics
    Info { input: PathBuf },
    /// Rewrite a volume as float32, optionally changing compression
    Convert { input: PathBuf, output: PathBuf },
    /// Export a windowed slice or slab to an 8-bit grayscale PNG
    Window {
        input: PathBuf,
        output: PathBuf,
        /// Voxel axes on screen, horizontal then vertical
        #[arg(long, default_value = "xy", value_parser = planes())]
        plane: Plane,
        /// Number of consecutive slices to combine
        #[arg(long, default_value_t = 1)]
        slab: usize,
        /// Reduce the slab before windowing
        #[arg(long, default_value = "max", value_parser = projections())]
        projection: Projection,
        /// Zero-based first slice of the slab (default centers the slab)
        #[arg(long)]
        slice: Option<usize>,
        /// Window center in input units
        #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
        center: f32,
        /// Window width in input units, at least 1
        #[arg(long, default_value_t = 2000.)]
        width: f32,
    },
    /// Scale intensities to [0, 1] (constant images become zero)
    Normalize { input: PathBuf, output: PathBuf },
    /// Write a binary mask where intensity is at least the cutoff
    Threshold {
        input: PathBuf,
        output: PathBuf,
        #[arg(long, allow_negative_numbers = true)]
        cutoff: f32,
    },
}

fn planes() -> impl TypedValueParser<Value = Plane> {
    PossibleValuesParser::new(["xy", "xz", "yz"]).map(|s| match s.as_str() {
        "xz" => Plane::Xz,
        "yz" => Plane::Yz,
        _ => Plane::Xy,
    })
}

fn projections() -> impl TypedValueParser<Value = Projection> {
    PossibleValuesParser::new(["max", "min", "mean"]).map(|s| match s.as_str() {
        "min" => Projection::Min,
        "mean" => Projection::Mean,
        _ => Projection::Max,
    })
}

#[derive(Clone)]
struct Shape([usize; 3]);

fn parse_shape(s: &str) -> std::result::Result<Shape, String> {
    let mut fields = s.split(',');
    let mut shape = [0; 3];
    for axis in &mut shape {
        *axis = fields
            .next()
            .and_then(|part| part.parse().ok())
            .ok_or("expected X,Y,Z")?;
    }
    if fields.next().is_some() {
        return Err("expected X,Y,Z".into());
    }
    ct_core::voxel_count(shape).map_err(|e| e.to_string())?;
    Ok(Shape(shape))
}

fn execute(command: Command) -> Result<()> {
    match command {
        Command::Fake {
            output,
            shape,
            seed,
        } => write(output, &ct_fake::phantom(shape.0, seed)?),
        Command::Import { input, output } => write(output, &ct_dicom::read(input)?),
        Command::Resample {
            input,
            output,
            spacing,
            labels,
            fill,
        } => {
            use ct_process::Interpolation;
            let (mode, background) = if labels {
                (Interpolation::Nearest, 0.)
            } else {
                (Interpolation::Linear, -1000.)
            };
            write(
                output,
                &ct_process::resample_ras(
                    &read(input)?,
                    spacing,
                    mode,
                    fill.unwrap_or(background),
                )?,
            )
        }
        Command::Seg {
            source,
            mask,
            output,
            algorithm,
        } => {
            ct_dicom::write_seg(source, &read(mask)?, output, &algorithm)?;
            Ok(())
        }
        Command::Measure { input, mask, json } => {
            let stats = ct_process::measure(&read(input)?, &read(mask)?)?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "count": stats.count, "volume_mm3":stats.volume_mm3,
                        "min":stats.min, "max":stats.max, "mean":stats.mean,
                        "sample_stddev":stats.sample_stddev,
                    })
                );
            } else {
                let show = |v: Option<f64>| {
                    v.map(|n| n.to_string())
                        .unwrap_or_else(|| "unavailable".to_owned())
                };
                println!(
                    "count: {}\nvolume (mm³): {}\nmin: {}\nmax: {}\nmean: {}\nsample standard deviation: {}",
                    stats.count,
                    show(stats.volume_mm3),
                    stats.min,
                    stats.max,
                    stats.mean,
                    show(stats.sample_stddev)
                );
            }
            Ok(())
        }
        Command::Info { input } => {
            let v = read(input)?;
            let stats = ct_process::stats(&v)?;
            let [x, y, z] = v.shape();
            let [dx, dy, dz] = v.geometry.spacing;
            let units = match v.geometry.units {
                1 => "m",
                2 => "mm",
                3 => "µm",
                _ => "unknown units",
            };
            println!(
                "shape: {x} × {y} × {z}\nspacing: {dx} × {dy} × {dz} {units}\nmin: {}\nmax: {}\nmean: {}",
                stats.min, stats.max, stats.mean
            );
            Ok(())
        }
        Command::Convert { input, output } => write(output, &read(input)?),
        Command::Window {
            input,
            output,
            slice,
            plane,
            slab,
            projection,
            center,
            width,
        } => {
            if output.extension().is_none_or(|ext| ext != "png") {
                return Err("expected a .png output file".into());
            }
            let volume = read(input)?;
            let [w, h, d] = plane.dimensions(volume.shape());
            if slab == 0 || slab > d {
                return Err(ct_core::Error::SliceOutOfBounds.into());
            }
            let start = slice.unwrap_or((d - slab).div_ceil(2));
            let end = start
                .checked_add(slab)
                .ok_or(ct_core::Error::SliceOutOfBounds)?;
            let pixels =
                ct_process::window_slab(&volume, plane, start..end, projection, center, width)?;
            let mut tmp = tempfile::NamedTempFile::new_in(
                output.parent().unwrap_or_else(|| std::path::Path::new(".")),
            )?;
            let mut encoder = png::Encoder::new(tmp.as_file_mut(), w.try_into()?, h.try_into()?);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&pixels)?;
            writer.finish()?;
            tmp.persist_noclobber(output).map_err(|err| err.error)?;
            Ok(())
        }
        Command::Normalize { input, output } => {
            let mut v = read(input)?;
            ct_process::normalize(&mut v)?;
            write(output, &v)
        }
        Command::Threshold {
            input,
            output,
            cutoff,
        } => {
            let mut v = read(input)?;
            ct_process::threshold(&mut v, cutoff)?;
            write(output, &v)
        }
    }
}

/// Run the command with process arguments. Runtime failures return status 1.
pub fn run() -> ExitCode {
    match execute(Args::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ct: {e}");
            ExitCode::FAILURE
        }
    }
}
