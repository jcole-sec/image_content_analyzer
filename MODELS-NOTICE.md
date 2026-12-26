# The OCR models inside the release packages

The `image_analyzer` programs of the release packages hold the two models of their built-in OCR:

| File | SHA-256 |
|---|---|
| `text-detection.onnx` | `a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe` |
| `text-recognition.onnx` | `86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5` |

They are not the work of this project, and they are not changed:

> Ocrs models (https://github.com/robertknight/ocrs-models), trained on the HierText dataset by Google Research. Licensed under CC BY-SA 4.0.

The licence is the Creative Commons Attribution-ShareAlike 4.0 International licence: https://creativecommons.org/licenses/by-sa/4.0/legalcode

The files come from https://ocrs-models.s3-accelerate.amazonaws.com, where the author of the [ocrs](https://github.com/robertknight/ocrs) project publishes them. `image_analyzer --download-models` saves the same two files into a folder, from which they can be used and shared on under the same licence.

The licence of the models covers the models. It is not the licence of the rest of the program.
