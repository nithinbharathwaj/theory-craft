# Fonts

The four families from `docs/design/ui/typography.md`, self-hosted, each under the SIL Open Font
License 1.1.

The font files and their licences are committed here byte for byte, so the build needs no network:
each family's directory holds its font file and its licence as `OFL.txt`, so the licence ships with
the font. `scripts/fontsLock.test.ts` checks every file against the sha256 in
`apps/web/fonts.lock.json`. `pnpm fonts:fetch` is only for changing a pin: it downloads the upstream
files listed below and checks them against the lock. Source Sans 3 and Source Code Pro carry the Reserved
Font Name "Source", so they are Adobe's own WOFF2 files, never subset or converted.

| Family | Version | Upstream file | Licence |
|---|---|---|---|
| Source Sans 3 | 3.052R | [adobe-fonts/source-sans `3.052R` `WOFF2/VF/SourceSans3VF-Upright.ttf.woff2`](https://github.com/adobe-fonts/source-sans/releases/tag/3.052R) | [LICENSE.md](https://github.com/adobe-fonts/source-sans/blob/3.052R/LICENSE.md), RFN "Source" |
| Source Code Pro | 2.042R-u/1.062R-i/1.026R-vf | [adobe-fonts/source-code-pro `2.042R-u/1.062R-i/1.026R-vf` `WOFF2/VF/SourceCodeVF-Upright.ttf.woff2`](https://github.com/adobe-fonts/source-code-pro/releases/tag/2.042R-u%2F1.062R-i%2F1.026R-vf) | [LICENSE.md](https://github.com/adobe-fonts/source-code-pro/blob/2.042R-u/1.062R-i/1.026R-vf/LICENSE.md), RFN "Source" |
| Cinzel | 2.000 | [googlefonts/Cinzel `dd598495` `fonts/variable/Cinzel[wght].ttf`](https://github.com/googlefonts/Cinzel/tree/dd598495b0fb2ad84270d5cc75d642d2f1e8eabf), saved as `Cinzel-wght.ttf`. The repository has no release tags, so the commit is pinned. | [OFL.txt](https://github.com/googlefonts/Cinzel/blob/dd598495b0fb2ad84270d5cc75d642d2f1e8eabf/OFL.txt) |
| Cormorant Garamond | 4.002 | [CatharsisFonts/Cormorant `v4.002` `fonts/webfonts/CormorantGaramond-MediumItalic.woff2`](https://github.com/CatharsisFonts/Cormorant/releases/tag/v4.002) | [OFL.txt](https://github.com/CatharsisFonts/Cormorant/blob/v4.002/OFL.txt) |
