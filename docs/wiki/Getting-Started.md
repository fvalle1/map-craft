[MapCraft field guide](Home.md) / Getting started

# Your first two stops

## Install the Mac preview

[Download the Apple silicon preview](https://nightly.link/fvalle1/map-craft/actions/runs/49515653188/MapCraft-0.1.0-macOS-arm64-preview.zip) without signing in. Unzip the file, open the DMG and drag **MapCraft** into **Applications**. The preview has no Developer ID signature or Apple notarization. macOS may block it.

## Sketch a route

You can try the planner with an empty library. These sample coordinates are just for practising.

1. Choose **File → Plan route…** and select **Direct**.
2. Enter `44.3900, 7.5500` for **Start** and `44.4050, 7.5700` for **Destination**. MapCraft takes latitude first.
3. Choose **Preview route**. Drag the line to add a bend, then press **Enter** to save. **Escape** discards the draft.
4. Double-click the saved route in the sidebar to centre it on the map.

**Direct** connects stops with straight lines, even across a lake or a cliff. To follow paths, [set up offline routing](Offline-Routing.md).

## Already have a trip?

Open **File → Import → GPX…** for a file from a friend or a GPS. For a whole collection, [bring your BaseCamp library](BaseCamp-Import.md). MapCraft saves your trips locally. Choose **File → Back Up Library…** to make a separate copy.
