# The Python build

`image_analyzer.py` is the script this tool started with. It queries the images within a directory path for the presence of specified keywords. The [main readme](../readme.md) says what the tool is for and describes the Rust program, which needs neither Python nor Tesseract.

## Install

### Windows Prerequisites

#### Install Tesseract
- download and run latest installer from https://digi.bib.uni-mannheim.de/tesseract/

#### Install Python Libraries
```
pip3 install -r python/requirements.txt
```

Library resources:
- `python-magic`: libmagic file identification library (ref: https://github.com/ahupp/python-magic). On Windows, `python-magic-bin` is installed in its place, since it brings libmagic with it
- `pytesseract` : Python wrapper for Tesseract OCR utility (ref: https://github.com/madmaze/pytesseract)

---

### Linux Prerequisites 
- *tested on Ubuntu 20.04 with Python 3.11 upgrade*

#### Install Tesseract

```
sudo apt install tesseract-ocr
sudo apt install libtesseract-dev
```
- documentation available at https://tesseract-ocr.github.io/tessdoc/Installation.html

#### Install Python Libraries
```
pip3 install -r python/requirements.txt
```

## Usage

Run it from the top folder of the repository, where `keywords.txt` and `test_images` are:

```
python3 python/image_analyzer.py -d test_images
```

help
```
usage: image_analyzer.py [-h] [-d DIRECTORY] [-f FILE] [-t | --text | --no-text]

image_analyzer.py is a script which will query images within a given directory path for the presence of specified keywords.

options:
  -h, --help            show this help message and exit
  -d DIRECTORY, --directory DIRECTORY
                        The directory path to scan.
                        Default value: [current directory]
  -f FILE, --file FILE  The path to the keyword list file.
                        The keyword list file should contain one term per line.
                        Default value: [./keywords.txt]
  -t, --text, --no-text
                        Print text associated with OCR keyword matches.
                        Default value: False (--no-text)

For support, contact https://github.com/jcole-sec.
```

## How it differs from the Rust program

- It always needs Tesseract and libmagic.
- A file is taken for an image if libmagic's description of it contains the word "image", and a few extensions are left out. The Rust program reads the first bytes of each file itself.
- Images with a color table, which many PNG and GIF files are, are passed to Tesseract as the numbers of their colors and not as the colors. Their text is then mostly not found. In `test_images`, this hides the match in `credentialsfileview.png`.
- An empty line in the keyword file matches every image.
- The images are checked in the order in which the system lists them, not in the order of their paths.
