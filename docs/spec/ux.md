# MapCraft UX specification

Each area has three parts:

- **Reference**: what the discontinued reference app does, in our own words. The source is a screenshot in `screens/`, or a feature seen in the app's resource files (see README "Sources").
- **MapCraft**: what we build. Where it differs from the reference, the reason is given.
- **Accept**: criteria a test or a person can check. Where possible they run headless, through engine commands or `mapcraft-cli`.

Command ids such as `library.new_list` are listed in [menus.md](menus.md).

---

## §0 Scope: what we drop

The reference app also serves drivers, boaters, pilots, geocachers and its vendor's ecosystem. MapCraft is for hikers. We **do not build**:

| Reference feature | Why dropped |
|---|---|
| Driving routing options: motorways, carpool lanes, tolls, U-turns, "curvy roads", average driving speeds | Not hiking |
| Address, intersection and postal-code search; third-party business reviews in search | Needs online commercial data. Offline OSM place search replaces it (§8) |
| Map unlock codes, "buy maps", locked-map handling | We read only maps the user already has, unlocked |
| Downloading vendor satellite imagery; raster overlay imagery (`.jnx`) | Proprietary service and format. Open imagery tile layers may come later |
| Sharing "adventures" to the vendor's website, and photo uploads to web albums | Vendor service. Export GPX plus photos instead (later) |
| Multi-day trip planner with "hubs" (`menu-trip-planner.png`) | Low value for hikers as built. A later *multi-day plan* that splits a route into stages with overnight stops may replace it |
| Marine and aviation waypoint types; tide and current graphs | Out of scope |
| Programming map cards | Obsolete hardware |

---

## §1 Main window layout

**Reference** (`main-window.png`):

- A single window with a toolbar and a left sidebar split into two stacked panes: the library tree above, the items of the selected list below. The map fills the rest.
- A status bar at the bottom summarises the selection, e.g. a track's name, total distance, elapsed time and total ascent/descent.
- On-map controls sit in a translucent overlay: pan arrows, zoom and detail sliders, label/overlay toggles and a compass rose. A north arrow and a scale bar are drawn on the map.
- The toolbar groups: device send/receive, assistants, activity picker, map tools, creation tools, overview-map toggle, notifications and search.

**MapCraft:**

```
┌ toolbar: [Import] [Send▾] │ [Activity▾] │ tools H Z V M │ W R T │ [Maps▾] │ search… ┐
├────────────┬────────────────────────────────────────────┬──────────────┤
│ Library    │                                            │  Inspector   │
│  tree      │                 Map                        │  (collapsible│
├────────────┤                                            │   ⌘⌥I)       │
│ Items of   │                                            │              │
│ selected   ├────────────────────────────────────────────┤              │
│ list       │  Elevation profile (collapsible, ⌘⌥P)      │              │
├────────────┴────────────────────────────────────────────┴──────────────┤
│ status: selection summary · cursor coordinates · task activity           │
└──────────────────────────────────────────────────────────────────────────┘
```

- Three columns: the sidebar, the map with the docked profile below it, and the inspector. Every panel except the map can be collapsed, and the layout is remembered.
- The on-map overlay is reduced to a zoom +/− pair, a compass button (click resets to north-up), a scale bar and an attribution line. Pan arrows and the "detail" slider are dropped: panning is by drag or keyboard, and map detail is a setting (§10).
- The status bar always shows the cursor position in the chosen coordinate format, plus a progress indicator for background tasks (import, routing graph build, tile download).
- Notifications appear as non-blocking toasts with a history popover, not modal alerts.

**Accept:**

- Collapsing and re-opening a panel keeps the map's centre and zoom.
- Panel layout survives a restart.
- The status bar summary for a selected track shows distance, moving time, elapsed time, ascent and descent.

- **System file dialogs** (user feedback, 2026-12-15). Wherever the user picks a file or folder, MapCraft opens the operating system's own open/save panel (on macOS the standard Finder panel, with its sidebar, recent places and search), filtered to the relevant types:
  - Import (GPX and FIT, see `formats/fit.md`; later KML, TCX, CSV) and Export (save panel with a proposed file name: a list's name; for a selection, the item's name or "First item and N more"; for the whole library, "MapCraft library" and the date; never a generic word);
  - Import from the reference app: a folder panel starting at its default library folder; a `.bclibrary` package is accepted as a library;
  - opening a map (`.gmap` bundle or `.img` file), choosing a device folder, the library location, backups and restore, routing extracts (`.osm.pbf`) and DEM folders.

  Typing or pasting a path and dropping a file on the window stay available as alternatives. On Linux the panel goes through the desktop portal, with the path field as fallback when no portal is available. Cancelling the panel changes nothing.

---

## §2 Sidebar and library

**Reference** (`main-window.png`, `main-window-track-menu.png`, `menu-file.png`, `prefs-advanced.png`):

- **Tree:**
  - One root collection holds user lists, list folders and smart lists, which are drawn with a gear badge.
  - Built-in lists include *recently downloaded from a device* and *recently imported*.
  - An *unlisted data* list holds items that belong to no list.
  - Connected devices appear in their own section above.
- **Items pane:**
  - Lists the items of the selected list with an icon per type. Sorts by type, name, newest or oldest. A data filter can be shown or hidden.
  - An item can be deleted from one list or from the whole library. Deleting from the library cannot be undone.
- **Library file:** a library location can be chosen, created fresh or reset to the default. Backup and restore exist, and a corrupt library falls back to its backup copy.

**MapCraft:**

- **Tree:** `Library` (all items) → user folders → lists. Built-in smart lists sit at the top: *Recently imported*, *From device*, *Unlisted*, *Trash*. A *Devices* section shows mounted GPS units (§9). An *Avoid areas* section lists routing avoidances (§7).
- **Smart lists:** rules edited in a filter bar above the items pane, not a modal dialog. The rules are:
  - item type;
  - date range (including "last 7 / 30 days");
  - inside the visible map area or a drawn area;
  - activity;
  - distance or ascent range;
  - name or comment contains;
  - symbol.

  "Save as smart list" turns the current filter into a sidebar entry.
- **Delete:**
  - Removing from a list leaves the item in the library.
  - Deleting from the library moves it to *Trash*, where it can be recovered and stays until the user empties the Trash.
  - **Empty Trash** (Edit ▸ *Empty Trash…*, ⇧⌘⌫, right-click on *Trash*, or the button above the Trash's items). A confirmation says how many items go, that this can't be undone, and that the undo history is cleared; Cancel has the focus. Emptying an already empty Trash only says so.
  - Both can be undone with ⌘Z.
- **Folders hold lists; lists hold items** (user feedback, 2026-12-15: it was unclear how to put things in a folder). An item can be in several lists; a list is in at most one folder. The UI makes this visible:
  - Selecting a folder shows, in the items pane, a short line "Folders hold lists. Drag a list here, or create one" with a *New List in this folder* button, instead of an empty pane.
  - **Items → list:** drag onto a list in the tree; or *Add to List ▸* in the item's context menu and the Edit menu (submenu of all lists plus *New List…*); or ⌘L, which opens a searchable list picker. Several selected items move together.
  - **Items → folder:** dropping items on a folder creates a new list inside it holding them, with its name field focused for typing. One undoable step.
  - **Lists and folders → folder:** drag a list or folder onto a folder, or onto *Library* to take it out of any folder; or *Move to Folder ▸* in its context menu. Folders nest; a folder cannot move into itself or its descendants.
  - **New List** and **New Folder** are created inside the selected folder, if one is selected.
  - **Drop feedback:** while dragging, valid targets highlight and a label says what will happen ("Add 3 items to Weekend walks", "Move list into Alps"). Invalid targets show no highlight.
  - Every action has a keyboard path (context menu key / ⇧F10, the palette), and its result is announced to assistive technology.
  - **Rename and delete lists and folders** (user feedback, 2026-12-15: there was no way to delete a list). Their context menu has *Rename*, *Delete List* / *Delete Folder*; ⌫ on a selected list or folder in the tree does the same, and ↩ renames. Deleting a list never deletes items: they stay in the library and in their other lists (an item left in no list shows in *Unlisted*). Deleting a folder deletes its lists and subfolders after a confirmation that names how many lists it holds; items stay. Both are one undoable step and say so ("List deleted. ⌘Z to undo").
  - **Drag feel** (user feedback, 2026-12-15). Dragging items shows a small card under the pointer: the first item's icon and name, a count badge when there are several ("+2"), and a soft shadow, slightly lifted. Valid targets highlight as the card passes over them. On drop the card shrinks into the target row (about 150 ms, ease-out) and the row's item count pulses once; a rejected drop slides the card back to where it came from. With the system's *Reduce motion* setting on, there is no movement: only the highlight and the count change.
- **Drag and drop:**
  - Dragging items onto a list adds them. ⌥-drag copies.
  - Dropping a GPX/KML/FIT/TCX file on a list imports into that list.
- **Importing something already in the library** (user decision, 2026-12-15: ask, never skip silently). Applies to every import: GPX and later formats, files dropped on a list, device receive, and the reference-app library (§13).
  - Before anything is written, MapCraft checks which incoming items were imported before (same source file content and item, or for the reference app the same source record). If none, the import just runs.
  - If some were, a sheet shows "*N* of *M* items are already in your library", listing each with its type, when it was imported and whether it changed since: *edited in MapCraft*, *changed in the source*, or *unchanged*.
  - The choices, for all of them at once, with per-item overrides in the list:
    - **Skip** — import only the new items;
    - **Import as copies** — bring them in again beside the existing ones, named "Name (2)";
    - **Replace** — update the existing items from the source, keeping their identity and list memberships; items edited in MapCraft are flagged so the user sees what would be overwritten;
    - **Cancel** — import nothing.
  - No choice is preselected for Replace; the default button is Skip only when every duplicate is *unchanged*. The whole import is one undoable step, and the report says what happened to each group ("3 new, 2 skipped, 1 replaced").
  - Headless (CLI, automation): `--on-duplicate skip|copy|replace`. Without it, an import that meets duplicates writes nothing and lists them, so scripts never decide silently either.
- **Items pane:**
  - Columns: name, type icon, date, distance, ascent.
  - Sortable by clicking the header.
  - Type-to-select.
  - Multi-select with ⇧/⌘.
- **Export:** a list exports as one GPX file named after the list. The selection or the whole library exports as GPX, KML or CSV.
- **Print and map pictures:** save the current view, or a selection's extent, as PNG or PDF, with a scale bar, attribution and optional legend. A printed report for a route or track adds the profile and statistics.
- **Storage:**
  - The library is a single SQLite file in a user-chosen folder.
  - Backup writes a timestamped copy. Restore is offered when the file fails to open.
  - Automatic rolling backups: the last 5.

**Accept:**

- `library.delete` followed by `edit.undo` restores the item, its list memberships and its position in each list.
- A smart list's membership updates when an item's date or name changes.
- An unreadable library opens the newest good backup and says so in a notification.

---

## §3 Map view, tools and layers

**Reference** (`main-window.png`, `menu-tools.png`, `menu-maps.png`, `prefs-display.png`, `prefs-controls.png`):

- **Tool modes:** hand (pan), zoom, select, waypoint, route, track and measure, each with a modifier+letter shortcut. Holding a key, Space by default, gives a temporary hand tool.
- **Scrolling** zooms by default; with a modifier it pans. Inversion is optional. Moving data by dragging can be set to require a modifier.
- **Maps:** exactly one installed map product is shown at a time, chosen from a menu, with an info sheet listing installed maps.
- **Display options:** label density, icon size, route and track line width, a tooltip delay with optional extra info, coordinate grid lines (many national grids), map coverage outlines, and hiding chosen map feature types.
- **3D:** a 3D terrain view with exaggeration and quality settings.

**MapCraft:**

- **Tools**, with single-letter shortcuts that don't fire while typing in a text field:

  | Key | Tool |
  |---|---|
  | H | Pan |
  | Z | Zoom box |
  | V | Select |
  | W | Waypoint |
  | R | Route |
  | T | Track (draw) |
  | M | Measure |

  - Space-hold gives a temporary pan.
  - Esc returns to Select.
  - The active tool shows in the toolbar and in the cursor.
- **Navigation:**
  - Trackpad pinch zooms and two-finger drag pans, the macOS-native behaviour.
  - With a mouse, the wheel zooms by default; that and inversion are settings.
  - Arrow keys pan and +/− zoom.
  - Double-click zooms in; ⌥-double-click zooms out.
- **BirdsEye imagery** (user request, 2026-12-15; `formats/jnx.md`): the user's `.jnx` files are listed in Maps and outlined on the map. Their imagery can be shown as an opt-in layer after a licence note. MapCraft only reads these files: it never changes, exports or sends them to a device.
- **Map credits stay small** (user request, 2026-12-15). The credit of the base map and overlays sits in the map's bottom-right corner as a single line ending in "…" when it is longer. Resting the pointer on it shows the whole text; a click, or Enter/Space when focused, keeps it open until clicked again. Assistive technology always gets the full text. Credits are decoded in the map's own code page, so "©" shows correctly.
- **Maps** (the toolbar button and its popover, named *Maps* at the user's request on 2026-12-15; the command id stays `map.layers`) replace the single map picker. The Maps popover has:
  - **Base map** (exactly one): the user's installed `.gmap` maps, an OSM-rendered vector map from a PBF extract, or an online/offline tile source.
  - **Several `.gmap` maps at once**: the user can stack them (e.g. a topo map over a regional map), with an order and an opacity for each.
  - **Online tile sources** as base maps, configurable (e.g. OpenTopoMap, national mapping agencies' open WMTS), with a disk cache for offline use.
  - **Overlays** (any number): hillshade (from the DEM, or from the heights stored in a `.gmap` map when no DEM is installed); *steep sections* (route and track stretches above a chosen grade, marked on the line);, contour lines (from the DEM), coordinate grid (WGS84, UTM, MGRS, national grids as they are added), map coverage outlines, user data, avoid-areas.
  - **Data layers:** show or hide waypoints, routes, tracks and labels.
  - A *Maps…* sheet lists each installed map with its coverage, licence/attribution, source path and version.
  - **Installed maps are found automatically** (user request, 2026-12-15). The *Base map* menu in Maps lists every `.gmap` map found in the map folders, by product name, without the user choosing files:
    - **Map folders:** the reference app's default map folder (macOS `~/Library/Application Support/Garmin/Maps`; Windows `%APPDATA%\Garmin\Maps`), MapCraft's own `Maps/` folder beside the library, and any folders the user adds in Settings ▸ Maps (§10). Maps inside application bundles (the reference app's own basemap) are never listed.
    - **Read in place, read-only:** discovery opens only each bundle's product description (as `mapcraft-cli map list` does), in the background at launch and when the menu opens, so a slow disk never blocks the UI. Tiles are read only after the user picks the map.
    - **In the menu:** each entry shows the map name and its coverage region; maps that do not cover the current view are listed but marked "not here", with *Go to map* to jump to it. Maps that cannot be opened (NT format, locked, damaged) are listed greyed out with the reason, never hidden silently.
    - **Changes are picked up:** a map added to or removed from a map folder appears or disappears the next time the menu opens; the currently shown map keeps working if its folder is unplugged until the user picks another.
    - *Open map…* (system file panel, §1) stays in the menu for maps elsewhere; a map opened that way can be remembered by adding its folder to the map folders.
- **Moving data:** dragging a waypoint or route point needs it to be selected first, which avoids accidental moves. An optional setting adds a modifier key on top.
- **Measure tool:** click to add segments. A live readout shows distance, bearing and, with DEM data, ascent and descent. Esc clears.
- **Hover tooltips:** after a delay (a setting), hovering shows the item name, type and, for tracks and routes, distance and ascent.
- **Hiding map features:** a per-base-map list of feature classes that can be hidden (e.g. buildings, minor roads, POI categories).
- **3D:** not shown in the UI until it works (see CLAUDE.md: no placeholders). It is tracked in ROADMAP M6.

**Accept:**

- Each tool shortcut changes the engine's active tool.
- Space-hold returns to the previous tool on release.
- Switching base map keeps centre and zoom.
- With maps installed in the reference app's map folder, the *Base map* menu lists them on first launch with no setup; a bundle inside an application package is never listed.
- The attribution for every visible layer is on screen.
- A map with no coverage at the current view shows an explanation, not a blank map.

---

## §4 Inspector and symbols

**Reference** (`symbol-picker.png`, `main-window-track-menu.png`):

- "Get Info" opens a modal window per item. For a waypoint, the tabs are general (name, comment, symbol, creation and modification time, show on map), advanced, contact info and references.
- Symbols are picked from a large grid of colour icons.
- Custom symbols can be managed.
- Waypoints can be turned into geotagged photos and back.

**MapCraft:**

- **Inspector:** a right side panel showing the current selection, editable in place. Changes are undoable.
  - **Waypoint:** name, symbol, coordinates (in the chosen format, editable), elevation (with a "from DEM" button), comment/notes, links, times, lists it belongs to.
  - **Route:** name, activity, the via-point table (name, distance, cumulative distance, ascent, estimated time), recalculate, avoid-areas used.
  - **Track:** name, colour (from a fixed palette that meets contrast on our base maps), activity, statistics, a points table with editable rows, segments.
  - **Multi-select:** shared fields only, such as symbol, colour and lists.
- **Track statistics:** distance, elapsed, moving time, average and moving speed, max speed, ascent, descent, min/max/average elevation. Speed figures are shown only when timestamps exist.
- **Symbols:**
  - Our own icon set, drawn as monochrome glyphs on a coloured disc so they read on any map.
  - Categories cover hiking needs: summit, pass, hut/refuge, bivouac, shelter, spring/water, viewpoint, parking, bus stop, camp, danger, bridge, ford, junction, start, end, photo, food, toilet, info, plus generic pins.
  - A searchable picker filters as you type.
  - Custom symbols are imported from PNG/SVG files and live in the library.

**Accept:**

- Editing a coordinate in the inspector moves the waypoint on the map.
- Undo puts it back.
- Multi-select colour change applies to every selected track in a single undo step.

---

## §5 Elevation profile

**Reference** (`main-window-track-menu.png`): "Show Graph" opens a separate graph window for a track or route. Tracks can also be replayed, animating along the timeline.

**MapCraft:**

- **Docked panel:** the profile is a panel under the map, showing the selected track or route. Its x-axis switches between distance and time.
- **Linked to the map:**
  - Hovering the profile moves a marker along the line on the map.
  - Hovering the line on the map moves the profile cursor.
  - Dragging across the profile selects a range. The map highlights it, and the status bar shows that range's distance, ascent, descent, time and average grade.
- **Clean elevations:** bridges and tunnels are levelled, so a DEM sampled under a bridge doesn't show a false dip.
- **Grade shading:** optional colour bands by slope, with the bands also labelled so colour isn't the only signal.
- **Range actions:** split here, trim to range, and "new track from range".
- **Split on the map** (user feedback, 2026-12-15). *Split track* is chosen on the map, not by typing a point number:
  - Choosing *Split track* (toolbar, inspector, context menu or palette) enters a split mode on the selected track or route. The pointer snaps to the nearest point of the line; a marker and the profile cursor follow it, and a label shows the distance from the start and the two parts' lengths.
  - Clicking splits there. Esc leaves the mode. The split is one undoable step, and the two new items are selected.
  - Right-clicking a line on the map offers *Split here* directly. The profile's *Split here* does the same at the profile cursor.
  - Keyboard: in split mode, ←/→ move the marker point by point (⇧ for 10), ↩ splits. The point-number field stays in the inspector as the accessible fallback, labelled with the distance at that point.
- **Replay:** a play button animates a marker along a timed track at 1× to 100×.

**Accept:**

- A range selection's ascent plus the ascent outside it equals the track's total ascent, within rounding.
- Split at a profile point produces two tracks whose distances add up to the original.
- Splitting by clicking on the map splits at the line point nearest the click. The two parts' distances add up to the original and the split point is shared by both.

---

## §6 Route planning

**Reference** (`route-assistant.png`, `menu-edit.png`, `main-window-track-menu.png`, `prefs-advanced.png`):

- **Route assistant:** pick a map and an activity, then drop or search a start and a destination (from waypoints or search results), then *Go*. It has a "do not show again" checkbox.
- **Route tool:** clicking adds route points. Points can be inserted into a route, and a section can be inserted.
- **Editing routes:** routes can be joined, split at a point, recalculated, reversed and stripped of shaping points.
- **Track to route:** "Create route from track" makes a route with a configurable number of via points (default 50).

**MapCraft:**

- **Inline planning, the main way:** with the Route tool (R), each click adds a via point.
  - The router computes the leg from the previous point at once and draws it snapped to trails.
  - Dragging any point on the line inserts a shaping point and re-routes only the two legs around it.
  - ⌥-click adds a straight-line leg for off-trail travel.
  - Backspace removes the last point.
  - Enter or a double-click finishes.
  - A live readout in the status bar shows distance, ascent, descent and estimated time.
- **Estimated time:** Tobler's hiking function on the DEM profile, scaled by the activity profile's pace factor. The readout shows how the estimate was made, e.g. "est. 5 h 20 min (Tobler, pace 1.0)".
- **Plan route…:** a sheet for start and destination (⌘⇧R).
  - Fields accept library waypoints, search results or typed coordinates.
  - An activity picker and an optional "return to start" checkbox, which makes a loop.
  - No "don't show again" checkbox: the sheet only appears when asked for.
- **Route commands:**
  - recalculate (with another activity);
  - reverse;
  - join;
  - split at point;
  - remove shaping points;
  - *convert track to route* with an adjustable via-point count and a preview;
  - *convert route to track*, which gives a planned GPS-style track for devices that only follow tracks.
- **Find along route:** search for POIs (water, huts, parking) within a corridor around the route, and add them as waypoints or via points.
- **Validation:**
  - Consecutive duplicate via points are refused, with a message.
  - When a leg can't be routed, the user can choose *keep this leg straight*. The leg is then drawn as an explicit straight section and labelled as such.
  - Unroutable legs are shown dashed in red with the reason, e.g. "no path within 200 m of this point" or "blocked by avoid area". They are never silently replaced by straight lines.

**Accept:**

- Moving one shaping point re-routes only the two adjacent legs.
- A route between two points on a closed path avoids that path.
- A loop route's start and end coincide.
- Leg failure is reported, not hidden.

- **Convert a route to a track** (user request, 2026-12-15; `item.route_to_track`). It's in the inspector of a selected route, the item's right-click menu and the command palette.
  - The track follows the route's calculated line. If the route was never calculated, it joins the stops with straight lines, and the message says so.
  - The route stays. The track takes the route's name, notes, colour and activity, and joins the same lists.
  - When elevation data is loaded, the track's points get heights.
  - The new track is selected. Undo removes it in one step.

---

## §7 Routing profiles (activities)

**Reference** (`prefs-routing.png`, `route-assistant.png`):

- Routing preferences are kept per *activity profile*. The profiles can be managed, and importing routes can create matching profiles.
- **Settings in each profile:**
  - calculation mode (fastest, shortest, curvy);
  - elevation mode (standard, or minimise ascent);
  - road-type avoidances;
  - feature avoidances (tolls, carpool, U-turns, ferries, seasonal closures, cable cars, climbing paths, roundabouts, narrow trails);
  - avoidance areas drawn on the map.

**MapCraft:**

- **Built-in profiles**, all editable and duplicable: *Hiking*, *Mountain hiking*, *Alpine*, *Walking*, *Trail running*, *Cycling (touring)*.
- **Settings per profile:**
  - **Optimise:** time (Tobler with pace) or distance.
  - **Elevation:** standard / minimise ascent.
  - **Max trail difficulty:** an SAC scale grade from T1 to T6. Ways above the grade are excluded.
  - **Avoid** (checkboxes):
    - via ferrata/climbing;
    - glaciers;
    - cable cars and lifts as transport;
    - ferries;
    - faint or invisible trails (`trail_visibility`);
    - roads with motor traffic, as a weight from "don't care" to "strongly avoid";
    - private or no-access ways;
    - seasonally closed ways.
  - **Pace factor:** for time estimates.
- **Avoid areas:** polygons drawn on the map and listed in the sidebar, each enabled or disabled per profile. They are exported with the library.
- **Where the routing graph comes from** (user decision, 2026-12-15: no downloads; the maps the user already has are the source):
  - **From the installed `.gmap` map (default).** When the user plans a route and the base map is a routable `.gmap`, MapCraft builds the graph from that map's own paths and roads for the area around the via points, in the background, and caches it per map and area. No setup and no network. Quality notes are shown with the route: trail grades come from the map when it has them (some maps put "T3" in trail names), one-way and access rules are not known yet (task 035 part B).
  - **From an OSM PBF extract the user already has** (optional, *Use OSM extract…*), for full OSM detail: SAC grades, access, surfaces, cycle routes. MapCraft never downloads extracts itself.
  - With neither, the planner says which maps are routable and offers Direct mode.
  - The *Maps…* sheet shows, per map, whether it is routable.
- **Direct** is a built-in mode, not a profile: straight segments between the via points, with no graph. It works anywhere, offline, including off-trail sections and areas with no routing graph. Distance is geodesic; ascent and time come from the DEM, as for any route.
- **Cycling profiles** (*Cycling (touring)*, later *Mountain bike*) route on the OSM network with bicycle rules: legal access for bicycles, one-way rules for bicycles, a preference for cycle infrastructure (cycleways, cycle lanes, signed cycle routes), surface and smoothness, and avoidance of steps and paths where cycling is not allowed. Time comes from a cycling speed model with climbing, not from Tobler. Task 032.
- **Activities from the reference app** (§13). Every imported route keeps the activity it had and the line the reference app calculated, unchanged. What happens when the user edits or recalculates such a route:

  | Imported activity | Recalculation in MapCraft |
  |---|---|
  | hiking, walking, mountaineering | with the matching walking profile (*Hiking*, *Walking*, *Alpine*) |
  | direct | Direct mode |
  | bicycle, touring bicycle, mountain bike | with the matching cycling profile, once it exists (task 032); until then as below |
  | driving, motorcycling, lorry, motorhome, quad bike, off-road motorcycle, off-road vehicle | as below: MapCraft has no motor routing (§0) |

  **"As below":** MapCraft never recalculates such a route silently. Editing a via point opens a choice: keep the imported line and join the moved point with straight segments, switch the route to Direct, or recalculate with a profile the user picks. The inspector says plainly that MapCraft cannot route for that activity. Each choice is one undoable step.

**Accept:**

- Lowering the max SAC grade never shortens a route; it can only lengthen it or make it unroutable.
- Enabling an avoid area that a route crosses changes the route so it no longer enters the area, or reports that it can't.
- A Direct route between two points is a single geodesic segment, whatever the graph says.
- With only a routable `.gmap` installed and no extract, planning between two points on its paths works with no network access and no file chosen.
- Importing a route never changes its line. A route with an activity MapCraft cannot route keeps its line until the user picks one of the offered choices.
- With a cycling profile, a route never uses a way where bicycles are not allowed. Lowering the profile's tolerance for unpaved surfaces never makes a route use more of them.

---

## §8 Search

**Reference** (`prefs-find.png`, `main-window.png`): a toolbar search field and a find window. They search:

- points of interest by category;
- addresses and intersections;
- named trails;
- the user's own data;
- "near selected data".

Results are limited to a radius from the screen centre (default 500 miles), can be filtered, and can be dropped into the route assistant.

**MapCraft:**

- **One search field (⌘F)** with sectioned results:
  - **Your library:** names, comments, notes.
  - **Places and POIs:** from the active base map and OSM data. These are offline: peaks, huts, springs, towns, passes, named trails.
  - **Coordinates:** typed in any supported format jump straight to that position.
- **Scope:** a selector for the visible area, near the selection, or within a radius. The radius uses the user's units.
- **Results:** shown as a list and as pins on the map. Each result can be saved as a waypoint, used as a route start/end, or used as the "near" anchor for another search.

**Accept:**

- Coordinates in every supported format parse to the same position.
- A library search finds an item by a word in its comment.
- Search works with networking disabled.

---

## §9 Devices and transfer

**Reference** (`prefs-transfer.png`, `menu-file.png`, `main-window.png`):

- **Sidebar and toolbar:** devices are listed in the sidebar. The toolbar sends data to, and receives it from, a device. Eject is ⌘E.
- **Per-device transfer options:**
  - strip shaping points from routes, optionally also sending the original;
  - match routes to the device's map;
  - simplify tracks to at most N points (default 500).
- **After transfer:** a "recently downloaded" list collects what came from a device.

**MapCraft:**

- **Detection:** a GPS mounted as USB storage (it has a `Garmin/` or `GPX/` folder layout) appears under *Devices*. Its GPX files show as read-only lists. Import copies them into the library, into *From device*.
- **Send to device:** drag items onto the device, or use ⌘⇧E.
  - Options are per device and are shown in the send sheet with a preview: points before and after simplification, and the route as a track if the device needs it.
  - Writing goes to the device's GPX folder in one new file per send, named with the date and the first item's name. Existing files are never overwritten.
- **Eject:** ⌘E, with a warning if a write is still running.
- **MTP devices** (user request, 2026-12-15; task 037). Newer units (recent handhelds, watches, bike computers) appear over MTP rather than as a disk, and macOS has no built-in MTP support. MapCraft speaks MTP itself through a pure-Rust library (`mtp-rs`, MIT/Apache-2.0).
  - An MTP unit shows under *Devices* like a disk-mode unit, with one entry per storage (internal memory, SD card) and its free space. Receive and send work the same way.
  - Writes go to a temporary name first and are renamed when complete, so pulling the cable never leaves a half file on the unit. Long transfers show progress and can be cancelled; cancelling removes the partial file.
  - If another app holds the device (for example a photo importer or another MTP tool), MapCraft says so and how to close it. It never closes other apps itself.
- **A unit is never put at risk** (user requirement, 2026-12-15).
  - MapCraft reads the unit's own description (`Garmin/GarminDevice.xml`) and writes only to the folders and file types it declares as accepted.
  - It never changes or removes files it did not write, nor the unit's own system and base-map files.
  - Every write is shown first (path, size, free space after) and happens only after the user confirms.
  - No macOS side files (`._*`) are left on the unit.
- **Send a map to a device** (user request, 2026-12-15; task 038). The map used to plan a trip can go on the unit too.
  - Map ▸ *Send Map to Device…*, or *Send map for this route* in the send sheet. Area choices:
    - the tiles around the selected routes and tracks, with a margin (default 5 km);
    - a box dragged on the map;
    - the whole map.
  - The sheet shows the chosen area on the map, its size against the free space on the chosen storage, and the map's own licence text.
  - MapCraft writes one map file on the unit (`Garmin/<map name> (MapCraft).img`). The map data is copied unchanged from the installed map, never re-drawn. The unit lists the map under its own name.
  - Older units read only one file, `gmapsupp.img`. That name is an option in the sheet. If the file exists, MapCraft says which map is in it and asks before replacing it. Other map files on the unit are never touched.
  - Locked maps are refused with a plain reason; MapCraft never tries to unlock a map.
  - The feature stays labelled *preview* until the user has chosen to confirm it on their own unit. Development and tests never write to a real unit.
- **Course files:** sending a route or track as a FIT course is planned for devices that prefer courses to GPX.
- **No proprietary device protocols** beyond MTP and USB mass storage.
- **Testing:** any folder can be designated a stand-in device (`--device-folder DIR`), so transfer is testable without hardware.

**Accept:**

- A send to a temp folder set up like a device writes valid GPX 1.1 that re-imports to the same items.
- Simplifying to N points never yields more than N points, and keeps the start and end points.

---

## §10 Settings

**Reference** (`prefs-*.png`): seven tabs.

- **General:** units, heading true/magnetic, position format, datum, factory reset.
- **Display:** tooltips, 3D, icon size, labels, line widths, hide features.
- **Routing:** per activity.
- **Transfer:** per device.
- **Find:** radius, third-party search.
- **Controls:** scroll behaviour, hand-tool key, a modifier needed to drag data.
- **Advanced:** disk cache size, library location, the via-point count used when converting a track to a route.

**MapCraft:** a single settings window (⌘,), with sections in a sidebar:

| Section | Contents |
|---|---|
| General | Units (metric / imperial / nautical, with per-quantity overrides); coordinate format (decimal degrees, deg-min, deg-min-sec, UTM, MGRS, plus national grids as added); datum (display only; data is stored in WGS84); heading (true/magnetic) |
| Map & display | Icon size; label density; route/track line width; tooltip delay; hidden feature classes per base map |
| Routing | Profiles (§7) |
| Devices | Per-device transfer defaults (§9) |
| Controls | Scroll behaviour; invert; temporary-pan key; "drag needs modifier" |
| Storage | Library location (choose / new / default); backups; tile and graph cache size with a "clear" button; map folders to scan (default includes the reference app's map folder if present) |

- Every setting takes effect immediately; there is no Apply button.
- "Reset section to defaults" sits at the bottom of each section.
- Developer-facing hardware warnings are not shown.

**Accept:**

- Changing units updates the status bar, inspector, profile axes and measure readout without a restart.
- Every setting can be set from `mapcraft-cli settings set <key> <value>`.

---

## §11 Menus and keyboard

**Reference** (`menu-file.png`, `menu-edit.png`, `menu-tools.png`, `menu-maps.png`): menus for file, edit, view, maps, tools and trip planner. Notable shortcuts include:

| Shortcut | Command |
|---|---|
| ⇧⌘N | New list |
| ⌥⌘N | New smart list |
| ⌘O | Import |
| ⌘S | Export collection |
| ⇧⌘S | Export selection |
| ⌘E | Eject |
| ⌘L | New waypoint at coordinates |
| ⌘J | Join tracks |
| ⌘I | Get info |
| ⇧⌘D | Duplicate |
| ⌘⌫ | Delete from library |
| ⌃H/Z/S/W/R/T/M | Tools |

**MapCraft:**

- The full menu bar is in [menus.md](menus.md).
- **Kept shortcuts:** the ones above where they match macOS conventions. The exception is tools, which use single letters (§3).
- **Command palette (⌘K):** fuzzy search over every engine command, showing its shortcut, so every action can be reached by keyboard.
- **Focus order:** Tab and ⇧Tab move between regions: sidebar tree → items → map → profile → inspector.

**Accept:**

- Every menu item maps to one engine command id.
- The palette lists every command.
- No shortcut is bound twice.

---

## §12 Accessibility (new in MapCraft)

- **Keyboard:** every control works without a mouse. Map items can be stepped through with Tab while the map has focus, and the selected item is announced.
- **Screen readers:**
  - Controls expose a role, a name starting with the visible label, and their state.
  - The map exposes a summary: the centre coordinates, the zoom and the selected item.
  - Changes away from focus are announced through a live region: import finished, route failed, device connected.
- **Contrast:** text is 4.5:1 and controls 3:1. Track colours are distinguished by more than hue: there is a dash-pattern option.
- **Appearance:** dark and light modes follow the system. The map can be dimmed in dark mode.

---

## §13 Import from the reference app (new in MapCraft)

People leaving the reference app must be able to bring their whole library over without exporting list by list. The reference app had a similar migration for its own predecessors: it reports "data found" on launch.

**Where the data is** (macOS), under `~/Library/Application Support/Garmin/`:

- `BaseCamp/Database/<version>/`:
  - `AllData.gdb`: waypoints, routes and track headers;
  - `FolderData.gfi`: the list and folder tree;
  - `TrackSegments/*`: track points;
  - `Adventures/*.adb`, `GeocacheLogs/`, `Thumbnails/`;
  - `.bak` copies of the first two files.
- `BaseCamp/GeotaggedPhotos/`, `BaseCamp/JnxFiles/`.
- `Custom Waypoint Symbols/`.
- The reference app's own backup files, chosen by the user. These are accepted as an import source too, so a library can be brought over from a backup taken on another Mac.
- `Maps/*.gmap`: offered as base maps (§3), not imported.

The file formats are in [formats/legacy-library.md](formats/legacy-library.md).

**Entry points:**

1. **First launch:** if that folder exists, a dismissible banner says "A library from Garmin BaseCamp was found: N lists, N waypoints, N tracks, N routes. Import…". It appears once, and can be re-offered from File ▸ Import.
2. **File ▸ Import ▸ From Garmin BaseCamp library…:** a sheet with the detected path, a *Choose…* button and the counts. It has two options: *Keep list structure* (on) and *Import geotagged photos* (on).
3. **CLI:** `mapcraft-cli import-legacy [--path DIR] [--dry-run] [--json]`.

**What comes over:**

| Source | Becomes |
|---|---|
| Folder/list tree | Folders and lists under a new folder "Imported from BaseCamp (date)" |
| Smart lists | Plain lists of their current members. The rule is noted in the list's description, because the rule language differs |
| Unlisted data | The list "Unlisted (imported)" |
| Waypoints | Waypoints, keeping name, comment, position, elevation, times and links. The symbol is mapped through `legacy_symbols` (reference symbol name → our symbol). Unknown symbols become a generic pin, and the original name is kept in a metadata field so it survives export |
| Routes | Routes. Every route point comes in as a via point (decided with the user; shaping points made in MapCraft are unaffected). The activity name is matched to a MapCraft profile, or the default |
| Tracks | Tracks, with all segments and points from `TrackSegments/`, plus colour (nearest palette colour) and times |
| Geotagged photos | Photo waypoints linked to copies of the images |
| Custom symbols | Custom symbols |

**Reported, not imported:**

- adventures;
- geocache logs;
- raster imagery (`.jnx`);
- device-specific trip data.

The report names each one and says why.

**Safety:**

- **Read-only source:** the source files are copied to a temp folder before parsing, because the reference app may be running. The source folder is never modified.
- **One step:** the whole import is a single undoable step.
- **Re-running:** a second run finds items already imported, matched by the source record's identity, and asks what to do with them (§2, "Importing something already in the library"): skip, import as copies or replace. It never skips silently. The report says "N new, N skipped, N copied, N replaced".
- **Partial failure:**
  - Unparseable records are listed by name where readable, with the advice to export those items from the reference app as GPX.
  - The rest of the import continues.
  - The result is never reported as complete when it isn't.
- **Corrupt main file:** if the main file is corrupt, the importer offers the `.bak` copy instead.

**Accept:**

- A dry run on a real library prints counts per type and the list tree.
- On the user's library, the top-level lists match `main-window.png`: 22 entries under the root. An earlier draft said 26; the screenshot and the importer both show 22.
- An imported track's distance and ascent fall within 1 % / 5 m of the figures the reference app showed. Example from `main-window-track-menu.png`: 13.6 km, 950 m ascent, 967 m descent.
- Importing twice adds nothing the second time.
- The source folder's file hashes are unchanged after import.
- Tests on the user's real library are opt-in, enabled by `MAPCRAFT_LEGACY_LIBRARY=<path>`. CI uses only synthetic fixtures (see the format doc).
