//! Reads PDF files: the text of their pages, and the pictures in them, whose text an OCR then reads.
//!
//! Pages are not drawn. Text that a PDF file holds as text is taken as it is, and a scanned page is in the
//! file as a picture. Drawings made of lines are not seen.

use std::collections::BTreeSet;
use std::path::Path;

use image::{DynamicImage, GrayImage, ImageFormat, RgbImage};
use lopdf::{Document, Object};

/// A picture with more points than this is not read. No page is scanned that finely.
const MAX_POINTS: u64 = 150_000_000;

/// A picture this narrow or flat holds no text: a line or a dot of the layout
const MIN_SIDE: u64 = 12;

pub struct Read {
    /// The text of the pages and of the pictures on them, page by page
    pub text: String,
    /// How many pictures could not be read, since they are stored in a way that this program does not know
    pub unread: usize,
}

/// Whether a file that starts with these bytes is a PDF file
pub fn is_pdf(start: &[u8]) -> bool {
    start.starts_with(b"%PDF-")
}

/// Reads the PDF file. `ocr` returns the text of a picture.
pub fn read(path: &Path, ocr: &dyn Fn(&DynamicImage) -> Result<String, String>) -> Result<Read, String> {
    let document = Document::load(path).map_err(|error| error.to_string())?;
    if document.is_encrypted() {
        return Err("the PDF file is protected with a password".into());
    }
    let mut read = Read { text: String::new(), unread: 0 };
    // A picture that is on many pages, such as a logo, is read once
    let mut seen = BTreeSet::new();
    for (number, page) in document.get_pages() {
        for part in document.extract_text_chunks(&[number]).into_iter().flatten() {
            read.text.push_str(&part);
        }
        read.text.push('\n');
        for picture in document.get_page_images(page).unwrap_or_default() {
            if !seen.insert(picture.id) {
                continue;
            }
            let (width, height) =
                (u64::try_from(picture.width).unwrap_or(0), u64::try_from(picture.height).unwrap_or(0));
            if width < MIN_SIDE || height < MIN_SIDE {
                continue;
            }
            match decode(&document, &picture, width, height).and_then(|picture| ocr(&picture).ok()) {
                Some(text) => {
                    read.text.push_str(&text);
                    read.text.push('\n');
                }
                None => read.unread += 1,
            }
        }
    }
    Ok(read)
}

/// Turns a picture of a PDF file into an image, if it is stored in a way that is known here
fn decode(document: &Document, picture: &lopdf::xobject::PdfImage, width: u64, height: u64) -> Option<DynamicImage> {
    if width * height > MAX_POINTS {
        return None;
    }
    let filters = picture.filters.clone().unwrap_or_default();
    let filters: Vec<&str> = filters.iter().map(String::as_str).collect();
    match filters.as_slice() {
        // A JPEG file as it is
        ["DCTDecode"] | ["DCT"] => image::load_from_memory_with_format(picture.content, ImageFormat::Jpeg).ok(),
        // The points one after the other, packed in a way that lopdf unpacks. JPEG 2000, JBIG2 and fax
        // coding are not among them.
        _ => {
            let stream = document.get_object(picture.id).ok()?.as_stream().ok()?;
            let most = usize::try_from(width * height * 4 + 1024).ok()?;
            let points = if filters.is_empty() {
                stream.content.clone()
            } else {
                stream.decompressed_content_with_limit(most).ok()?
            };
            let inverted = matches!(
                picture.origin_dict.get(b"Decode").and_then(Object::as_array).map(Vec::as_slice),
                Ok([first, second]) if first.as_float().ok() == Some(1.0) && second.as_float().ok() == Some(0.0)
            );
            let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
            let bits = picture.bits_per_component.unwrap_or(8);
            match color_table(document, picture.origin_dict) {
                Some(table) => from_numbers(&points, width, height, bits, &table),
                None => from_points(points, width, height, picture.color_space.as_deref(), bits, inverted),
            }
        }
    }
}

/// The colors of a picture whose points are numbers of a color table, as red, green and blue for each number
fn color_table(document: &Document, picture: &lopdf::Dictionary) -> Option<Vec<[u8; 3]>> {
    let resolve = |object| document.dereference(object).ok().map(|(_, object)| object);
    let space = resolve(picture.get(b"ColorSpace").ok()?)?.as_array().ok()?;
    let [kind, base, _, colors] = space.as_slice() else { return None };
    if kind.as_name().ok()? != b"Indexed" {
        return None;
    }
    let colors = match resolve(colors)? {
        Object::String(colors, _) => colors.clone(),
        Object::Stream(stream) => {
            stream.decompressed_content_with_limit(4096).unwrap_or_else(|_| stream.content.clone())
        }
        _ => return None,
    };
    // How many values a color has: said by the name of the color space, or else by the one that an ICC
    // profile is for
    let base = resolve(base)?;
    let values = match base.as_name().ok() {
        Some(b"DeviceGray" | b"CalGray") => 1,
        Some(b"DeviceRGB" | b"CalRGB") => 3,
        Some(b"DeviceCMYK") => 4,
        Some(_) => return None,
        None => {
            let profile = resolve(base.as_array().ok()?.get(1)?)?.as_stream().ok()?;
            let values = usize::try_from(profile.dict.get(b"N").ok()?.as_i64().ok()?).ok()?;
            Some(values).filter(|values| [1, 3, 4].contains(values))?
        }
    };
    let shade = |ink: u8, black: u8| ((255 - u16::from(ink)) * (255 - u16::from(black)) / 255) as u8;
    let color = |color: &[u8]| match values {
        1 => [color[0]; 3],
        3 => [color[0], color[1], color[2]],
        _ => [shade(color[0], color[3]), shade(color[1], color[3]), shade(color[2], color[3])],
    };
    Some(colors.chunks_exact(values).map(color).collect())
}

/// Makes an image of points that are numbers of a color table, each in so many bits, with each row starting
/// at a new byte
fn from_numbers(numbers: &[u8], width: u32, height: u32, bits: i64, table: &[[u8; 3]]) -> Option<DynamicImage> {
    let bits = usize::try_from(bits).ok().filter(|bits| [1, 2, 4, 8].contains(bits))?;
    let row = (width as usize * bits).div_ceil(8);
    if numbers.len() < row * height as usize {
        return None;
    }
    let mut points = Vec::with_capacity(width as usize * height as usize * 3);
    for line in numbers.chunks(row).take(height as usize) {
        for column in 0..width as usize {
            let place = column * bits;
            let number = (line[place / 8] >> (8 - bits - place % 8)) & (0xff >> (8 - bits));
            // A number without a color is a fault of the file. White, like the paper.
            points.extend(table.get(usize::from(number)).unwrap_or(&[255; 3]));
        }
    }
    RgbImage::from_raw(width, height, points).map(DynamicImage::ImageRgb8)
}

/// Makes an image of points that are stored row by row
fn from_points(
    mut points: Vec<u8>,
    width: u32,
    height: u32,
    color_space: Option<&str>,
    bits: i64,
    inverted: bool,
) -> Option<DynamicImage> {
    let count = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
    if bits == 1 {
        // One bit for each point, and each row starts at a new byte. Without a color space, it is a mask.
        if !matches!(color_space, None | Some("DeviceGray" | "CalGray")) {
            return None;
        }
        let row = (width as usize).div_ceil(8);
        if points.len() < row * height as usize {
            return None;
        }
        let mut gray = Vec::with_capacity(count);
        for line in points.chunks(row).take(height as usize) {
            for column in 0..width as usize {
                let set = line[column / 8] & (0x80 >> (column % 8)) != 0;
                gray.push(if set != inverted { 255 } else { 0 });
            }
        }
        return GrayImage::from_raw(width, height, gray).map(DynamicImage::ImageLuma8);
    }
    if bits != 8 {
        return None;
    }
    // How many values a point has: said by the color space, or else by the amount of data
    let values = match color_space {
        Some("DeviceGray" | "CalGray") => 1,
        Some("DeviceRGB" | "CalRGB") => 3,
        Some("DeviceCMYK") => 4,
        // Numbers of a color table whose colors could not be made out
        Some("Indexed") => return None,
        _ => [3, 1, 4].into_iter().find(|values| points.len() / count.max(1) == *values && points.len() >= count)?,
    };
    if points.len() < count * values {
        return None;
    }
    points.truncate(count * values);
    if inverted {
        points.iter_mut().for_each(|value| *value = 255 - *value);
    }
    match values {
        1 => GrayImage::from_raw(width, height, points).map(DynamicImage::ImageLuma8),
        3 => RgbImage::from_raw(width, height, points).map(DynamicImage::ImageRgb8),
        _ => {
            let shade = |ink: u8, black: u8| ((255 - u16::from(ink)) * (255 - u16::from(black)) / 255) as u8;
            let rgb = points.chunks_exact(4).flat_map(|p| [shade(p[0], p[3]), shade(p[1], p[3]), shade(p[2], p[3])]);
            RgbImage::from_raw(width, height, rgb.collect()).map(DynamicImage::ImageRgb8)
        }
    }
}

/// PDF files for the tests of this program
#[cfg(test)]
pub mod samples {
    use lopdf::content::{Content, Operation};
    use lopdf::{dictionary, Document, Object, Stream};

    /// A picture as a PDF file holds it: its dictionary entries beside the size, and its data
    pub struct Picture {
        pub width: u32,
        pub height: u32,
        pub entries: lopdf::Dictionary,
        pub data: Vec<u8>,
        pub compress: bool,
    }

    /// A PDF file with one page for each text, and all pictures on every page
    pub fn document(pages: &[&str], pictures: Vec<Picture>) -> Document {
        let mut document = Document::with_version("1.5");
        let tree = document.new_object_id();
        let font =
            document.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let mut names = lopdf::Dictionary::new();
        for (number, picture) in pictures.into_iter().enumerate() {
            let mut entries = picture.entries;
            entries.set("Type", "XObject");
            entries.set("Subtype", "Image");
            entries.set("Width", picture.width);
            entries.set("Height", picture.height);
            let mut stream = Stream::new(entries, picture.data);
            if picture.compress {
                stream.compress().unwrap();
            }
            names.set(format!("Im{number}"), document.add_object(stream));
        }
        let resources = document.add_object(dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => names });
        let mut kids = Vec::new();
        for text in pages {
            let operations = vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 12.into()]),
                Operation::new("Td", vec![72.into(), 720.into()]),
                Operation::new("Tj", vec![Object::string_literal(*text)]),
                Operation::new("ET", vec![]),
            ];
            let content = document.add_object(Stream::new(dictionary! {}, Content { operations }.encode().unwrap()));
            let page = dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => content };
            kids.push(Object::from(document.add_object(page)));
        }
        let pages = dictionary! {
            "Type" => "Pages",
            "Count" => kids.len() as u32,
            "Kids" => kids,
            "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        };
        document.objects.insert(tree, Object::Dictionary(pages));
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        document.trailer.set("Root", catalog);
        document
    }
}

#[cfg(test)]
mod tests {
    use super::samples::{document, Picture};
    use super::*;
    use lopdf::dictionary;

    fn picture(width: u32, height: u32, entries: lopdf::Dictionary, data: Vec<u8>) -> Picture {
        Picture { width, height, entries, data, compress: true }
    }

    /// Says what the OCR was given, in place of reading it: the size and the color of the first and last point
    fn describe(image: &DynamicImage) -> Result<String, String> {
        let rgb = image.to_rgb8();
        let (first, last) = (rgb.get_pixel(0, 0).0, rgb.get_pixel(rgb.width() - 1, rgb.height() - 1).0);
        Ok(format!("[{}x{} {first:?} {last:?}]", rgb.width(), rgb.height()))
    }

    fn read_document(mut document: Document) -> Read {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("file.pdf");
        document.save(&path).unwrap();
        let mut start = [0; 8];
        std::io::Read::read_exact(&mut std::fs::File::open(&path).unwrap(), &mut start).unwrap();
        assert!(is_pdf(&start) && !is_pdf(b"\x89PNG") && !is_pdf(b""));
        read(&path, &describe).unwrap()
    }

    #[test]
    fn the_text_of_the_pages_is_read() {
        let read = read_document(document(&["The password is here", "Second page"], Vec::new()));
        assert_eq!(read.unread, 0);
        let lines: Vec<&str> = read.text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        assert_eq!(lines, ["The password is here", "Second page"]);
    }

    #[test]
    fn the_pictures_are_handed_to_the_ocr() {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        RgbImage::from_pixel(40, 20, image::Rgb([255, 255, 255])).write_to(&mut jpeg, ImageFormat::Jpeg).unwrap();
        let mut colors = vec![10u8; 16 * 12 * 3];
        colors[..3].copy_from_slice(&[1, 2, 3]);
        let mut inks = vec![0u8; 16 * 12 * 4];
        inks[..4].copy_from_slice(&[255, 0, 0, 0]);
        // One bit for each point: the first row is set, the others are not, and each row has 7 unused bits
        let mut bits = vec![0u8; 3 * 12];
        bits[..3].copy_from_slice(&[0xff, 0xff, 0x80]);
        let mut table_numbers = vec![1u8; 16 * 12];
        table_numbers[0] = 0;
        let mut nibbles = vec![0x22u8; 9 * 12];
        nibbles[0] = 0x12;
        nibbles[9 * 11 + 8] = 0x00;
        let pictures = vec![
            Picture {
                compress: false,
                ..picture(
                    40,
                    20,
                    dictionary! { "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
                    jpeg.into_inner(),
                )
            },
            picture(16, 12, dictionary! { "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 }, colors.clone()),
            picture(16, 12, dictionary! { "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, vec![7u8; 16 * 12]),
            picture(16, 12, dictionary! { "ColorSpace" => "DeviceCMYK", "BitsPerComponent" => 8 }, inks),
            picture(17, 12, dictionary! { "ColorSpace" => "DeviceGray", "BitsPerComponent" => 1 }, bits.clone()),
            picture(
                17,
                12,
                dictionary! { "ImageMask" => true, "BitsPerComponent" => 1, "Decode" => vec![1.into(), 0.into()] },
                bits,
            ),
            // The color space is in another object, so the amount of data says what the points are
            picture(
                16,
                12,
                dictionary! { "ColorSpace" => vec!["ICCBased".into(), Object::Reference((1, 0))], "BitsPerComponent" => 8 },
                colors.clone(),
            ),
            Picture {
                compress: false,
                ..picture(16, 12, dictionary! { "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 }, colors.clone())
            },
            // Numbers of a color table: in four bits, where a row of 17 points has 9 bytes, and in a byte
            picture(
                17,
                12,
                dictionary! { "ColorSpace" => vec!["Indexed".into(), "DeviceGray".into(), 2.into(), Object::string_literal("\x05\x06\x07")], "BitsPerComponent" => 4 },
                nibbles,
            ),
            picture(
                16,
                12,
                dictionary! { "ColorSpace" => vec!["Indexed".into(), "Lab".into(), 1.into(), Object::string_literal("abcdef")], "BitsPerComponent" => 8 },
                table_numbers.clone(),
            ),
            picture(
                16,
                12,
                dictionary! { "ColorSpace" => vec!["Indexed".into(), "DeviceRGB".into(), 1.into(), Object::string_literal("abcdef")], "BitsPerComponent" => 8 },
                table_numbers,
            ),
            // Not read: too small, too little data, and codings that are not known here
            picture(11, 40, dictionary! { "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, vec![0u8; 11 * 40]),
            picture(16, 12, dictionary! { "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 }, vec![0u8; 100]),
            Picture {
                compress: false,
                ..picture(
                    16,
                    12,
                    dictionary! { "ColorSpace" => "DeviceGray", "BitsPerComponent" => 1, "Filter" => "JBIG2Decode" },
                    vec![0u8; 50],
                )
            },
            Picture {
                compress: false,
                ..picture(
                    16,
                    12,
                    dictionary! { "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" },
                    b"not a JPEG file".to_vec(),
                )
            },
        ];
        // On two pages, and still read once
        let read = read_document(document(&["One", "Two"], pictures));
        assert_eq!(read.unread, 4, "{}", read.text);
        let pictures: Vec<&str> = read.text.lines().filter(|line| line.starts_with('[')).collect();
        assert_eq!(
            pictures,
            [
                "[40x20 [255, 255, 255] [255, 255, 255]]",
                "[16x12 [1, 2, 3] [10, 10, 10]]",
                "[16x12 [7, 7, 7] [7, 7, 7]]",
                "[16x12 [0, 255, 255] [255, 255, 255]]",
                "[17x12 [255, 255, 255] [0, 0, 0]]",
                "[17x12 [0, 0, 0] [255, 255, 255]]",
                "[16x12 [1, 2, 3] [10, 10, 10]]",
                "[16x12 [1, 2, 3] [10, 10, 10]]",
                "[17x12 [6, 6, 6] [5, 5, 5]]",
                "[16x12 [97, 98, 99] [100, 101, 102]]",
            ]
        );
        assert!(read.text.contains("One") && read.text.contains("Two"));
    }

    #[test]
    fn files_that_are_not_pdf_files_are_refused() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("file.pdf");
        std::fs::write(&path, "%PDF-1.5\nnothing more").unwrap();
        assert!(read(&path, &describe).is_err());
        assert!(read(&directory.path().join("missing.pdf"), &describe).is_err());
    }
}
