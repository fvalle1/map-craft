# GPX extensions for device compatibility

GPX 1.1 allows extensions in other XML namespaces. GPS devices and the reference app read and write a few public vendor namespaces. MapCraft handles them as follows:

- It **preserves** every unknown extension on import, so the content is written back unchanged on export.
- It **reads and writes** the namespaces below, because they carry data users care about.

The namespace URIs and element names come from the schema files the vendor publishes for interoperability. The same `.xsd` files ship in the reference app's resources, which we read without copying them into the repo.

| Prefix | Namespace URI | Schema | What MapCraft uses |
|---|---|---|---|
| `gpxx` | `http://www.garmin.com/xmlschemas/GpxExtensions/v3` | `https://www8.garmin.com/xmlschemas/GpxExtensionsv3.xsd` | `WaypointExtension` (Proximity, DisplayMode, Categories, Address), `RouteExtension` / `TrackExtension` → `DisplayColor`, `RoutePointExtension` → `rpt` (the computed route geometry between route points) |
| `gpxtpx` | `http://www.garmin.com/xmlschemas/TrackPointExtension/v1` | `https://www8.garmin.com/xmlschemas/TrackPointExtensionv1.xsd` | `hr`, `cad`, `atemp`, `wtemp`, `depth` on track points: read and shown, never invented |
| `gpxtpx` (v2) | `http://www.garmin.com/xmlschemas/TrackPointExtension/v2` | `https://www8.garmin.com/xmlschemas/TrackPointExtensionv2.xsd` | Same as v1, plus `speed` (m/s), `course` and `bearing` (degrees). Written by current devices. Read and shown, never invented. A file keeps the version it came in with. GPX 1.0 `course`/`speed` are kept as `mc:course`/`mc:speed` and shown the same way |
| `trp` | `http://www.garmin.com/xmlschemas/TripExtensions/v1` | `https://www8.garmin.com/xmlschemas/TripExtensionsv1.xsd` | On route points: `ViaPoint` vs `ShapingPoint` (keeps our via/shaping distinction on devices), `CalculationMode`, `ElevationMode`, `TransportationMode`, `DepartureTime`, `StopDuration` |
| `tmd` | `http://www.garmin.com/xmlschemas/TripMetaDataExtensions/v1` | `https://www8.garmin.com/xmlschemas/TripMetaDataExtensionsv1.xsd` | Read and preserve |
| `ctx` | `http://www.garmin.com/xmlschemas/CreationTimeExtension/v1` | `https://www8.garmin.com/xmlschemas/CreationTimeExtensionv1.xsd` | Waypoint creation time |
| — | `.../AccelerationExtension/v1`, `.../PowerExtension/v1`, `.../PressureExtension/v1` | same pattern | Preserve only |

## Rules

- **On export, write only what is needed:**
  - `trp` route-point roles and `gpxx:DisplayColor`, so devices show routes as planned;
  - the other namespaces only when the data came in with them.
- **Colour:** `DisplayColor` takes a fixed set of named values (Black, DarkRed, DarkGreen, DarkYellow, DarkBlue, DarkMagenta, DarkCyan, LightGray, DarkGray, Red, Green, Yellow, Blue, Magenta, Cyan, White, Transparent). Our track palette maps to the nearest one, and the exact colour is kept in our own namespace.
- **Our own namespace:** `https://github.com/fvalle1/map-craft/xmlschemas/v1` (a namespace identifier only; it need not resolve) (prefix `mc`), for data that has no standard home: exact colour, our symbol id, the legacy symbol name, notes. Its schema is our own work and lives in the repo once it is written.
- **Round-trip test:** import → export → import gives the same items, and the unknown-extension XML is identical after canonicalisation.
