# 035 Route on the installed .gmap map
Status: done — part A (#94); part B research (#113): one-way and access stay unknown until verified on real maps
Owner: Astra (Codex)
Branch: task/035-net-nod-research
Depends on: 005, 030, 032 (done)
Owns: a routable-line API in `crates/gmap` (no routing logic there), a graph builder from map lines in `crates/route` (new module; the OSM builder stays), graph-source selection in `crates/engine` routing commands, the planner's source messages in `crates/ui`, `mapcraft-cli route` options

Part A merged in PR #94. [PR #113](https://github.com/fvalle1/map-craft/pull/113) records the Part B research and asks the app agent to update the format spec and source index.

## Goal
Plan routes on the user's installed `.gmap` maps with no download and no extract (`docs/spec/ux.md` §7 "Where the routing graph comes from"; findings in `docs/spec/formats/img-format.md` §8). User decision, 2026-12-15: avoid downloads; the maps already on disk are the source.

## Part A: graph from the map's lines (do this first)
- **gmap:** expose, per line feature, whether its label goes through NET (RGN label bit 0x800000: the map builder's routable roads), and its raw label. Read only the tiles and subdivisions around the requested area, at the most detailed level.
- **Graph:** nodes at line vertices shared by two or more routable lines, and at line ends; edges are the stretches between them with their geometry and geodesic length (`geo`). Merge duplicate overlay lines (same vertices, different type). Join across tile borders by equal coordinates; report how many tile-border ends found no partner.
- **Attributes:** a per-style type table mapping line types to MapCraft way classes (road, track, path, alpine path, steps, ferry/lift, not walkable), with an "unknown type" class that is walkable but penalised and reported. Parse a SAC grade from labels when present (`(T1)`…`(T6)`), so the existing max-SAC rule applies; without a grade, use the class's default and say the grade is unknown. One-way and access: unknown in part A, walking ignores one-way.
- **Area and cache:** build for the via points' bounding box plus a margin (grow and retry once if no route), in the background; cache per map file set + area + format version; never write into the map folder.
- **Selection:** engine route commands and `mapcraft-cli route plan --map <bundle.gmap>` use the base map's graph when it is a routable `.gmap` and no `--graph`/extract is given. The result's description names the source ("from Freizeitkarte ALPS WEST; trail grades from labels; one-way and access unknown").
- **Cycling profiles** on a map graph: allowed only on road/track/path classes the table marks as bicycle-capable; say access is unknown.

## Part B: NET/NOD (research, separate PR, may stop at a written finding)
Decode one-way, road class and the foot/bicycle access bits from NOD Table A and NET1, from documentation only (OSM wiki NOD page, CC BY-SA; Herbert Oppmann's IMG subfiles PDF; Pinns notes) and differential observation on the user's maps. Do NOT read mkgmap source (mixed GPL-2-only files) or any code under an incompatible licence; check each project's licence before reading code (CLAUDE.md rule 5). Record findings in `docs/spec/formats/img-format.md` via the app agent (raise them in the PR).

### Part B findings and handoff

The public sources support a **five-byte Table A record** for the documented variant. They disagree on its contents. Keep one-way and access unknown in the planner and CLI.

- [Oppmann, 2019-11-16, pp. 21–23](https://ge0mlib.com/papers/File_Formats/rvrs/Garmin_IMG_Subfiles.pdf#page=21) identifies the NOD header field at `0x23` as Table A's record size. This edition leaves NET and the NOD section bodies unfinished.
- [Pinns, NET1](https://www.pinns.co.uk/osm/net.html) and [Willink, pp. 42–43](https://www.pinns.co.uk/osm/docs/expl_img2015.pdf#page=42) show variable-length road records. Labels, subdivision references and optional address fields affect the position of a NOD2 pointer. No fixed offset gives a direction or access mask.
- The [OpenStreetMap Wiki contributors, NOD §2.4, revision 698792](https://wiki.openstreetmap.org/w/index.php?title=OSM_Map_On_Garmin/NOD_Subfile_Format&oldid=698792#Table_A) (CC BY-SA 2.0) suggest testing byte +3 for one-way (`0x10`) and class (`0x60`), and byte +4 for pedestrian and bicycle exclusions (`0x10` and `0x20`). These are **hypotheses** using zero-based bits. [Willink, p. 46](https://www.pinns.co.uk/osm/docs/expl_img2015.pdf#page=46) interprets +4 as a road identifier. Both descriptions allocate 32 bits to three bytes and place a toll bit outside an eight-bit field.

`MAPCRAFT_TEST_GMAP` was unset. No differential checks ran. Before enforcing any flag, verify record alignment and match each candidate to the correct NET1 road and RGN segment. Check known pedestrian-only, bicycle-only, shared and one-way examples in both directions. Preserve the original orientation through overlay reversal and splitting. Report aggregate results only. Ambiguous matches must stay unknown.

## Acceptance
- Synthetic tiles (extend `crates/gmap/tests/it/fixture.rs`): two crossing routable lines sharing a vertex give a junction; a non-routable line (no NET label) is never used; an overlay duplicate does not create parallel edges; two tiles meeting at a border are joined; a `(T4)` label is excluded under max SAC T3.
- Route tests in `crates/route`: a route on a synthetic map graph exists and its length equals the sum of its edges; lowering the max SAC never shortens it.
- Opt-in, with `MAPCRAFT_TEST_GMAP`: plan Malbun → Pfälzerhütte (Liechtenstein) on the Freizeitkarte map, and a short route near Cuneo on the Italy map; report length, build time and memory in the PR; if `MAPCRAFT_TEST_PBF` is also set, report the difference from the OSM route (not asserted).
- No network access anywhere in this code path. No map bytes in fixtures.

## Out of scope
Downloading routing data (rejected by the user). Turn restrictions. Motor routing.
