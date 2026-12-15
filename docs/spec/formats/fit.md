# FIT files: what MapCraft imports

User request, 2026-12-15 (task 039). FIT is the binary format GPS units, watches and bike computers use for recorded activities and for courses. This note says what MapCraft makes from each kind of file. It does not cover how the bytes are laid out; that is the job of the parser library.

## Reading the bytes
- **Parser:** [`fitparser`](https://crates.io/crates/fitparser) (MIT, pure Rust). Note its licence in the PR that adds it.
- **Protocol:** the FIT protocol is publicly documented by its owner (the FIT SDK documentation, "FIT Protocol" and "FIT File Types"). We use that documentation for behaviour and field meanings only; no SDK code is copied.
- **Units:**
  - positions are semicircles, converted to degrees in `geo`;
  - times count seconds from 1989-12-31 00:00 UTC (`chrono`; no hand-rolled date maths);
  - `enhanced_*` fields win over their 16-bit counterparts.

## What each file becomes

| File type (`file_id.type`) | Becomes | Details |
| --- | --- | --- |
| **Activity** (4) | one **track** | **Points:** every `record` with a position gives a point with its time and elevation. Records without a position are kept only for their sensor values.<br>**Segments:** a new segment starts at each timer stop/start pair, so pauses are not drawn as straight jumps.<br>**Name:** the sport and the local start date and time, e.g. "Hiking 2026-08-14 07:32".<br>**Activity:** from `sport`/`sub_sport` (table below).<br>**Notes:** the totals from the `session` messages: distance, moving time, ascent and descent as the unit recorded them. These are kept as recorded and are not used for MapCraft's own statistics. |
| **Course** (6) | one **track**, plus **waypoints** | **Track:** the course line comes from its `record` messages. Its name is the course name.<br>**Waypoints:** each `course_point` becomes a waypoint on the line, with its name and a symbol chosen by its kind (summit, water, food, danger, first aid, generic, turn).<br>**Placement:** the track and its waypoints are put in the same list. A list is created and named after the course when the import has no target list. |
| **Workout, settings, totals, monitoring, device, …** | nothing | The import report names each file and says "not a track or course". These are never a silent skip. |

## Sensor data
The library stores, as recorded, aligned with the track points:
- heart rate;
- cadence;
- temperature;
- power.

They are exported to GPX with the TrackPointExtension namespace, like sensor data from GPX imports. Speed and distance channels are not stored: MapCraft computes its own from the points.

## Sport → activity

| FIT sport / sub-sport | MapCraft activity |
| --- | --- |
| hiking; walking / hiking | Hiking |
| walking (other) | Walking |
| mountaineering | Mountaineering |
| running, trail running | Walking (noted as "recorded as running") |
| cycling / road, generic | Cycling (touring) |
| cycling / mountain, gravel | Mountain biking |
| e-biking | Cycling (touring), noted "e-bike" |
| anything else | no activity; the sport name goes in the notes |

## Damaged files
- **Bad checksum or truncated file:** import the messages that decode, and mark the import report entry as damaged ("data after 01:42:10 could not be read").
- **No decodable record:** nothing is imported, and the report says why.
- **Never panic:** the parser sweep includes truncated, bit-flipped and oversized-definition files.

## Already imported
Duplicates are detected and handled as for GPX (`ux.md` §2 "Importing something already in the library"). The source identity is the file's content hash plus the FIT `file_id` serial number and time created.

## Sources
- FIT SDK documentation, publicly available from the protocol owner: the FIT protocol overview, the file types, and the meanings of the activity, course and course-point messages. Read for behaviour only.
- The `fitparser` crate's README and API documentation (MIT).
- The folder layout of the user's handheld, observed read-only on 2026-12-15: activities in `Garmin/Activities`, courses in `Garmin/Courses`, both `.fit`. No file contents were copied.
