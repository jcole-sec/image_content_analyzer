//! Finds the images in a directory whose text contains given keywords.

mod details;
mod images;
mod keywords;
mod ocr;
mod pdf;
mod report;

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Ocr {
    /// The built-in OCR if it has its models, otherwise Tesseract
    Auto,
    /// The OCR that is part of this program. The programs of the release packages hold its models.
    /// For others, see --download-models
    BuiltIn,
    /// The Tesseract program, which has to be installed
    Tesseract,
}

#[derive(Parser)]
#[command(
    name = "image_analyzer",
    version,
    about = "image_analyzer queries the images within a given directory path for the presence of specified keywords.",
    after_help = "A line of the keyword file that starts with re: is a regular expression, for example\n\
                  re:\\bAKIA[0-9A-Z]{16}\\b\n\
                  Images are found by what they hold, not by their extension.\n\
                  The built-in OCR reads the Latin alphabet. For other writing, use --ocr tesseract."
)]
struct Arguments {
    /// The directory path to scan [default: current directory]
    #[arg(short, long, value_name = "DIRECTORY")]
    directory: Option<PathBuf>,

    /// The path to the keyword list file, with one term per line, or a pattern after "re:"
    #[arg(short, long, value_name = "FILE", default_value = "keywords.txt")]
    file: PathBuf,

    /// Find a term only as a whole word, not inside a longer word
    #[arg(short, long)]
    word: bool,

    /// Also find a term with up to this many wrong, missing or extra characters, as the OCR may
    /// have misread it. A term can have one for every four of its characters
    #[arg(long, value_name = "NUMBER", default_value_t = 0, value_parser = clap::value_parser!(u8).range(..=5))]
    fuzzy: u8,

    /// Also print what identifies each image with a match, its SHA-256, size and time of change, and
    /// what its EXIF data says about when, with what camera and where it was taken
    #[arg(long)]
    details: bool,

    /// Print the text of the images in which a keyword was found
    #[arg(short, long, overrides_with = "no_text")]
    text: bool,

    /// Do not print that text (the default)
    #[arg(long, overrides_with = "text")]
    no_text: bool,

    /// How the matches are printed
    #[arg(long, value_enum, value_name = "FORMAT", default_value = "text")]
    format: report::Format,

    /// Also read PDF files: the text of their pages, and the text of the pictures in them
    #[arg(long)]
    pdf: bool,

    /// Read only files with these extensions, separated by commas, for example png,jpg
    #[arg(long, value_name = "EXTENSIONS", value_delimiter = ',')]
    include: Vec<String>,

    /// Do not read files with these extensions
    #[arg(long, value_name = "EXTENSIONS", value_delimiter = ',')]
    exclude: Vec<String>,

    /// Do not read files that are larger than this, for example 500KB or 20MB
    #[arg(long, value_name = "SIZE", value_parser = size)]
    max_size: Option<u64>,

    /// Copy the images in which a keyword was found into this folder
    #[arg(long, value_name = "DIRECTORY")]
    copy_to: Option<PathBuf>,

    /// How many images are read at the same time [default: 2 with the built-in OCR, which uses all
    /// processors for one image, and the number of processors with Tesseract]
    #[arg(short, long, value_name = "NUMBER", value_parser = clap::value_parser!(u32).range(1..))]
    jobs: Option<u32>,

    /// How the text of an image is read
    #[arg(long, value_enum, value_name = "ENGINE", default_value = "auto")]
    ocr: Ocr,

    /// A folder with the models of the built-in OCR [default: "models" beside the program if it has
    /// them, then the models inside the program]
    #[arg(long, value_name = "DIRECTORY", env = "IMAGE_ANALYZER_MODELS")]
    models: Option<PathBuf>,

    /// Download the models of the built-in OCR, about 12 MB, into the models folder, and stop
    #[arg(long)]
    download_models: bool,

    /// The Tesseract program, if it is not found by itself
    #[arg(long, value_name = "PROGRAM")]
    tesseract: Option<PathBuf>,
}

/// A number of bytes, as a whole number that can be followed by B, KB, MB or GB
fn size(text: &str) -> Result<u64, String> {
    let lowercase = text.trim().to_lowercase();
    let digits = lowercase.trim_end_matches(|character: char| character.is_ascii_alphabetic());
    let factor: u64 = match &lowercase[digits.len()..] {
        "" | "b" => 1,
        "k" | "kb" => 1024,
        "m" | "mb" => 1024 * 1024,
        "g" | "gb" => 1024 * 1024 * 1024,
        _ => return Err("the unit is not B, KB, MB or GB".into()),
    };
    let number: u64 = digits.trim_end().parse().map_err(|_| "not a whole number with a unit, such as 20MB")?;
    number.checked_mul(factor).ok_or_else(|| "too large".into())
}

fn error(message: &str) {
    eprintln!("[!] {message}");
}

/// Chooses how the text is read, or says what is missing. A folder of models that was named has to hold
/// them. Without one, the models inside the program are used if the folder beside it has none.
fn engine(arguments: &Arguments, models: &Path) -> Result<ocr::Engine, String> {
    let directory = if ocr::models_present(models) {
        Some(Some(models))
    } else if arguments.models.is_none() && ocr::models_bundled() {
        Some(None)
    } else {
        None
    };
    let no_models = || {
        format!(
            "The models of the built-in OCR are not in {}.\n    Run the program once with --download-models to get them.",
            models.display()
        )
    };
    let no_tesseract = "The Tesseract program was not found. Install it, or name it with --tesseract.";
    match arguments.ocr {
        Ocr::BuiltIn => directory.map_or_else(|| Err(no_models()), ocr::built_in),
        Ocr::Tesseract => ocr::tesseract(arguments.tesseract.as_deref()).ok_or_else(|| no_tesseract.into()),
        Ocr::Auto if directory.is_some() => directory.map_or_else(|| Err(no_models()), ocr::built_in),
        Ocr::Auto => ocr::tesseract(arguments.tesseract.as_deref())
            .ok_or_else(|| format!("{}\n    Or use Tesseract: it was not found either.", no_models())),
    }
}

/// Copies an image into the folder, at the path that it has below the scanned directory, so that two images
/// with the same name stay apart
fn copy(image: &Path, directory: &Path, folder: &Path) -> Result<(), String> {
    let below = image.strip_prefix(directory).map_err(|error| error.to_string())?;
    let target = folder.join(below);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::copy(image, &target).map(|_| ()).map_err(|error| error.to_string())
}

/// Reads the text of the images, several at the same time, and hands each result to `each` in the order of
/// the paths, as soon as all results before it are there
fn read_all(
    paths: &[PathBuf],
    read: &(dyn Fn(&Path) -> Result<String, String> + Sync),
    jobs: usize,
    mut each: impl FnMut(&Path, Result<String, String>),
) {
    let next = AtomicUsize::new(0);
    let (sender, receiver) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, paths.len().max(1)) {
            let (sender, next) = (sender.clone(), &next);
            scope.spawn(move || loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(path) = paths.get(index) else { break };
                if sender.send((index, read(path))).is_err() {
                    break;
                }
            });
        }
        // So that the loop below ends when the threads do
        drop(sender);
        let mut waiting = BTreeMap::new();
        let mut due = 0;
        for (index, text) in receiver {
            waiting.insert(index, text);
            while let Some(text) = waiting.remove(&due) {
                each(&paths[due], text);
                due += 1;
            }
        }
    });
}

fn run() -> u8 {
    // Wrong options end with exit code 2, which is what clap does by itself
    let arguments = Arguments::parse();
    let models = arguments.models.clone().unwrap_or_else(ocr::default_models_directory);

    if arguments.download_models {
        return match ocr::download_models(&models, |step| eprintln!("[*] {step}")) {
            Ok(()) => {
                eprintln!("[*] The models are in {}", models.display());
                0
            }
            Err(reason) => {
                error(&format!("The models could not be downloaded: {reason}"));
                1
            }
        };
    }

    let keywords = match keywords::read(&arguments.file) {
        Ok(keywords) if keywords.is_empty() => {
            error(&format!("The keyword file has no keywords: {}", arguments.file.display()));
            return 2;
        }
        Ok(keywords) => keywords,
        Err(reason) => {
            error(&format!("The keyword file could not be used: {} ({reason})", arguments.file.display()));
            return 2;
        }
    };
    let directory = arguments.directory.clone().unwrap_or_else(|| PathBuf::from("."));
    if !directory.is_dir() {
        error(&format!("Not a directory: {}", directory.display()));
        return 2;
    }
    if let Some(folder) = &arguments.copy_to {
        if let Err(reason) = std::fs::create_dir_all(folder) {
            error(&format!("The folder for the copies could not be made: {} ({reason})", folder.display()));
            return 2;
        }
        // A copy of an image onto itself would empty it
        if folder.canonicalize().ok() == directory.canonicalize().ok() {
            error("The folder for the copies cannot be the directory that is scanned.");
            return 2;
        }
    }

    let engine = match engine(&arguments, &models) {
        Ok(engine) => engine,
        Err(reason) => {
            error(&reason);
            return 1;
        }
    };

    // Not the copies of an earlier run, if their folder is below the directory
    let filter = images::Filter {
        include: images::Filter::extensions(&arguments.include),
        exclude: images::Filter::extensions(&arguments.exclude),
        max_size: arguments.max_size,
        pdf: arguments.pdf,
    };
    let found = images::find(&directory, arguments.copy_to.as_deref(), &filter);
    let documents = if arguments.pdf { found.iter().filter(|path| images::is_pdf(path)).count() } else { 0 };
    let (number, files) = if arguments.pdf {
        (format!("{} images and {documents} PDF files", found.len() - documents), "files")
    } else {
        (format!("{} images", found.len()), "images")
    };
    eprintln!("[*] {number} found. Their text is read with {}.", engine.name());

    // Pictures inside PDF files that could not be read
    let unread = AtomicUsize::new(0);
    let read = |path: &Path| {
        if !(arguments.pdf && images::is_pdf(path)) {
            return images::open(path).and_then(|image| engine.text(&image));
        }
        // A fault in the reading of one file must not end the reading of the others
        let read = catch_unwind(AssertUnwindSafe(|| pdf::read(path, &|picture| engine.text(picture))));
        let read = read.unwrap_or_else(|_| Err("the PDF file could not be read".into()))?;
        unread.fetch_add(read.unread, Ordering::Relaxed);
        Ok(read.text)
    };
    let mut report = report::Report::new(arguments.format, arguments.text, arguments.fuzzy > 0, arguments.details);
    report.start();
    let (mut with_match, mut failed, mut copied, mut not_copied) = (0, 0, 0, 0);
    let jobs = match (arguments.jobs, &engine) {
        (Some(number), _) => number as usize,
        // It already uses all processors for one image. A second image fills its pauses; more gain nothing.
        (None, ocr::Engine::BuiltIn(_)) => 2,
        (None, ocr::Engine::Tesseract(_)) => std::thread::available_parallelism().map_or(1, |number| number.get()),
    };
    read_all(&found, &read, jobs, |path, text| {
        let text = match text {
            Ok(text) => text,
            Err(reason) => {
                report.failed(path, &reason);
                failed += 1;
                return;
            }
        };
        let search = keywords::Search { whole_words: arguments.word, mistakes: arguments.fuzzy.into() };
        let matches = keywords::found(&keywords, &text, search);
        with_match += usize::from(!matches.is_empty());
        if let (Some(folder), false) = (&arguments.copy_to, matches.is_empty()) {
            match copy(path, &directory, folder) {
                Ok(()) => copied += 1,
                Err(reason) => {
                    error(&format!("Not copied: {} ({reason})", path.display()));
                    not_copied += 1;
                }
            }
        }
        // Once for the image, whatever the number of its keywords
        let details = if arguments.details && !matches.is_empty() { details::of(path) } else { Vec::new() };
        for keyword in matches {
            report.found(path, &keyword, &text, &details);
        }
    });
    report.finish(found.len());
    eprintln!("[*] Keywords found in {with_match} of {} {files}.", found.len());
    let unread = unread.into_inner();
    if unread > 0 {
        eprintln!("[*] {unread} pictures inside PDF files are stored in a way that this program cannot read.");
    }
    if let Some(folder) = &arguments.copy_to {
        eprintln!("[*] {copied} {files} copied to {}", folder.display());
    }
    if failed > 0 {
        error(&format!("{failed} {files} could not be read."));
    }
    if not_copied > 0 {
        error(&format!("{not_copied} {files} could not be copied."));
    }
    u8::from(failed > 0 || not_copied > 0)
}

fn main() -> ExitCode {
    ExitCode::from(run())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_understood() {
        let arguments = Arguments::try_parse_from(["image_analyzer"]).unwrap();
        assert!(!arguments.text && arguments.ocr == Ocr::Auto && arguments.file == Path::new("keywords.txt"));
        assert!(!arguments.word && Arguments::try_parse_from(["image_analyzer", "-w"]).unwrap().word);
        assert!(Arguments::try_parse_from(["image_analyzer", "-t"]).unwrap().text);
        assert!(Arguments::try_parse_from(["image_analyzer", "--text", "--no-text"]).is_ok_and(|a| !a.text));
        assert!(Arguments::try_parse_from(["image_analyzer", "--no-text", "--text"]).is_ok_and(|a| a.text));
        let arguments =
            Arguments::try_parse_from(["image_analyzer", "--ocr", "built-in", "-d", "x", "-f", "y"]).unwrap();
        assert!(
            arguments.ocr == Ocr::BuiltIn
                && arguments.directory == Some("x".into())
                && arguments.file == Path::new("y")
        );
        assert!(Arguments::try_parse_from(["image_analyzer", "--ocr", "other"]).is_err());
        assert!(arguments.format == report::Format::Text && arguments.jobs.is_none());
        assert_eq!(Arguments::try_parse_from(["image_analyzer", "-j", "3"]).unwrap().jobs, Some(3));
        assert!(Arguments::try_parse_from(["image_analyzer", "--jobs", "0"]).is_err());
        assert!(Arguments::try_parse_from(["image_analyzer", "--format", "json"])
            .is_ok_and(|a| a.format == report::Format::Json));
        assert!(Arguments::try_parse_from(["image_analyzer", "--format", "xml"]).is_err());
        <Arguments as clap::CommandFactory>::command().debug_assert();

        let arguments = Arguments::try_parse_from([
            "image_analyzer",
            "--include",
            "png,.JPG",
            "--exclude",
            "gif",
            "--max-size",
            "2mb",
        ])
        .unwrap();
        assert_eq!(
            (arguments.include, arguments.exclude),
            (vec!["png".to_string(), ".JPG".into()], vec!["gif".to_string()])
        );
        assert_eq!(arguments.max_size, Some(2 * 1024 * 1024));
        assert_eq!((size("0"), size("12"), size("12B"), size(" 3 kb ")), (Ok(0), Ok(12), Ok(12), Ok(3072)));
        assert_eq!((size("5K"), size("1G")), (Ok(5120), Ok(1024 * 1024 * 1024)));
        for wrong in ["", "MB", "1.5MB", "-1", "5 TB", "99999999999999999999", "99999999999GB"] {
            assert!(size(wrong).is_err(), "{wrong}");
        }
    }
}
