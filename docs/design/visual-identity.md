# MapCraft visual identity

## Name and mark

Write **MapCraft** as one word, with a capital M and C. Set it in the system
sans serif at semibold weight. In the compact toolbar, use a 24 px mark, an
8 px gap and 17 px type on a common optical centre. Leave 12 px of clear
space on either side. When the lockup no longer fits, keep the controls and
hide the entire lockup. Use live text so system type settings apply.

The mark is a cream trail that climbs through two overlapping ridges to an
amber sun. The switchback is wide enough to survive a 16 px rendition.
The square 1024 px master in [assets/brand](../../assets/brand/) keeps
the artwork full bleed for the [macOS system mask](https://developer.apple.com/design/human-interface-guidelines/app-icons/).
The standalone ICNS export has its own rounded silhouette and transparent
margin. Use the SVG master for future layered exports to avoid masking twice.

## Desktop colours

Use these opaque sRGB tokens. The four backgrounds are listed in the same
order as the contrast columns below. The map canvas is the fallback colour
under missing tiles. Put labels on opaque surfaces over imagery.

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| surface | `#FFFFFF` | `#232B32` | Toolbar, popovers and map controls |
| panel | `#F6F8F9` | `#1D242B` | Sidebar, inspector and dock |
| tint | `#DEF2EB` | `#1D4A44` | Selected tool background |
| canvas | `#DEE7E4` | `#2E393F` | Empty map and hover background |
| text | `#192B34` | `#EDF4F6` | Primary type and glyphs |
| muted | `#51636E` | `#B1C4CD` | Secondary labels |
| accent | `#00695B` | `#6CDDC1` | Selection, focus and primary actions |
| boundary | `#637783` | `#99AFB9` | Meaningful control outlines |
| needle | `#B6372B` | `#FF8B75` | North indicator |
| line | `#D2DCE0` | `#415059` | Decorative dividers only |

### Contrast checks

Ratios use linearised sRGB relative luminance, with 0.05 added to each
luminance before dividing the lighter by the darker. Minimums are 4.5:1 for
text and 3:1 for controls. Boundary and needle are graphics only. The line
token never conveys a state or marks a required control edge.

| Theme and foreground | Surface | Panel | Tint | Canvas |
| --- | ---: | ---: | ---: | ---: |
| Light text | 14.62 | 13.72 | 12.54 | 11.60 |
| Light muted | 6.25 | 5.87 | 5.36 | 4.96 |
| Light accent | 6.62 | 6.22 | 5.68 | 5.25 |
| Light boundary | 4.67 | 4.38 | 4.00 | 3.70 |
| Light needle | 5.88 | 5.52 | 5.04 | 4.67 |
| Dark text | 12.90 | 14.09 | 8.92 | 10.64 |
| Dark muted | 7.96 | 8.70 | 5.51 | 6.57 |
| Dark accent | 8.71 | 9.52 | 6.03 | 7.19 |
| Dark boundary | 6.28 | 6.86 | 4.34 | 5.18 |
| Dark needle | 6.29 | 6.87 | 4.35 | 5.19 |

## Tracks and waypoints

Draw tracks with a 3 px core over a 7 px white casing. The 2 px white
margin on each side keeps contrast predictable over shadows, woodland,
water and dense contour lines. Use the same colours for waypoint discs.
The white glyph and rim always touch the disc. Add a slim dark outer edge
so the disc stays distinct on snow. Give the selected item an additional
focus ring and use a dashed line for a planned route. Keep the line solid
for a recorded track.

| Colour | Core or disc | White glyph or casing | Woodland #BFDAB0 | Water #DEE7E4 | Ground #EFEACD |
| --- | --- | ---: | ---: | ---: | ---: |
| Pine | `#00695B` | 6.62 | 4.37 | 5.25 | 5.46 |
| Blue | `#225898` | 7.20 | 4.75 | 5.71 | 5.94 |
| Violet | `#733D96` | 7.40 | 4.89 | 5.87 | 6.11 |
| Ochre | `#9D4214` | 6.52 | 4.30 | 5.17 | 5.37 |
| Red | `#AB2C42` | 6.62 | 4.37 | 5.25 | 5.46 |
| Slate | `#374E5B` | 8.74 | 5.77 | 6.93 | 7.21 |

The last three columns are sample terrain swatches. Raster tiles vary across
sources and zoom levels, so the white casing is required on every map.
The track palette stays the same when the window changes theme.

## Drawing and interaction

- Use a 24 × 24 viewBox with a 2 px optical inset and 1.5 px round strokes,
  caps and joins. At 16 px that stroke is one physical pixel at 1×.
- Toolbar artwork inherits `currentColor`. Outline tools and containers.
  Fill only compact features such as arrowheads, route nodes and the active
  side of a panel glyph. A tinted plate and underline identify selection.
  Keyboard focus uses a 2 px accent edge. Keep at least a 34 px hit target.
- Waypoints use a white pictogram on a coloured disc. Each category has a
  recognisable silhouette. The six generic pins have different centre shapes
  as a second cue. Keep the pictogram upright as the map rotates.
- Use the stable symbol ID for storage and the English name as the translation
  key and accessible name. Search names, categories and keywords. Keep labels
  beside ambiguous controls, and provide keyboard-accessible tooltips.
- Inspect the [contact sheet](../../assets/icons/preview.svg) at its natural
  size. Each row shows the same drawing at 16, 24 and 48 px on both themes.

## Asset handoff

The [toolbar drawings](../../assets/icons/ui/) inherit the foreground
colour. Supply the text or accent token when rasterising. The
[waypoints](../../assets/icons/symbols/) keep their own paints on both
themes. The [catalogue](../../assets/icons/symbols/symbols.json) resolves
each ID to a filename relative to the catalogue. Localise the name for
display and retain the ID across language changes.

When replacing a drawing, update its matching group in the contact
sheet. Keep the instances at all three sizes. The [export notes](../../assets/brand/README.md)
describe the macOS files.
