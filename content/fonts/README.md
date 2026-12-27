# UI fonts (theme.ron `fonts`)

Both are SIL Open Font License 1.1 (license texts beside them), from github.com/google/fonts.

| File | Use | Source |
| :--- | :--- | :--- |
| `Jacquard12-Regular.ttf` | Headers: pixel blackletter, crisp at multiples of 12 px | Soft Type Project, github.com/scfried/soft-type-jacquard |
| `PixelifySans-Variable.ttf` | Body, labels, read-outs | github.com/eifetx/Pixelify-Sans |

The client embeds these with `include_bytes!`, so the wasm build needs no asset serving.

## Small figures

The number masks in [digits/masks.rs](../../crates/client/src/ui_view/digits/masks.rs)
are original pixel drawings by GPT-6.3 Astra for Artificers, licensed MIT OR Apache-2.0.
They cover 0–9, percent, slash and the S in a label such as S5. The client draws them
after text layout, preserving the metrics of the embedded fonts. The font files are unchanged.
