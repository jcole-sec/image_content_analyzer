//! Finds the image files below a directory. What a file holds decides, not its name: an image can have a
//! misleading extension or none.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat};

/// Returns the format of the file if its first bytes are those of an image that can be read
pub fn format(path: &Path) -> Option<ImageFormat> {
    let mut start = Vec::new();
    File::open(path).ok()?.take(64).read_to_end(&mut start).ok()?;
    image::guess_format(&start).ok().filter(ImageFormat::reading_enabled)
}

/// Returns the image files below the directory, in the order of their paths. The folder `without`, if it is
/// below the directory, is left out.
pub fn find(directory: &Path, without: Option<&Path>) -> Vec<PathBuf> {
    fn walk(directory: &Path, without: Option<&Path>, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if without.is_none_or(|without| path.canonicalize().map_or(true, |path| path != without)) {
                    walk(&path, without, found);
                }
            } else if path.is_file() && format(&path).is_some() {
                // Links to directories are not followed, so that a loop of them cannot keep this going
                found.push(path);
            }
        }
    }
    // Compared in the one form that every way of writing a path leads to
    let without = without.and_then(|without| without.canonicalize().ok());
    let mut found = Vec::new();
    walk(directory, without.as_deref(), &mut found);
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

        let found = find(root, None);
        assert_eq!(found, [root.join("a.txt"), root.join("b.png"), root.join("sub.folder").join("noextension")]);
        assert_eq!(format(&found[0]), Some(ImageFormat::Jpeg));
        assert_eq!(open(&found[0]).unwrap().width(), 4);
        assert!(open(&root.join("notes.png")).is_err());
        assert!(find(&root.join("missing"), None).is_empty());

        // Without one folder, however it is written
        assert_eq!(find(root, Some(&root.join("sub.folder").join("..").join("sub.folder"))).len(), 2);
        assert_eq!(find(root, Some(&root.join("missing"))).len(), 3);
        assert!(find(root, Some(root)).len() == 3, "the directory itself is not left out");
    }
}
