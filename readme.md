# ocrgrep

## What?

ocrgrep is a program that will query images within a given directory path for the presence of specified keywords.

It is written in Rust and reads the text of the images itself, so no other program has to be installed. If [Tesseract](https://tesseract-ocr.github.io/tessdoc/Installation.html) is installed, it can use that too. The earlier [Python build](python/readme.md), `ocrgrep.py`, stays in this repository.

## Why?

Image files do not contain queryable text and require manual analysis to review. Additionally, image files produced by various sources can have misleading or missing extensions.

Discovery Use Cases
- [Offensive] Post-exploitation for sensitive content
- [Defensive] Data Loss Prevention
- [Defensive] Data Classification and Marking requirements

## How?

The program leverages file magic bytes to identify images and OCR functionality to convert those images to text.

```mermaid
flowchart LR
    A[Directory] -->|search recursively| B[Files]
    B -->|first bytes<br>are those of an image| C[Images]
    C -->|OCR: built in,<br>or Tesseract| D[Text of<br>each image]
    K[Keyword file] --> E
    D --> E[Search for<br>the keywords]
    E --> F[Matches:<br>keyword and file]
```

1. Scan directory path to identify files.
2. Identify file type based on magic bytes, whatever the extension is; append to list if file is an image. PNG, JPEG, GIF, BMP, TIFF and WebP images are read.
3. Perform OCR on files in the image list to produce companion text.
4. Query companion text for matches against a provided wordlist. Wordlist can contain keywords of interest based on use case (e.g. authentication token identifiers, regulated data markers, ...)

The images and their text stay on your computer. Nothing is sent anywhere.

## Future Improvements

- [x] Include support for alternative OCR formats, such as PDF: `--pdf`
- [x] Better image differentiation: extension inclusion and exclusion lists with `--include` and `--exclude`, and a size limit with `--max-size`
- [x] Copy identified matches to directory path for export: `--copy-to`
- [x] Run on target endpoints without Tesseract: the Rust build has its own OCR, and the programs of the release packages hold its models
- [ ] Utilize NLP to improve OCR results. For now, `--fuzzy` finds terms that the OCR misread by a few characters

## Install

Download the package for your system from the [latest release](https://github.com/jcole-sec/image_content_analyzer/releases/latest) and unpack it. There are packages for Linux, Windows and macOS, and a `SHA256SUMS` file to check them with. The program is one file that needs nothing else: from version 0.2.0 on, the models of its built-in OCR are inside it. Up to version 0.3.0 the program was named `image_analyzer`, its script `image_analyzer.py` and its variable `IMAGE_ANALYZER_MODELS`.

Or build the program yourself, which needs [Rust](https://rustup.rs/) 1.94 or later:

```
cd rust
cargo build --release
target/release/ocrgrep --download-models
```

The program file is then `target/release/ocrgrep` (`ocrgrep.exe` on Windows). `--download-models` downloads the two models of the built-in OCR, about 12 MB, into a `models` folder beside the program. They come from the server of the [ocrs](https://github.com/robertknight/ocrs) project, and a file that is not the tested version is not kept. To use the program elsewhere, copy it together with that folder.

The models are the work of the ocrs project: Ocrs models (https://github.com/robertknight/ocrs-models), trained on the HierText dataset by Google Research. Licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

To build a program that holds the models, as the release packages do, download them into `rust/models` and turn the feature on:

```
cd rust
cargo run -- --download-models --models models
cargo build --release --features bundled-models
```

[MODELS-NOTICE.md](MODELS-NOTICE.md), which is part of every package, says more about the models and their licence.

Without the models, the program uses Tesseract if it is installed.

## Usage

```
ocrgrep queries the images within a given directory path for the presence of specified keywords.

Usage: ocrgrep [OPTIONS]

Options:
  -d, --directory <DIRECTORY>  The directory path to scan [default: current directory]
  -f, --file <FILE>            The path to the keyword list file, with one term per line, or a
                               pattern after "re:" [default: keywords.txt]
  -w, --word                   Find a term only as a whole word, not inside a longer word
      --fuzzy <NUMBER>         Also find a term with up to this many wrong, missing or extra
                               characters, as the OCR may have misread it. A term can have one for
                               every four of its characters [default: 0]
      --format <FORMAT>        How the matches are printed [default: text]
                               - text: For reading, in the form that the Python script prints
                               - json: One JSON document, printed when all images are read
                               - csv:  One line for each match, after a line with the column names
      --details                Also print what identifies each image with a match, its SHA-256,
                               size and time of change, and what its EXIF data says about when,
                               with what camera and where it was taken
  -t, --text                   Print the text of the images in which a keyword was found
      --no-text                Do not print that text (the default)
      --pdf                    Also read PDF files: the text of their pages, and the text of the
                               pictures in them
      --include <EXTENSIONS>   Read only files with these extensions, separated by commas, for
                               example png,jpg
      --exclude <EXTENSIONS>   Do not read files with these extensions
      --max-size <SIZE>        Do not read files that are larger than this, for example 500KB or 20MB
      --copy-to <DIRECTORY>    Copy the images in which a keyword was found into this folder
  -j, --jobs <NUMBER>          How many images are read at the same time [default: 2 with the
                               built-in OCR, which uses all processors for one image, and the
                               number of processors with Tesseract]
      --ocr <ENGINE>           How the text of an image is read [default: auto]
                               - auto:      The built-in OCR if it has its models, otherwise Tesseract
                               - built-in:  The OCR that is part of this program
                               - tesseract: The Tesseract program, which has to be installed
      --models <DIRECTORY>     A folder with the models of the built-in OCR [default: "models"
                               beside the program if it has them, then the models inside the
                               program] [env: OCRGREP_MODELS]
      --download-models        Download the models of the built-in OCR, about 12 MB, into the models
                               folder, and stop
      --tesseract <PROGRAM>    The Tesseract program, if it is not found by itself
  -h, --help                   Print help
  -V, --version                Print version

A line of the keyword file that starts with re: is a regular expression, for example
re:\bAKIA[0-9A-Z]{16}\b
Images are found by what they hold, not by their extension.
The built-in OCR reads the Latin alphabet. For other writing, use --ocr tesseract.
```

For example, with the images and the keyword file of this repository:

```
$ ocrgrep -d test_images
[*] 5 images found. Their text is read with the built-in OCR.
[+] Match found:
 keyword: spider
 file: test_images/IMG_8441.jpg

[+] Match found:
 keyword: username
 file: test_images/Screenshot 2023-03-04 150657.png
...
[*] Keywords found in 4 of 5 images.
```

- Keywords are compared without regard to case. Empty lines in the keyword file are left out.
- With `--word`, a term is found only as a whole word: `pass` is then not found in `password`.
- With `--fuzzy`, a term is also found if the text has it with a few wrong, missing or extra characters, which is what an OCR does to some words: with `--fuzzy 1`, `password` is found in `passw0rd` and in `pasword`. A term can have one such character for every four of its own, so terms of up to three characters are only found as they are. A match then has one more line, `written:`, with what the text has in the place of the term, and JSON and CSV have a `written` value, which is empty where the term was found as it is. Expect more false matches the higher the number: `spider` is one character from `slider`.
- A line that starts with `re:` is a [regular expression](https://docs.rs/regex/latest/regex/#syntax), for what a fixed term cannot describe. It is also compared without regard to case, and `^` and `$` stand for the start and end of a line. A match shows the line as it was written. `--word` and `--fuzzy` do not change patterns; use `\b` in them.

  ```
  secret
  re:\bAKIA[0-9A-Z]{16}\b
  re:\b\d{4}([ -]?\d{4}){3}\b
  re:pass(word|phrase)s?\s*[:=]
  ```
- With `--text`, the whole text of an image follows each of its matches.
- The lines that start with `[*]` at the beginning and the end go to the error output, so the matches can be saved to a file on their own.
- With `--format json` or `--format csv`, the matches are printed for other programs. Both hold the text of the image as well if `--text` is given.

  ```
  $ ocrgrep -d test_images --format csv
  file,keyword
  test_images/IMG_8441.jpg,spider
  ...
  $ ocrgrep -d test_images --format json
  {
    "images": 5,
    "matches": [
      {"file": "test_images/IMG_8441.jpg", "keyword": "spider"},
      ...
    ],
    "errors": []
  }
  ```

  In JSON, `errors` lists the images that could not be read, each with a `file` and a `reason`. With CSV, they are reported on the error output.
- With `--pdf`, PDF files are read as well. Like images, they are found by what they hold. A PDF file is one file with one text: the text of its pages as the file holds it, and what the OCR reads in the pictures on them, which is where the text of a scanned page is. The pages are not drawn, so there are limits:
  - Pictures stored as JPEG or as plain points, in gray, colors or with a color table, are read. Pictures in JPEG 2000, JBIG2 or fax coding, which some scanners write, are not: a line at the end says how many there were.
  - Text that is drawn with lines, and text in fonts that do not say which characters they hold, is not found.
  - A PDF file that needs a password is reported as a file that could not be read.
- `--include`, `--exclude` and `--max-size` leave files out before anything of them is read, which saves time in large directories. Extensions are compared without regard to case, with or without their dot. What is left is still checked for being an image by what it holds. Note that `--include` also leaves out images with a misleading extension or none.
- With `--details`, each match also has what identifies its image and what the image says about its origin, for use as evidence:

  | Name | What it is |
  |---|---|
  | `sha256` | the SHA-256 of the file |
  | `size` | the size of the file in bytes |
  | `modified` | when the file was last changed, in UTC |
  | `taken` | when the picture was taken, as the camera wrote it in its own time zone |
  | `camera` | the maker and model of the camera |
  | `place` | where the picture was taken, as latitude and longitude in degrees |

  The last three come from the EXIF data of the image, which screenshots do not have and which whoever made the file could set to anything. In the text output, only the details that an image has are printed. In JSON and CSV, the others are empty.
- With `--copy-to`, each image in which a keyword was found is also copied into the given folder, for example to hand the findings on. A copy has the path that the image has below the scanned directory, so two images with the same name stay apart. The folder can be below the scanned directory: a later run does not read the copies.
- The exit code is 0, or 1 if an image could not be read or copied or no OCR is available, or 2 for wrong options, a keyword file that cannot be used or a directory that does not exist.

### The two OCR engines

| | Built in | Tesseract |
|---|---|---|
| Needs | its two models, which the programs of the release packages hold, see Install | the Tesseract program |
| Reads | the Latin alphabet | what its language files cover |
| Chosen with | `--ocr built-in`, or by itself if it has its models | `--ocr tesseract`, or by itself if they are not |

On the five test images, the built-in OCR finds the five matches that Tesseract 5 finds, and one more. One second or less is needed for each image.

Several images are read at the same time, and the matches are still printed in the order of the paths. This helps Tesseract most, since it uses one processor for an image: 40 images took 21 seconds one after the other and 3 seconds together, on a computer with 20 processors. The built-in OCR already uses all processors for one image, so there the gain was about 15 percent. `--jobs` sets the number.

Tesseract is looked for on the `PATH`, and on Windows also in `C:\Program Files\Tesseract-OCR`. If it is somewhere else, name it with `--tesseract`.

## Python build

`ocrgrep.py`, in the [python](python/readme.md) folder, is the script this tool started with. It needs Python, Tesseract and libmagic. Its readme says how to install and run it, and how it differs.

## Demonstration

- Video: https://youtu.be/CPG5C2W5Vlo
