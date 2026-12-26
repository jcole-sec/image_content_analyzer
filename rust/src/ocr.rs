//! Turns an image into text, with one of two engines:
//!
//! - the built-in one, the ocrs crate, which needs two model files but no other program
//! - the Tesseract program, if it is installed
//!
//! The built-in engine reads the Latin alphabet only.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use image::{DynamicImage, RgbImage};
use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use sha2::{Digest, Sha256};

/// Where the author of ocrs publishes the models
const MODELS_URL: &str = "https://ocrs-models.s3-accelerate.amazonaws.com";

/// The model files, with the SHA-256 of the versions that this program was tested with
pub const MODELS: [(&str, &str); 2] = [
    ("text-detection.onnx", "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe"),
    ("text-recognition.onnx", "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5"),
];

/// The models inside the program, in the order of `MODELS`, if it was built with the feature bundled-models
#[cfg(feature = "bundled-models")]
const BUNDLED: Option<[&[u8]; 2]> = Some([
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/models/text-detection.onnx")),
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/models/text-recognition.onnx")),
]);
#[cfg(not(feature = "bundled-models"))]
const BUNDLED: Option<[&[u8]; 2]> = None;

/// No model is near this size, so a longer answer is not a model
const MAX_MODEL_SIZE: u64 = 100 * 1024 * 1024;

/// Where Tesseract is installed on Windows, which does not put it on the PATH
const TESSERACT_ON_WINDOWS: &str = "C:\\Program Files\\Tesseract-OCR\\tesseract.exe";

pub enum Engine {
    BuiltIn(Box<OcrEngine>),
    Tesseract(PathBuf),
}

/// The folder of the models if none is given: "models" beside the program
pub fn default_models_directory() -> PathBuf {
    let program = std::env::current_exe().ok();
    program.as_deref().and_then(Path::parent).unwrap_or(Path::new(".")).join("models")
}

/// Whether the program holds the models itself
pub fn models_bundled() -> bool {
    BUNDLED.is_some()
}

pub fn models_present(directory: &Path) -> bool {
    MODELS.iter().all(|(name, _)| directory.join(name).is_file())
}

fn sha256(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Downloads the models into the directory. A file that is not the tested version is not kept.
pub fn download_models(directory: &Path, mut progress: impl FnMut(&str)) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    for (name, expected) in MODELS {
        let path = directory.join(name);
        if std::fs::read(&path).is_ok_and(|data| sha256(&data) == expected) {
            progress(&format!("{name} is already there"));
            continue;
        }
        progress(&format!("Downloading {name}"));
        let url = format!("{MODELS_URL}/{name}");
        let response = ureq::get(&url).call().map_err(|error| format!("{url}: {error}"))?;
        let mut data = Vec::new();
        let read = response.into_body().into_reader().take(MAX_MODEL_SIZE + 1).read_to_end(&mut data);
        read.map_err(|error| format!("{url}: {error}"))?;
        if data.len() as u64 > MAX_MODEL_SIZE || sha256(&data) != expected {
            return Err(format!("{url}: this is not the model that the program was tested with, so it was not saved"));
        }
        // Written under another name first, so that a cut-short download is never taken for a model
        let failed = |error: std::io::Error| format!("{}: {error}", path.display());
        let mut file = tempfile::NamedTempFile::new_in(directory).map_err(failed)?;
        std::io::Write::write_all(&mut file, &data).map_err(failed)?;
        file.persist(&path).map_err(|error| failed(error.error))?;
    }
    Ok(())
}

/// Starts the built-in engine with the models in the directory
/// The built-in OCR with the models of the directory, or without one with the models inside the program
pub fn built_in(directory: Option<&Path>) -> Result<Engine, String> {
    let model = |number: usize| match (directory, BUNDLED) {
        (Some(directory), _) => {
            let path = directory.join(MODELS[number].0);
            rten::Model::load_file(&path).map_err(|error| format!("{}: {error}", path.display()))
        }
        (None, Some(bundled)) => {
            rten::Model::load_static_slice(bundled[number]).map_err(|error| format!("{}: {error}", MODELS[number].0))
        }
        (None, None) => Err("this program was built without the models".into()),
    };
    let engine = OcrEngine::new(OcrEngineParams {
        detection_model: Some(model(0)?),
        recognition_model: Some(model(1)?),
        ..Default::default()
    });
    Ok(Engine::BuiltIn(Box::new(engine.map_err(|error| error.to_string())?)))
}

/// Finds the Tesseract program: the given one, or the one on the PATH, or on Windows where its installer puts it
pub fn tesseract(given: Option<&Path>) -> Option<Engine> {
    let works =
        |program: &Path| Command::new(program).arg("--version").output().is_ok_and(|output| output.status.success());
    let candidates: Vec<PathBuf> = match given {
        Some(given) => vec![given.to_path_buf()],
        None if cfg!(windows) => vec!["tesseract".into(), TESSERACT_ON_WINDOWS.into()],
        None => vec!["tesseract".into()],
    };
    candidates.into_iter().find(|program| works(program)).map(Engine::Tesseract)
}

/// Puts the image on a white background, as a see-through one has no color of its own, and Tesseract is
/// given the same by the Python build
fn on_white(image: &DynamicImage) -> RgbImage {
    let image = image.to_rgba8();
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [red, green, blue, alpha] = image.get_pixel(x, y).0;
        let blend =
            |color: u8| ((u32::from(color) * u32::from(alpha) + 255 * (255 - u32::from(alpha)) + 127) / 255) as u8;
        image::Rgb([blend(red), blend(green), blend(blue)])
    })
}

impl Engine {
    pub fn name(&self) -> &'static str {
        match self {
            Engine::BuiltIn(_) => "the built-in OCR",
            Engine::Tesseract(_) => "Tesseract",
        }
    }

    /// Returns the text that the image shows
    pub fn text(&self, image: &DynamicImage) -> Result<String, String> {
        let image = on_white(image);
        match self {
            Engine::BuiltIn(engine) => {
                let source = ImageSource::from_bytes(image.as_raw(), image.dimensions());
                let input = engine.prepare_input(source.map_err(|error| error.to_string())?);
                engine.get_text(&input.map_err(|error| error.to_string())?).map_err(|error| error.to_string())
            }
            Engine::Tesseract(program) => {
                // Tesseract reads fewer kinds of images than this program, so it always gets a PNG
                let failed = |error: std::io::Error| format!("could not hand the image to Tesseract: {error}");
                let file = tempfile::Builder::new().suffix(".png").tempfile().map_err(failed)?;
                image.save_with_format(file.path(), image::ImageFormat::Png).map_err(|error| error.to_string())?;
                let output = Command::new(program).arg(file.path()).arg("stdout").output().map_err(failed)?;
                if !output.status.success() {
                    let reason = String::from_utf8_lossy(&output.stderr);
                    return Err(format!(
                        "Tesseract failed: {}",
                        reason.trim().lines().last().unwrap_or("no reason given")
                    ));
                }
                Ok(String::from_utf8_lossy(&output.stdout).into_owned())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn see_through_pixels_become_white() {
        let mut image = image::RgbaImage::from_pixel(2, 1, image::Rgba([0, 0, 0, 0]));
        image.put_pixel(1, 0, image::Rgba([10, 20, 30, 255]));
        let flat = on_white(&DynamicImage::ImageRgba8(image));
        assert_eq!((flat.get_pixel(0, 0).0, flat.get_pixel(1, 0).0), ([255, 255, 255], [10, 20, 30]));
    }

    #[test]
    fn models_are_looked_for_by_name() {
        let directory = tempfile::tempdir().unwrap();
        assert!(!models_present(directory.path()));
        std::fs::write(directory.path().join(MODELS[0].0), "x").unwrap();
        assert!(!models_present(directory.path()));
        std::fs::write(directory.path().join(MODELS[1].0), "x").unwrap();
        assert!(models_present(directory.path()));
        // Files that are not models are reported with their path
        let error = built_in(Some(directory.path())).err().unwrap();
        assert!(error.contains(MODELS[0].0), "{error}");
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn the_models_inside_the_program_are_the_tested_versions() {
        assert_eq!(models_bundled(), cfg!(feature = "bundled-models"));
        for (number, data) in BUNDLED.into_iter().flatten().enumerate() {
            assert_eq!(sha256(data), MODELS[number].1, "{}", MODELS[number].0);
        }
        assert_eq!(built_in(None).is_ok(), models_bundled());
    }

    #[test]
    fn a_missing_tesseract_is_not_found() {
        assert!(tesseract(Some(Path::new("no-such-program-for-this-test"))).is_none());
    }
}
