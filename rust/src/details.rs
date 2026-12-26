//! What is known of an image file beside its text: what identifies it, and what its EXIF data says about
//! when, with what and where it was taken.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::UNIX_EPOCH;

use exif::{In, Tag, Value};
use sha2::{Digest, Sha256};

/// The names of the details, in the order in which they are printed
pub const NAMES: [&str; 6] = ["sha256", "size", "modified", "taken", "camera", "place"];

/// Returns the details of the file under their names. A detail that the file does not have, or that cannot
/// be read, is empty.
pub fn of(path: &Path) -> Vec<(&'static str, String)> {
    let data = std::fs::metadata(path).ok();
    let modified =
        data.as_ref().and_then(|data| data.modified().ok()).and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let exif =
        File::open(path).ok().and_then(|file| exif::Reader::new().read_from_container(&mut BufReader::new(file)).ok());
    let from_exif = |read: fn(&exif::Exif) -> Option<String>| exif.as_ref().and_then(read).unwrap_or_default();
    let values = [
        sha256(path).unwrap_or_default(),
        data.as_ref().map(|data| data.len().to_string()).unwrap_or_default(),
        modified.map(|since| time(since.as_secs())).unwrap_or_default(),
        from_exif(taken),
        from_exif(camera),
        from_exif(place),
    ];
    NAMES.into_iter().zip(values).collect()
}

fn sha256(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        match file.read(&mut part).ok()? {
            0 => break,
            length => hash.update(&part[..length]),
        }
    }
    Some(hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The time so many seconds after the start of 1970, in UTC
fn time(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // From days to a date, in years that start in March so that the leap day is the last one
    let shifted = days + 719_468;
    let (era, day_of_era) = (shifted / 146_097, shifted % 146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3_600, rest % 3_600 / 60, rest % 60)
}

/// The first text of a field, on one line and without what cannot be printed
fn text(exif: &exif::Exif, tag: Tag) -> Option<String> {
    let Value::Ascii(texts) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
    let text = String::from_utf8_lossy(texts.first()?);
    let text: String = text.chars().map(|character| if character.is_control() { ' ' } else { character }).collect();
    Some(text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|text| !text.is_empty())
}

/// When the picture was taken, as the camera wrote it: in its own time zone
fn taken(exif: &exif::Exif) -> Option<String> {
    text(exif, Tag::DateTimeOriginal).or_else(|| text(exif, Tag::DateTime))
}

/// The maker and the model of the camera
fn camera(exif: &exif::Exif) -> Option<String> {
    let (make, model) = (text(exif, Tag::Make), text(exif, Tag::Model));
    match (make, model) {
        // Many models already start with the name of the maker
        (Some(make), Some(model)) if model.to_lowercase().starts_with(&make.to_lowercase()) => Some(model),
        (Some(make), Some(model)) => Some(format!("{make} {model}")),
        (make, model) => make.or(model),
    }
}

/// Where the picture was taken, as latitude and longitude in degrees
fn place(exif: &exif::Exif) -> Option<String> {
    let degrees = |tag: Tag, reference: Tag, negative: &str| {
        let Value::Rational(parts) = &exif.get_field(tag, In::PRIMARY)?.value else { return None };
        if parts.len() != 3 || parts.iter().any(|part| part.denom == 0) {
            return None;
        }
        let degrees = parts[0].to_f64() + parts[1].to_f64() / 60.0 + parts[2].to_f64() / 3_600.0;
        let sign = if text(exif, reference)?.eq_ignore_ascii_case(negative) { -1.0 } else { 1.0 };
        Some(sign * degrees)
    };
    let latitude = degrees(Tag::GPSLatitude, Tag::GPSLatitudeRef, "S")?;
    let longitude = degrees(Tag::GPSLongitude, Tag::GPSLongitudeRef, "W")?;
    Some(format!("{latitude:.6},{longitude:.6}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::{Field, Rational};

    /// A JPEG picture with the EXIF fields
    fn jpeg(fields: &[Field]) -> Vec<u8> {
        let mut picture = std::io::Cursor::new(Vec::new());
        let white = image::RgbImage::from_pixel(4, 4, image::Rgb([255, 255, 255]));
        white.write_to(&mut picture, image::ImageFormat::Jpeg).unwrap();
        let picture = picture.into_inner();
        let mut writer = exif::experimental::Writer::new();
        fields.iter().for_each(|field| writer.push_field(field));
        let mut data = std::io::Cursor::new(Vec::new());
        writer.write(&mut data, false).unwrap();
        let data = data.into_inner();
        // After the two bytes that start a JPEG file, as its own part
        let mut file = picture[..2].to_vec();
        file.extend([0xff, 0xe1]);
        file.extend(u16::try_from(data.len() + 8).unwrap().to_be_bytes());
        file.extend(b"Exif\0\0");
        file.extend(data);
        file.extend(&picture[2..]);
        file
    }

    fn value<'a>(details: &'a [(&'static str, String)], name: &str) -> &'a str {
        &details.iter().find(|(known, _)| *known == name).unwrap().1
    }

    #[test]
    fn times_are_in_utc() {
        assert_eq!(time(0), "1970-01-01T00:00:00Z");
        assert_eq!(time(951_782_399), "2000-02-28T23:59:59Z");
        assert_eq!(time(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(time(1_709_251_199), "2024-02-29T23:59:59Z");
        assert_eq!(time(1_798_761_599), "2026-12-31T23:59:59Z");
        assert_eq!(time(4_102_444_800), "2100-01-01T00:00:00Z");
    }

    #[test]
    fn details_of_a_picture_with_exif_data() {
        let ascii =
            |tag, text: &str| Field { tag, ifd_num: In::PRIMARY, value: Value::Ascii(vec![text.as_bytes().to_vec()]) };
        let angle = |tag, parts: [(u32, u32); 3]| Field {
            tag,
            ifd_num: In::PRIMARY,
            value: Value::Rational(parts.iter().map(|&(num, denom)| Rational { num, denom }).collect()),
        };
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("picture.jpg");
        let fields = [
            ascii(Tag::Make, "Example"),
            ascii(Tag::Model, "Example  One\n"),
            ascii(Tag::DateTimeOriginal, "2024:02:29 12:30:45"),
            ascii(Tag::DateTime, "2025:01:01 00:00:00"),
            angle(Tag::GPSLatitude, [(48, 1), (30, 1), (0, 1)]),
            ascii(Tag::GPSLatitudeRef, "N"),
            angle(Tag::GPSLongitude, [(2, 1), (15, 1), (3600, 100)]),
            ascii(Tag::GPSLongitudeRef, "W"),
        ];
        let file = jpeg(&fields);
        std::fs::write(&path, &file).unwrap();
        assert!(image::load_from_memory(&file).is_ok(), "still a picture");

        let details = of(&path);
        assert_eq!(details.iter().map(|(name, _)| *name).collect::<Vec<_>>(), NAMES);
        assert_eq!(value(&details, "size"), file.len().to_string());
        let hash: String = Sha256::digest(&file).iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(value(&details, "sha256"), hash);
        let modified = value(&details, "modified");
        assert!(modified.len() == 20 && modified.starts_with("20") && modified.ends_with('Z'), "{modified}");
        assert_eq!(value(&details, "taken"), "2024:02:29 12:30:45");
        assert_eq!(value(&details, "camera"), "Example One");
        assert_eq!(value(&details, "place"), "48.500000,-2.260000");

        // Only what is there
        std::fs::write(&path, jpeg(&[ascii(Tag::Model, "One"), ascii(Tag::DateTime, "2025:01:01 00:00:00")])).unwrap();
        let details = of(&path);
        assert_eq!(
            (value(&details, "camera"), value(&details, "taken"), value(&details, "place")),
            ("One", "2025:01:01 00:00:00", "")
        );
        std::fs::write(&path, jpeg(&[ascii(Tag::Make, "Example"), ascii(Tag::Model, "Other")])).unwrap();
        assert_eq!(value(&of(&path), "camera"), "Example Other");
    }

    #[test]
    fn details_of_files_without_exif_data() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("picture.png");
        image::RgbImage::new(2, 2).save(&path).unwrap();
        let details = of(&path);
        assert_eq!(value(&details, "sha256").len(), 64);
        assert!(["taken", "camera", "place"].iter().all(|name| value(&details, name).is_empty()));
        // A file that is not there has no details, and that is not an error
        assert!(of(&directory.path().join("missing.png")).iter().all(|(_, value)| value.is_empty()));
    }
}
