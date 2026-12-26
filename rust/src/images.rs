//! Finds the image files below a directory. What a file holds decides, not its name: an image can have a
//! misleading extension or none.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat};

/// Which files are looked at, before anything of them is read
#[derive(Default)]
pub struct Filter {
    /// If not empty, only files with one of these extensions: in lower case, without the dot
    pub include: Vec<String>,
    /// No files with one of these extensions
    pub exclude: Vec<String>,
    /// No files with more bytes than this
    pub max_size: Option<u64>,
    /// PDF files as well as images
    pub pdf: bool,
}

impl Filter {
    /// The extensions as they are compared: in lower case and without a dot at the start
    pub fn extensions(given: &[String]) -> Vec<String> {
        given.iter().map(|extension| extension.trim().trim_start_matches('.').to_lowercase()).collect()
    }

    fn allows(&self, path: &Path, size: impl FnOnce() -> Option<u64>) -> bool {
        // A file without an extension has the empty one
        let extension =
            path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
        (self.include.is_empty() || self.include.contains(&extension))
            && !self.exclude.contains(&extension)
            && self.max_size.is_none_or(|most| size().is_some_and(|size| size <= most))
    }
}

/// Returns the format of the file if its first bytes are those of an image that can be read
pub fn format(path: &Path) -> Option<ImageFormat> {
    let mut start = Vec::new();
    File::open(path).ok()?.take(64).read_to_end(&mut start).ok()?;
    image::guess_format(&start).ok().filter(ImageFormat::reading_enabled)
}

/// Whether the first bytes of the file are those of a PDF file
pub fn is_pdf(path: &Path) -> bool {
    let mut start = Vec::new();
    File::open(path).is_ok_and(|file| file.take(8).read_to_end(&mut start).is_ok()) && crate::pdf::is_pdf(&start)
}

/// Returns the image files below the directory, in the order of their paths. The folder `without`, if it is
/// below the directory, is left out, and so are the files that the filter does not allow.
pub fn find(directory: &Path, without: Option<&Path>, filter: &Filter) -> Vec<PathBuf> {
    fn walk(directory: &Path, without: Option<&Path>, filter: &Filter, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if without.is_none_or(|without| path.canonicalize().map_or(true, |path| path != without)) {
                    walk(&path, without, filter, found);
                }
            } else if path.is_file()
                && filter.allows(&path, || entry.metadata().ok().map(|data| data.len()))
                && (format(&path).is_some() || (filter.pdf && is_pdf(&path)))
            {
                // Links to directories are not followed, so that a loop of them cannot keep this going
                found.push(path);
            }
        }
    }
    // Compared in the one form that every way of writing a path leads to
    let without = without.and_then(|without| without.canonicalize().ok());
    let mut found = Vec::new();
    walk(directory, without.as_deref(), filter, &mut found);
    found.sort();
    found
}

/// Reads the image, whatever its extension says
pub fn open(path: &Path) -> Result<DynamicImage, String> {
    let format = format(path).ok_or("not an image that can be read")?;
    let file = File::open(path).map_err(|error| error.to_string())?;
    image::load(BufReader::new(file), format).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_found_by_what_they_hold() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::create_dir_all(root.join("sub.folder")).unwrap();
        let picture = image::RgbImage::from_pixel(4, 4, image::Rgb([255, 255, 255]));
        // With the right extension, a misleading one and none, also in a folder with a dot in its name
        picture.save_with_format(root.join("b.png"), ImageFormat::Png).unwrap();
        picture.save_with_format(root.join("a.txt"), ImageFormat::Jpeg).unwrap();
        picture.save_with_format(root.join("sub.folder").join("noextension"), ImageFormat::Bmp).unwrap();
        // Not images, whatever they are called
        std::fs::write(root.join("notes.png"), "only text").unwrap();
        std::fs::write(root.join("empty.jpg"), "").unwrap();
        std::fs::write(root.join("drawing.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();

        let all = Filter::default();
        let found = find(root, None, &all);
        assert_eq!(found, [root.join("a.txt"), root.join("b.png"), root.join("sub.folder").join("noextension")]);
        assert_eq!(format(&found[0]), Some(ImageFormat::Jpeg));
        assert_eq!(open(&found[0]).unwrap().width(), 4);
        assert!(open(&root.join("notes.png")).is_err());
        assert!(find(&root.join("missing"), None, &all).is_empty());

        // Without one folder, however it is written
        assert_eq!(find(root, Some(&root.join("sub.folder").join("..").join("sub.folder")), &all).len(), 2);
        assert_eq!(find(root, Some(&root.join("missing")), &all).len(), 3);
        assert!(find(root, Some(root), &all).len() == 3, "the directory itself is not left out");

        // Only some of the files
        let names = |filter: Filter| -> Vec<String> {
            let found = find(root, None, &filter);
            found.iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        let list =
            |extensions: &[&str]| Filter::extensions(&extensions.iter().map(|one| one.to_string()).collect::<Vec<_>>());
        assert_eq!(names(Filter { include: list(&[".PNG", " txt"]), ..Filter::default() }), ["a.txt", "b.png"]);
        assert_eq!(names(Filter { exclude: list(&["png"]), ..Filter::default() }), ["a.txt", "noextension"]);
        assert_eq!(names(Filter { include: list(&[""]), ..Filter::default() }), ["noextension"]);
        assert_eq!(names(Filter { include: list(&["png"]), exclude: list(&["Png"]), ..Filter::default() }), [""; 0]);
        let size = std::fs::metadata(root.join("b.png")).unwrap().len();
        assert!(names(Filter { max_size: Some(size), ..Filter::default() }).contains(&"b.png".to_string()));
        assert!(!names(Filter { max_size: Some(size - 1), ..Filter::default() }).contains(&"b.png".to_string()));
        assert!(names(Filter { max_size: Some(0), ..Filter::default() }).is_empty());

        // PDF files only if they are asked for, and also by what they hold
        std::fs::write(root.join("paper"), "%PDF-1.7\n").unwrap();
        std::fs::write(root.join("words.pdf"), "only text").unwrap();
        assert_eq!(find(root, None, &all).len(), 3);
        assert_eq!(names(Filter { pdf: true, ..Filter::default() }), ["a.txt", "b.png", "paper", "noextension"]);
        assert!(is_pdf(&root.join("paper")) && !is_pdf(&root.join("words.pdf")) && !is_pdf(&root.join("missing")));
    }
}
