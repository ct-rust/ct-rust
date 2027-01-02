//! Command-line tools for CT volumes.
use clap::{
    CommandFactory, Parser, Subcommand,
    builder::{PossibleValuesParser, TypedValueParser},
};
use ct_nifti::{Result, read, write};
use ct_process::{IslandSelection, Plane, Projection};
use std::{
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::LazyLock,
};

fn cli_name() -> &'static str {
    static NAME: LazyLock<&str> = LazyLock::new(|| {
        let exe = std::env::args_os().next().unwrap_or_default();
        match Path::new(&exe).file_stem() {
            Some(name) if name == "ct-cli" => "ct-cli",
            _ => "ct",
        }
    });
    *NAME
}

fn quick_start() -> String {
    let cli = cli_name();
    format!(
        "Try a synthetic scan
  {cli} fake --seed 42 --shape 64,64,32 -o demo.nii.gz
  {cli} info demo.nii.gz
  {cli} window demo.nii.gz demo.png

Use new output filenames. Run '{cli} help <COMMAND>' for examples."
    )
}

fn example(args: &str) -> String {
    format!("Example\n  {} {args}", cli_name())
}

#[derive(Parser)]
#[command(
    name = cli_name(),
    bin_name = cli_name(),
    version,
    about = "Import classic and Enhanced DICOM CT and process 3-D NIfTI volumes",
    after_help = quick_start()
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate a synthetic CT phantom without patient data
    #[command(after_help = example("fake --seed 42 --shape 64,64,32 -o sample.nii.gz\n\nWith no options, fake prints this help. Use -o to choose a new file.\nFor a synthetic DICOM study with a DICOMDIR index, use --dicom study\nin place of -o. Each run assigns fresh DICOM UIDs."))]
    Fake {
        /// New .nii or .nii.gz file
        #[arg(short, long, default_value = "phantom.nii.gz")]
        output: PathBuf,
        /// Create a new directory with classic CT slices and DICOMDIR
        #[arg(long, value_name = "DIR", conflicts_with = "output")]
        dicom: Option<PathBuf>,
        /// Dimensions in voxels, in x,y,z order
        #[arg(long,value_name="X,Y,Z",default_value="128,128,64",value_parser=parse_shape)]
        shape: Shape,
        /// Repeatable noise seed
        #[arg(long, default_value_t = 0)]
        seed: u64,
    },
    /// List CT series and declared dimensions without printing UIDs or filenames
    #[command(after_help = example("series study/ --json\n\nUse --series-number N on import, seg or import-seg for a unique number.\nUse --series-from FILE for an unnumbered or ambiguous series.\nListing does not validate pixel decoding or slice geometry."))]
    Series {
        /// CT file, DICOMDIR index or directory of DICOM files
        input: PathBuf,
        /// Include regular files in nested directories
        #[arg(short = 'r', long)]
        recursive: bool,
        /// Emit a JSON array of CT series
        #[arg(long)]
        json: bool,
    },
    /// Convert one CT series to NIfTI
    #[command(
        after_help = example("import series/ scan.nii.gz\n\nAccepts native little-endian CT and lossless RLE, JPEG, JPEG-LS (.80)\nand JPEG 2000 (.90). Keep output outside the source directory.\nPixel data may identify people.")
    )]
    Import {
        /// CT file, DICOMDIR or directory (one series unless selected)
        input: PathBuf,
        /// New .nii or .nii.gz volume in Hounsfield units
        output: PathBuf,
        #[command(flatten)]
        selection: SeriesArgs,
    },
    /// Resample to an isotropic RAS+ grid in millimetres
    #[command(after_help = example("resample scan.nii.gz aligned.nii.gz --spacing 1"))]
    Resample {
        /// NIfTI image or label map with a calibrated sform or qform
        input: PathBuf,
        /// New .nii or .nii.gz volume with right, anterior and superior axes
        output: PathBuf,
        /// Positive target spacing in millimetres
        #[arg(long, value_parser = parse_spacing)]
        spacing: f32,
        /// Sample discrete labels by nearest neighbour instead of linear interpolation
        #[arg(long)]
        labels: bool,
        /// Outside value (default -1000 for CT, 0 for labels)
        #[arg(long, allow_negative_numbers = true, value_parser = finite)]
        fill: Option<f32>,
    },
    /// Export binary masks on the original CT grid as DICOM SEG
    #[command(
        after_help = example("seg series/ mask.nii.gz region.dcm --add-mask second.nii.gz --algorithm \"ct threshold\"\n\nThe first mask is segment 1. Additional masks are numbered in order.\nVerify that each mask belongs to this source. Output retains linkable\nstudy, series, instance and frame identifiers.")
    )]
    Seg {
        /// Original CT file, DICOMDIR or directory (one series unless selected)
        source: PathBuf,
        /// NIfTI mask on the imported grid, before resampling
        mask: PathBuf,
        /// New DICOM SEG file
        output: PathBuf,
        /// Include another binary mask from the same algorithm (repeatable)
        #[arg(long, value_name = "MASK")]
        add_mask: Vec<PathBuf>,
        /// Use manual for hand-drawn masks or name the automatic algorithm
        #[arg(long)]
        algorithm: String,
        #[command(flatten)]
        selection: SeriesArgs,
    },
    /// List binary SEG numbers and counts without labels or identifiers
    #[command(after_help = example("segments region.dcm --json\n\nImport checks source references and geometry against the CT."))]
    Segments {
        /// Binary DICOM SEG file
        segmentation: PathBuf,
        /// Emit a JSON array in Segment Number order
        #[arg(long)]
        json: bool,
    },
    /// Restore one binary DICOM SEG mask on its referenced CT grid
    #[command(after_help = example("import-seg series/ region.dcm restored.nii.gz --segment-number 2\n\nUse the segments command to list available numbers."))]
    ImportSeg {
        /// Original CT file, DICOMDIR or directory (one series unless selected)
        source: PathBuf,
        /// Binary DICOM SEG file
        segmentation: PathBuf,
        /// New .nii or .nii.gz binary mask
        output: PathBuf,
        /// DICOM Segment Number (required for multiple segments)
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..))]
        segment_number: Option<u16>,
        #[command(flatten)]
        selection: SeriesArgs,
    },
    /// Report inclusive voxel bounds and the centroid of a binary mask
    #[command(after_help = example("locate mask.nii.gz --json\n\nVoxel coordinates are zero-based x,y,z. The centroid can fall outside\nthe mask. RAS coordinates require a coded transform and known units."))]
    Locate {
        /// Nonempty .nii or .nii.gz mask containing only zeros and ones
        mask: PathBuf,
        /// Emit JSON with null for unavailable physical coordinates
        #[arg(long)]
        json: bool,
    },
    /// Extract the box around a binary mask without resampling
    #[command(after_help = example("crop scan.nii.gz mask.nii.gz detail.nii.gz --margin 4\n\nTo crop the mask too, use it as both INPUT and MASK with the same margin."))]
    Crop {
        /// Input .nii or .nii.gz image or label map
        input: PathBuf,
        /// Nonempty binary mask on the same grid
        mask: PathBuf,
        /// New .nii or .nii.gz volume
        output: PathBuf,
        /// Extra voxels on each face, clipped at the volume boundary
        #[arg(long, default_value_t = 0)]
        margin: usize,
    },
    /// Place an edited binary crop back on its original grid
    #[command(after_help = example("uncrop-mask edited.nii.gz original.nii.gz full.nii.gz --margin 4\n\nSupply the full-size mask used to define the crop. Voxels outside the\nbox are zero. Verify the source before exporting SEG."))]
    UncropMask {
        /// Binary mask on the cropped grid
        cropped: PathBuf,
        /// Original nonempty mask used by crop
        original: PathBuf,
        /// New full-size .nii or .nii.gz mask
        output: PathBuf,
        /// Same voxel margin used for the crop
        #[arg(long, default_value_t = 0)]
        margin: usize,
    },
    /// Compare two binary masks using exact counts, Dice and Jaccard
    #[command(after_help = example("compare original.nii.gz full.nii.gz --difference changes.nii.gz --json\n\nBoth masks must share a grid. Two empty masks have zero differences\nand undefined overlap scores. A successful comparison exits 0 even if masks differ."))]
    Compare {
        /// First .nii or .nii.gz mask
        reference: PathBuf,
        /// Second .nii or .nii.gz mask
        candidate: PathBuf,
        /// Write a new binary mask of all differing voxels
        #[arg(long, value_name = "MASK")]
        difference: Option<PathBuf>,
        /// Emit JSON with null for undefined scores
        #[arg(long)]
        json: bool,
    },
    /// Summarize intensities selected by a binary mask on the same grid
    #[command(after_help = example("measure scan.nii.gz mask.nii.gz --json"))]
    Measure {
        /// NIfTI volume with the original intensities
        input: PathBuf,
        /// Nonempty NIfTI mask containing only zeros and ones
        mask: PathBuf,
        /// Emit a JSON object with null for unavailable measurements
        #[arg(long)]
        json: bool,
    },
    /// Show dimensions, voxel spacing and intensity statistics
    #[command(after_help = example("info scan.nii.gz --json"))]
    Info {
        /// Input .nii or .nii.gz volume
        input: PathBuf,
        /// Emit a JSON object with shape and spacing in x, y, z order
        #[arg(long)]
        json: bool,
    },
    /// Rewrite a volume as float32, optionally changing compression
    #[command(after_help = example("convert scan.nii scan.nii.gz"))]
    Convert {
        /// Input .nii or .nii.gz volume
        input: PathBuf,
        /// New .nii (uncompressed) or .nii.gz (gzip) volume
        output: PathBuf,
    },
    /// Export a windowed PNG with an optional mask overlay
    #[command(after_help = example("window scan.nii.gz slab.png --plane xz --slab 9 --projection max"))]
    Window {
        /// Input .nii or .nii.gz volume
        input: PathBuf,
        /// New .png preview
        output: PathBuf,
        /// Tint a matching binary NIfTI mask orange, combining hits across the slab
        #[arg(long)]
        mask: Option<PathBuf>,
        /// Voxel axes on screen, horizontal then vertical
        #[arg(long, default_value = "xy", value_parser = planes())]
        plane: Plane,
        /// Number of consecutive slices to combine
        #[arg(long, default_value = "1")]
        slab: NonZeroUsize,
        /// Reduce the slab before windowing
        #[arg(long, default_value = "max", value_parser = projections())]
        projection: Projection,
        /// Zero-based first slice of the slab (default centers the slab)
        #[arg(long)]
        slice: Option<usize>,
        /// Window center in input units
        #[arg(long, default_value_t = 0., allow_negative_numbers = true, value_parser = finite)]
        center: f32,
        /// Window width in input units, at least 1
        #[arg(long, default_value_t = 2000., value_parser = parse_width)]
        width: f32,
    },
    /// Scale intensities to [0, 1] (constant images become zero)
    #[command(after_help = example("normalize scan.nii.gz scaled.nii.gz"))]
    Normalize {
        /// Input .nii or .nii.gz volume
        input: PathBuf,
        /// New .nii or .nii.gz volume with scaled intensities
        output: PathBuf,
    },
    /// Select an inclusive intensity range as a binary mask
    #[command(after_help = example("threshold scan.nii.gz mask.nii.gz --cutoff 300 --upper 800"))]
    Threshold {
        /// Input .nii or .nii.gz volume
        input: PathBuf,
        /// New .nii or .nii.gz binary mask
        output: PathBuf,
        /// Inclusive lower bound in the input's intensity units
        #[arg(long, allow_negative_numbers = true, value_parser = finite)]
        cutoff: f32,
        /// Inclusive upper bound in the same units (default unbounded)
        #[arg(long, allow_negative_numbers = true, value_parser = finite)]
        upper: Option<f32>,
    },
    /// Keep face-connected regions of a binary mask
    #[command(after_help = example("islands mask.nii.gz region.nii.gz --largest\n\nOnly shared voxel faces connect regions. Ties favor the first voxel\nin storage order (x varies fastest, then y, then z)."))]
    Islands {
        /// Input .nii or .nii.gz mask containing only zeros and ones
        input: PathBuf,
        /// New .nii or .nii.gz mask on the same grid
        output: PathBuf,
        #[command(flatten)]
        selection: IslandArgs,
    },
}

#[derive(clap::Args)]
struct SeriesArgs {
    /// Include regular files in nested directories
    #[arg(short = 'r', long)]
    recursive: bool,
    /// Select a unique DICOM Series Number from the source
    #[arg(
        long,
        value_name = "N",
        allow_negative_numbers = true,
        conflicts_with = "series_from"
    )]
    series_number: Option<i32>,
    /// Select the series containing this CT instance in the source
    #[arg(long, value_name = "FILE")]
    series_from: Option<PathBuf>,
}

impl SeriesArgs {
    fn reader(&self) -> ct_dicom::SeriesReader<'_> {
        use ct_dicom::SeriesSelector;
        match (self.series_number, self.series_from.as_deref()) {
            (Some(n), _) => SeriesSelector::Number(n),
            (_, Some(path)) => SeriesSelector::FromFile(path),
            _ => SeriesSelector::Strict,
        }
        .reader(self.recursive)
    }
}

#[derive(clap::Args)]
#[group(required = true, multiple = false)]
struct IslandArgs {
    /// Keep a single largest region
    #[arg(long)]
    largest: bool,
    /// Keep the region containing this zero-based foreground voxel
    #[arg(long, value_name = "X,Y,Z", value_parser = parse_xyz)]
    seed: Option<[usize; 3]>,
    /// Keep every region with at least N voxels
    #[arg(long, value_name = "N")]
    min_size: Option<NonZeroUsize>,
}

fn finite(value: &str) -> std::result::Result<f32, &'static str> {
    value
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or("expected a finite number")
}

fn parse_spacing(value: &str) -> std::result::Result<f32, &'static str> {
    let n = finite(value)?;
    (n > 0.)
        .then_some(n)
        .ok_or("spacing must be greater than zero")
}

fn parse_width(value: &str) -> std::result::Result<f32, &'static str> {
    let n = finite(value)?;
    (n >= 1.)
        .then_some(n)
        .ok_or("window width must be at least 1")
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

fn parse_xyz(s: &str) -> std::result::Result<[usize; 3], String> {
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
    Ok(shape)
}

fn parse_shape(s: &str) -> std::result::Result<Shape, String> {
    let shape = parse_xyz(s)?;
    ct_core::voxel_count(shape).map_err(|e| e.to_string())?;
    Ok(Shape(shape))
}

fn show(v: Option<f64>) -> String {
    v.map(|n| n.to_string())
        .unwrap_or_else(|| "unavailable".to_owned())
}

fn execute(command: Command) -> Result<()> {
    match command {
        Command::Fake {
            output,
            dicom,
            shape,
            seed,
        } => {
            if let Some(dir) = dicom {
                match ct_dicom::write_phantom(dir, shape.0, seed) {
                    Err(ct_dicom::Error::Exists) => {
                        Err("output already exists, choose a new directory with --dicom".into())
                    }
                    result => Ok(result?),
                }
            } else {
                // Avoid building the volume for an occupied path. The writer
                // also enforces no-clobber if the path appears during generation.
                if output.try_exists()? {
                    if output == Path::new("phantom.nii.gz") {
                        return Err(
                            "phantom.nii.gz already exists, choose a new filename with --output"
                                .into(),
                        );
                    }
                    return Err("output already exists, choose a new filename with --output".into());
                }
                write(output, &ct_fake::phantom(shape.0, seed)?)
            }
        }
        Command::Series {
            input,
            json,
            recursive,
        } => {
            let records = if recursive {
                ct_dicom::list_series_recursive(input)?
            } else {
                ct_dicom::list_series(input)?
            };
            let kind = |s: &ct_dicom::SeriesInfo| if s.enhanced { "enhanced" } else { "classic" };
            if json {
                let values: Vec<_> = records
                    .iter()
                    .map(|s| {
                        serde_json::json!({
                            "series_number":s.number, "unique_number":s.unique_number,
                            "kind":kind(s), "files":s.files, "shape":s.shape,
                        })
                    })
                    .collect();
                println!("{}", serde_json::Value::Array(values));
            } else if records.is_empty() {
                println!("No CT series found.");
            } else {
                println!("Series number   CT type    Files   Columns × rows × frames");
                for s in &records {
                    let number = s
                        .number
                        .map_or_else(|| "missing".to_owned(), |n| n.to_string());
                    let [w, h, d] = s.shape;
                    let hint = if s.unique_number {
                        ""
                    } else {
                        "   use --series-from FILE"
                    };
                    println!(
                        "{number:<15} {:<10} {:<7} {w} × {h} × {d}{hint}",
                        kind(s),
                        s.files
                    );
                }
            }
            Ok(())
        }
        Command::Import {
            input,
            output,
            selection,
        } => write(output, &selection.reader().read(input)?),
        Command::Segments { segmentation, json } => {
            let records = ct_dicom::list_segments(segmentation)?;
            if json {
                let values: Vec<_> = records.iter().map(|s| serde_json::json!({
                    "segment_number": s.number, "frames": s.frames, "foreground_voxels": s.foreground_voxels
                })).collect();
                println!("{}", serde_json::Value::Array(values));
            } else {
                println!("Segment number   Frames   Foreground voxels");
                for s in records {
                    println!("{:<16} {:<8} {}", s.number, s.frames, s.foreground_voxels);
                }
            }
            Ok(())
        }
        Command::ImportSeg {
            source,
            segmentation,
            output,
            segment_number,
            selection,
        } => {
            let reader = selection.reader();
            let mask = match segment_number {
                Some(n) => reader.read_segment(source, segmentation, n)?,
                None => reader.read_seg(source, segmentation)?,
            };
            write(output, &mask)
        }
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
            add_mask,
            output,
            algorithm,
            selection,
        } => {
            let first = read(mask)?;
            let [w, h, d] = first.shape();
            let frames = d
                .checked_mul(1 + add_mask.len())
                .ok_or(ct_dicom::Error::Size)?;
            ct_core::voxel_count([w, h, frames])?;
            let mut masks = vec![first];
            for path in add_mask {
                let next = read(path)?;
                if next.shape() != masks[0].shape() || next.geometry != masks[0].geometry {
                    return Err(ct_dicom::Error::Mask.into());
                }
                masks.push(next);
            }
            selection
                .reader()
                .write_segments(source, &masks, output, &algorithm)?;
            Ok(())
        }
        Command::Locate { mask, json } => {
            let region = ct_process::locate(&read(mask)?)?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "count": region.count,
                        "min_voxel": region.min_voxel,
                        "max_voxel": region.max_voxel,
                        "centroid_voxel": region.centroid_voxel,
                        "centroid_ras_mm": region.centroid_ras_mm,
                    })
                );
            } else {
                let ras = region
                    .centroid_ras_mm
                    .map(|xyz| format!("{xyz:?}"))
                    .unwrap_or_else(|| "unavailable".to_owned());
                println!(
                    "count: {}\nvoxel bounds (x,y,z inclusive): {:?} to {:?}\ncentroid (voxel): {:?}\ncentroid (RAS mm): {}",
                    region.count, region.min_voxel, region.max_voxel, region.centroid_voxel, ras
                );
            }
            Ok(())
        }
        Command::Crop {
            input,
            mask,
            output,
            margin,
        } => {
            let image = read(&input)?;
            let labels = (input != mask).then(|| read(mask)).transpose()?;
            let cropped = ct_process::crop(&image, labels.as_ref().unwrap_or(&image), margin)?;
            write(output, &cropped)
        }
        Command::UncropMask {
            cropped,
            original,
            output,
            margin,
        } => {
            let mut full = read(original)?;
            ct_process::uncrop_mask(&mut full, &read(cropped)?, margin)?;
            write(output, &full)
        }
        Command::Compare {
            reference,
            candidate,
            difference,
            json,
        } => {
            let reference = read(reference)?;
            let mut candidate = read(candidate)?;
            let result = if let Some(output) = difference {
                let counts = ct_process::compare_and_diff(&reference, &mut candidate)?;
                write(output, &candidate)?;
                counts
            } else {
                ct_process::compare_masks(&reference, &candidate)?
            };
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "intersection": result.intersection,
                        "union": result.union(),
                        "reference_only": result.reference_only,
                        "candidate_only": result.candidate_only,
                        "difference": result.difference(),
                        "dice": result.dice(),
                        "jaccard": result.jaccard(),
                    })
                );
            } else {
                println!(
                    "intersection: {}\nunion: {}\nreference only: {}\ncandidate only: {}\ndifference: {}\nDice: {}\nJaccard: {}",
                    result.intersection,
                    result.union(),
                    result.reference_only,
                    result.candidate_only,
                    result.difference(),
                    show(result.dice()),
                    show(result.jaccard())
                );
            }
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
        Command::Info { input, json } => {
            let v = read(input)?;
            let stats = ct_process::stats(&v)?;
            let [x, y, z] = v.shape();
            let [dx, dy, dz] = v.geometry.spacing;
            let units = match v.geometry.units {
                1 => Some("m"),
                2 => Some("mm"),
                3 => Some("µm"),
                _ => None,
            };
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "shape": v.shape(),
                        "spacing": v.geometry.spacing,
                        "units": units,
                        "voxel_count": v.voxels().len(),
                        "min": stats.min, "max": stats.max, "mean": stats.mean,
                    })
                );
                return Ok(());
            }
            let units = units.unwrap_or("unknown units");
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
            mask,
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
            let slab = slab.get();
            if slab > d {
                return Err(format!("--slab must be between 1 and {d} for this plane").into());
            }
            let last = d - slab;
            let start = slice.unwrap_or(last.div_ceil(2));
            if start > last {
                return Err(format!(
                    "--slice must be between 0 and {last} for this plane with --slab {slab}"
                )
                .into());
            }
            let end = start + slab;
            let (pixels, color) = if let Some(mask) = mask {
                (
                    ct_process::window_overlay(
                        &volume,
                        &read(mask)?,
                        plane,
                        start..end,
                        projection,
                        center,
                        width,
                    )?,
                    png::ColorType::Rgb,
                )
            } else {
                (
                    ct_process::window_slab(&volume, plane, start..end, projection, center, width)?,
                    png::ColorType::Grayscale,
                )
            };
            let mut tmp = tempfile::NamedTempFile::new_in(
                output.parent().unwrap_or_else(|| std::path::Path::new(".")),
            )?;
            let mut encoder = png::Encoder::new(tmp.as_file_mut(), w.try_into()?, h.try_into()?);
            encoder.set_color(color);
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
            upper,
        } => {
            let mut v = read(input)?;
            ct_process::threshold_range(&mut v, cutoff, upper.unwrap_or(f32::MAX))?;
            write(output, &v)
        }
        Command::Islands {
            input,
            output,
            selection,
        } => {
            let mode = match (selection.largest, selection.seed, selection.min_size) {
                (true, None, None) => IslandSelection::Largest,
                (false, Some(seed), None) => IslandSelection::Seed(seed),
                (false, None, Some(min)) => IslandSelection::MinSize(min),
                _ => unreachable!("clap requires exactly one island selection"),
            };
            let mut v = read(input)?;
            ct_process::filter_islands(&mut v, mode)?;
            write(output, &v)
        }
    }
}

/// Bare invocations of the CLI or `fake` print long help and exit successfully.
pub fn run() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().collect();
    if args.len() == 1 || (args.len() == 2 && args[1] == "fake") {
        args.push("--help".into());
    }
    let command = Args::parse_from(args).command;
    if let Command::Threshold {
        cutoff,
        upper: Some(upper),
        ..
    } = &command
        && upper < cutoff
    {
        let mut cli = Args::command();
        cli.build();
        cli.find_subcommand_mut("threshold")
            .unwrap()
            .error(
                clap::error::ErrorKind::ValueValidation,
                "--upper must be at least --cutoff",
            )
            .exit();
    }
    match execute(command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}: {e}", cli_name());
            ExitCode::FAILURE
        }
    }
}
