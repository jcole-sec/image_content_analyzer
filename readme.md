# Image Content Analyzer

## What?

`image_analyzer.py` is a script that will query images within a given directory path for the presence of specified keywords. It requires Tesseract binary installation for OCR functionality.

## Why?

Image files do not contain queryable text and require manual analysis to review. Additionally, image files produced by various sources can have misleading or missing extensions. 

Discovery Use Cases
- [Offensive] Post-exploitation for sensitive content
- [Defensive] Data Loss Prevention
- [Defensive] Data Classification and Marking requirements

## How?

This script leverages file magic bytes to identify images and OCR functionality to convert those images to text.

![Design](resources/mod1_design.png)

1. Scan directory path to identify files.
2. Identify file type based on extension and/or magic byte; Append to list if file is an image.
3. Perform OCR on files in the image list to produce companion text.
4. Query companion text for matches against a provided wordlist. Wordlist can contain keywords of interest based on use case (e.g. authentication token identifiers, regulated data markers, ...) 

## Future Improvements

- [ ] Include support for alternative OCR formats, such as PDF
- [ ] Better image differentiation (e.g., support for extension inclusions/exclusion lists, dictionary for magic response semantics,...)
- [ ] Copy identified matches to directory path for export
- [ ] Compile script with tesseract components bundled to run on target endpoints for remote analysis
- [ ] Utilize NLP to improve OCR results

## Install and usage

The script is in the [python](python/readme.md) folder, whose readme says how to install and run it.

## Demonstration

- Video: https://youtu.be/CPG5C2W5Vlo
