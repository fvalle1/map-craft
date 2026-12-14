# MapCraft app icon

[MapCraft.svg](MapCraft.svg) is the square, full-bleed master. The standalone
[MapCraft.icns](MapCraft.icns) includes a margin and rounded corners. Use
the master when a system pipeline supplies its own mask.

To reproduce the standalone export, take the `mark` group in
[the contact sheet](../icons/preview.svg) inside a 1024 × 1024 SVG. It
includes the original paths, gradients and the export clip. The master is
scaled to 824 × 824, offset by 100 px on both axes, then clipped in the
1024 px coordinate system. When changing the artwork, update the group
from the master and retain the clip outside the transformed group.

Render the group separately at each pixel size, preserving alpha. The first
export used resvg 0.45.1. On macOS, save these PNGs in a directory named
`MapCraft.iconset` and run `iconutil -c icns MapCraft.iconset`.

| Points | Standard file | Retina file | Pixels |
| ---: | --- | --- | --- |
| 16 | `icon_16x16.png` | `icon_16x16@2x.png` | 16, 32 |
| 32 | `icon_32x32.png` | `icon_32x32@2x.png` | 32, 64 |
| 128 | `icon_128x128.png` | `icon_128x128@2x.png` | 128, 256 |
| 256 | `icon_256x256.png` | `icon_256x256@2x.png` | 256, 512 |
| 512 | `icon_512x512.png` | `icon_512x512@2x.png` | 512, 1024 |

The committed file uses PNG entries at all ten sizes. A macOS export can
use a different encoding for the same artwork.
