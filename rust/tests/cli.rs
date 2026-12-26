//! Runs the program as a user would.

use std::path::{Path, PathBuf};
use std::process::Command;

fn analyzer() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_image_analyzer"));
    command.env_remove("IMAGE_ANALYZER_MODELS");
    command
}

/// Returns the exit code, what was printed, and the notes beside it
fn run(command: &mut Command) -> (i32, String, String) {
    let output = command.output().unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    (output.status.code().unwrap(), text(&output.stdout), text(&output.stderr))
}

/// The top folder of the repository, with the test images and the keyword file
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Returns the keyword and file name of each match that was printed
fn matches(printed: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut lines = printed.lines();
    while let Some(line) = lines.next() {
        if line == "[+] Match found:" {
            let keyword = lines.next().unwrap().strip_prefix(" keyword: ").unwrap().to_string();
            let file = lines.next().unwrap().strip_prefix(" file: ").unwrap();
            found.push((keyword, Path::new(file).file_name().unwrap().to_string_lossy().into_owned()));
        }
    }
    found
}

/// Writes a PDF file with one page, which has the text and the JPEG picture
fn pdf_file(path: &Path, text: &str, jpeg: &Path) {
    use lopdf::content::{Content, Operation};
    use lopdf::{dictionary, Document, Object, Stream};
    let (width, height) = image::image_dimensions(jpeg).unwrap();
    let mut document = Document::with_version("1.5");
    let tree = document.new_object_id();
    let font = document.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let picture = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => width, "Height" => height,
        "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
    };
    let picture = document.add_object(Stream::new(picture, std::fs::read(jpeg).unwrap()));
    let resources =
        dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => dictionary! { "Im1" => picture } };
    let operations = vec![
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec!["F1".into(), 12.into()]),
        Operation::new("Td", vec![72.into(), 720.into()]),
        Operation::new("Tj", vec![Object::string_literal(text)]),
        Operation::new("ET", vec![]),
    ];
    let content = document.add_object(Stream::new(dictionary! {}, Content { operations }.encode().unwrap()));
    let page = document.add_object(dictionary! {
        "Type" => "Page", "Parent" => tree, "Contents" => content, "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
    });
    document
        .objects
        .insert(tree, Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }));
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    document.trailer.set("Root", catalog);
    document.save(path).unwrap();
}

fn pair(keyword: &str, file: &str) -> (String, String) {
    (keyword.to_string(), file.to_string())
}

#[test]
fn shows_its_version_and_help() {
    let (code, printed, _) = run(analyzer().arg("--version"));
    assert_eq!((code, printed.trim()), (0, concat!("image_analyzer ", env!("CARGO_PKG_VERSION"))));
    let (code, printed, _) = run(analyzer().arg("--help"));
    assert_eq!(code, 0);
    for option in [
        "--directory",
        "--file",
        "--word",
        "--fuzzy",
        "--format",
        "--details",
        "--pdf",
        "--include",
        "--exclude",
        "--max-size",
        "--copy-to",
        "--jobs",
        "--text",
        "--no-text",
        "--ocr",
        "--models",
        "--download-models",
        "--tesseract",
    ] {
        assert!(printed.contains(option), "{option}");
    }
}

#[test]
fn wrong_input_is_reported() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let keywords = root.join("keywords.txt");

    let (code, _, notes) = run(analyzer().arg("-f").arg(root.join("missing.txt")));
    assert_eq!(code, 2, "{notes}");
    assert!(notes.contains("The keyword file could not be used"), "{notes}");

    std::fs::write(&keywords, "secret\nre:(open\n").unwrap();
    let (code, _, notes) = run(analyzer().arg("-f").arg(&keywords));
    assert_eq!(code, 2, "{notes}");
    assert!(notes.contains("line 2: not a pattern that can be used"), "{notes}");

    std::fs::write(&keywords, "\n  \n").unwrap();
    let (code, _, notes) = run(analyzer().arg("-f").arg(&keywords));
    assert_eq!(code, 2, "{notes}");
    assert!(notes.contains("has no keywords"), "{notes}");

    std::fs::write(&keywords, "secret\n").unwrap();
    let (code, _, notes) = run(analyzer().arg("-f").arg(&keywords).arg("-d").arg(root.join("missing")));
    assert_eq!(code, 2, "{notes}");
    assert!(notes.contains("Not a directory"), "{notes}");

    let (code, _, notes) =
        run(analyzer().arg("-f").arg(&keywords).arg("-d").arg(root).arg("--copy-to").arg(root.join(".")));
    assert_eq!(code, 2, "{notes}");
    assert!(notes.contains("cannot be the directory that is scanned"), "{notes}");

    let (code, _, notes) = run(analyzer().args(["--fuzzy", "6"]));
    assert_eq!(code, 2, "{notes}");

    let (code, _, notes) = run(analyzer().args(["--max-size", "5 TB"]));
    assert_eq!(code, 2, "{notes}");
    assert!(notes.contains("the unit is not B, KB, MB or GB"), "{notes}");

    let (code, _, notes) = run(analyzer().args(["--ocr", "no-such-engine"]));
    assert_eq!(code, 2, "{notes}");
}

#[test]
fn a_missing_engine_is_explained() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let keywords = root.join("keywords.txt");
    std::fs::write(&keywords, "secret\n").unwrap();
    let base = || {
        let mut command = analyzer();
        command.arg("-f").arg(&keywords).arg("-d").arg(root).arg("--models").arg(root.join("models"));
        command
    };

    let (code, _, notes) = run(base().args(["--ocr", "built-in"]));
    assert_eq!(code, 1, "{notes}");
    assert!(notes.contains("--download-models"), "{notes}");

    let (code, _, notes) = run(base().args(["--ocr", "tesseract", "--tesseract", "no-such-program-for-this-test"]));
    assert_eq!(code, 1, "{notes}");
    assert!(notes.contains("Tesseract program was not found"), "{notes}");

    let (code, _, notes) = run(base().args(["--tesseract", "no-such-program-for-this-test"]));
    assert_eq!(code, 1, "{notes}");
    assert!(notes.contains("--download-models") && notes.contains("not found either"), "{notes}");
}

/// Needs the models: set IMAGE_ANALYZER_MODELS to their folder, and run with: cargo test -- --ignored built_in
#[test]
#[ignore = "needs the models of the built-in OCR"]
fn the_built_in_ocr_finds_the_keywords_in_the_test_images() {
    let models =
        std::env::var_os("IMAGE_ANALYZER_MODELS").expect("set IMAGE_ANALYZER_MODELS to the folder of the models");
    let root = repository();
    let mut command = analyzer();
    command.current_dir(&root).args(["-d", "test_images", "--ocr", "built-in", "--text", "--models"]).arg(&models);
    let (code, printed, notes) = run(&mut command);
    assert_eq!(code, 0, "{notes}");
    assert_eq!(
        matches(&printed),
        [
            pair("spider", "IMG_8441.jpg"),
            pair("username", "Screenshot 2023-03-04 150657.png"),
            pair("password", "credentialsfileview.png"),
            pair("credential", "credentialsfileview.png"),
            pair("username", "image-8.png"),
            pair("password", "image-8.png"),
        ]
    );
    assert_eq!(printed.matches("********** START TEXT **********").count(), 6);
    assert!(notes.contains("5 images found") && notes.contains("Keywords found in 4 of 5 images"), "{notes}");

    // For other programs
    let base = || {
        let mut command = analyzer();
        command.current_dir(&root).args(["-d", "test_images", "--ocr", "built-in", "--models"]).arg(&models);
        command
    };
    let (code, printed, notes) = run(base().args(["--format", "csv"]));
    assert_eq!(code, 0, "{notes}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 7, "{printed}");
    assert_eq!(lines[0], "file,keyword");
    assert!(lines[1].ends_with("IMG_8441.jpg,spider") && lines[6].ends_with("image-8.png,password"), "{printed}");
    let (code, printed, notes) = run(base().args(["--format", "json", "--text"]));
    assert_eq!(code, 0, "{notes}");
    assert!(printed.starts_with("{\n  \"images\": 5,\n  \"matches\": [\n    {\"file\": \"test_images"), "{printed}");
    assert_eq!(printed.matches("\"keyword\": ").count(), 6, "{printed}");
    assert_eq!(printed.matches(", \"text\": \"").count(), 6, "{printed}");
    assert!(printed.trim_end().ends_with("\"errors\": []\n}"), "{printed}");

    // The same output in the same order, however many images are read at the same time
    let (_, one, _) = run(base().args(["--jobs", "1"]));
    let (_, many, _) = run(base().args(["--jobs", "16"]));
    assert_eq!(matches(&one).len(), 6);
    assert_eq!(one, many);

    // Terms that are written a little differently
    let misread = tempfile::tempdir().unwrap();
    let keywords = misread.path().join("keywords.txt");
    std::fs::write(&keywords, "usernarne\nspider\n").unwrap();
    let (code, printed, notes) = run(base().arg("-f").arg(&keywords));
    assert_eq!(code, 0, "{notes}");
    assert_eq!(matches(&printed), [pair("spider", "IMG_8441.jpg")]);
    let (code, printed, notes) = run(base().arg("-f").arg(&keywords).args(["--fuzzy", "2"]));
    assert_eq!(code, 0, "{notes}");
    let found = matches(&printed);
    assert!(found.contains(&pair("usernarne", "image-8.png")) && found.contains(&pair("spider", "IMG_8441.jpg")));
    assert!(
        printed.contains(
            " file: test_images/image-8.png\n written: username\n\n"
                .replace('/', std::path::MAIN_SEPARATOR_STR)
                .as_str()
        ),
        "{printed}"
    );
    let (_, printed, _) = run(base().arg("-f").arg(&keywords).args(["--fuzzy", "2", "--format", "csv"]));
    assert_eq!(printed.lines().next(), Some("file,keyword,written"));
    assert!(printed.lines().any(|line| line.ends_with("image-8.png,usernarne,username")), "{printed}");
    assert!(printed.lines().any(|line| line.ends_with("IMG_8441.jpg,spider,")), "{printed}");

    // What identifies the images
    let (code, printed, notes) = run(base().arg("--details"));
    assert_eq!(code, 0, "{notes}");
    assert_eq!(matches(&printed).len(), 6);
    assert_eq!(printed.matches("\n size: 405713\n modified: 20").count(), 1, "{printed}");
    assert_eq!(printed.matches("\n sha256: ").count(), 6, "{printed}");
    let (_, printed, _) = run(base().args(["--details", "--format", "csv"]));
    assert_eq!(printed.lines().next(), Some("file,keyword,sha256,size,modified,taken,camera,place"));
    let spider = printed.lines().nth(1).unwrap();
    assert!(
        spider
            .contains("IMG_8441.jpg,spider,965c8725b0e555abc428bf102cf521759547334dd4f44f5077fb4df95bae3a27,405713,20"),
        "{spider}"
    );
    assert!(spider.ends_with("Z,,,"), "{spider}");

    // A PDF file with text on its page and a picture of text
    let papers = tempfile::tempdir().unwrap();
    let photo = root.join("test_images").join("IMG_8441.jpg");
    pdf_file(&papers.path().join("paper.pdf"), "The secret plan", &photo);
    std::fs::write(papers.path().join("broken.pdf"), "%PDF-1.5\nnothing more").unwrap();
    let mut command = analyzer();
    command.current_dir(&root).args(["--ocr", "built-in", "--models"]).arg(&models).arg("-d").arg(papers.path());
    let (code, printed, notes) = run(&mut command);
    assert_eq!((code, printed.as_str()), (0, ""), "{notes}");
    assert!(notes.contains("0 images found"), "{notes}");
    let (code, printed, notes) = run(command.arg("--pdf"));
    assert_eq!(code, 1, "{notes}");
    assert_eq!(matches(&printed), [pair("secret", "paper.pdf"), pair("spider", "paper.pdf")]);
    assert!(printed.contains("[*] OCR Error on file: ") && printed.contains("broken.pdf"), "{printed}");
    assert!(
        notes.contains("0 images and 2 PDF files found") && notes.contains("Keywords found in 1 of 2 files"),
        "{notes}"
    );

    // Only some of the files
    for (options, images) in [
        (&["--include", "PNG"][..], 4),
        (&["--exclude", ".png,gif"], 1),
        (&["--include", "png,jpg", "--exclude", "jpg"], 4),
        (&["--max-size", "50KB"], 3),
        (&["--max-size", "0"], 0),
    ] {
        let (code, _, notes) = run(base().args(options));
        assert_eq!(code, 0, "{notes}");
        assert!(notes.contains(&format!("{images} images found")), "{options:?}: {notes}");
    }

    // Copies of the images with a match, which a second run does not take for images to read
    let scanned = tempfile::tempdir().unwrap();
    std::fs::create_dir(scanned.path().join("deeper")).unwrap();
    for entry in std::fs::read_dir(root.join("test_images")).unwrap() {
        let entry = entry.unwrap();
        let below = if entry.file_name() == "image-8.png" { "deeper/image-8.png".into() } else { entry.file_name() };
        std::fs::copy(entry.path(), scanned.path().join(below)).unwrap();
    }
    let copies = scanned.path().join("found");
    for _ in 0..2 {
        let mut command = analyzer();
        command.current_dir(&root).args(["--ocr", "built-in", "--models"]).arg(&models);
        let (code, _, notes) = run(command.arg("-d").arg(scanned.path()).arg("--copy-to").arg(&copies));
        assert_eq!(code, 0, "{notes}");
        assert!(notes.contains("5 images found") && notes.contains("4 images copied to"), "{notes}");
        let mut copied: Vec<_> = std::fs::read_dir(&copies)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        copied.sort();
        assert_eq!(copied, ["IMG_8441.jpg", "Screenshot 2023-03-04 150657.png", "credentialsfileview.png", "deeper"]);
        assert_eq!(
            std::fs::read(copies.join("deeper").join("image-8.png")).unwrap(),
            std::fs::read(root.join("test_images").join("image-8.png")).unwrap()
        );
    }

    // Whole words and patterns
    let directory = tempfile::tempdir().unwrap();
    let keywords = directory.path().join("keywords.txt");
    std::fs::write(&keywords, "user\ncredential\nre:pass(word|phrase)s?\\b\nre:\\bno such text\\b\n").unwrap();
    let mut command = analyzer();
    command.current_dir(&root).args(["-d", "test_images", "--ocr", "built-in", "--word", "--models"]).arg(models);
    let (code, printed, notes) = run(command.arg("-f").arg(&keywords));
    assert_eq!(code, 0, "{notes}");
    let found = matches(&printed);
    assert!(found.contains(&pair("re:pass(word|phrase)s?\\b", "image-8.png")), "{found:?}");
    assert!(found.iter().all(|(keyword, _)| keyword != "user" && keyword != "re:\\bno such text\\b"), "{found:?}");
}

/// Only in a program that was built with its models: cargo test --features bundled-models
#[cfg(feature = "bundled-models")]
#[test]
fn the_models_inside_the_program_are_used() {
    let root = repository();
    for options in [&["--ocr", "built-in"][..], &["--tesseract", "no-such-program-for-this-test"]] {
        let (code, printed, notes) = run(analyzer().current_dir(&root).args(["-d", "test_images"]).args(options));
        assert_eq!(code, 0, "{notes}");
        assert_eq!(matches(&printed).len(), 6, "{printed}");
        assert!(notes.contains("read with the built-in OCR"), "{notes}");
    }
    // A folder that was named has to hold the models
    let mut command = analyzer();
    command.current_dir(&root).args(["-d", "test_images", "--ocr", "built-in", "--models", "no-such-folder"]);
    let (code, _, notes) = run(&mut command);
    assert_eq!(code, 1, "{notes}");
}

/// Needs the Tesseract program. Run with: cargo test -- --ignored tesseract
#[test]
#[ignore = "needs the Tesseract program"]
fn tesseract_finds_the_keywords_in_the_test_images() {
    let root = repository();
    let (code, printed, notes) = run(analyzer().current_dir(&root).args(["-d", "test_images", "--ocr", "tesseract"]));
    assert_eq!(code, 0, "{notes}");
    let found = matches(&printed);
    // What every version of Tesseract that was tried reads. Some versions read more.
    for expected in [
        pair("spider", "IMG_8441.jpg"),
        pair("username", "Screenshot 2023-03-04 150657.png"),
        pair("username", "image-8.png"),
        pair("password", "image-8.png"),
    ] {
        assert!(found.contains(&expected), "{expected:?} is missing from {found:?}");
    }
    assert!(notes.contains("read with Tesseract"), "{notes}");
}
