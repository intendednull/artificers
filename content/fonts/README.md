# UI fonts (theme.ron `fonts`)

Both are SIL Open Font License 1.1 (license texts beside them), from github.com/google/fonts.

| File | Use | Source |
| :--- | :--- | :--- |
| `Jacquard12-Regular.ttf` | Headers: pixel blackletter, crisp at multiples of 12 px | Soft Type Project, github.com/scfried/soft-type-jacquard |
| `PixelifySans-Variable.ttf` | Body, labels, read-outs | github.com/eifetx/Pixelify-Sans |

The client embeds these with `include_bytes!`, so the wasm build needs no asset serving.
