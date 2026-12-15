# MapCraft menus, shortcuts and commands

Every menu item calls a single **engine command**. The command id is what the command palette (⌘K), `mapcraft-cli` and the MCP server use, so anything in a menu can also be done headless. Ids use the form `area.verb_object`.

Where a shortcut matches the reference app's, it does so because both follow macOS conventions. The wording and grouping here are our own.

Legend: ⌘ Command, ⇧ Shift, ⌥ Option, ⌃ Control, ⌫ Delete.

## MapCraft (app menu)

| Item | Shortcut | Command |
|---|---|---|
| About MapCraft | | `app.about` |
| Settings… | ⌘, | `app.settings` |
| Hide / Quit | ⌘H / ⌘Q | system |

## File

User decision (2026-12-15): *New Smart List* and *Command Palette* live in File, not in the toolbar's Find menu. Find keeps only searching (library, places, coordinates).

| Item | Shortcut | Command |
|---|---|---|
| New List | ⇧⌘N | `library.new_list` |
| New Smart List from Filter | ⌥⌘N | `library.new_smart_list` |
| Command Palette | ⌘K | `app.palette` |
| New Folder | | `library.new_folder` |
| Import… (GPX, KML, FIT, TCX, CSV) | ⌘O | `library.import` |
| Import ▸ From Garmin BaseCamp library… | | `library.import_legacy` |
| Export Selection… | ⇧⌘S | `library.export_selection` |
| Export List… | | `library.export_list` |
| Export Library… | ⌥⌘S | `library.export_all` |
| Send to Device… | ⇧⌘E | `device.send` |
| Eject Device | ⌘E | `device.eject` |
| Back Up Library… | | `library.backup` |
| Restore Library… | | `library.restore` |
| Save Map Picture… | | `map.export_picture` |
| Print… | ⌘P | `map.print` |

⌘S is deliberately *not* "export everything". In MapCraft the library saves itself, and ⌘S does nothing, so a habitual ⌘S can't start a surprise export.

## Edit

| Item | Shortcut | Command |
|---|---|---|
| Undo / Redo | ⌘Z / ⇧⌘Z | `edit.undo` / `edit.redo` |
| Cut / Copy / Paste | ⌘X / ⌘C / ⌘V | `edit.cut` / `edit.copy` / `edit.paste` |
| Duplicate | ⌘D | `edit.duplicate` |
| Add to List ▸ / Choose List… | ⌘L | `library.add_to_list` |
| Move to Folder ▸ | | `library.move_to_folder` |
| Rename List or Folder | ↩ (in the tree) | `library.rename_collection` |
| Delete List or Folder | ⌫ (in the tree) | `library.delete_collection` |
| Remove from List | ⌫ | `library.remove_from_list` |
| Move to Trash | ⌘⌫ | `library.delete` |
| Empty Trash… | ⇧⌘⌫ | `library.empty_trash` |
| Select All | ⌘A | `edit.select_all` |
| Find | ⌘F | `search.focus` |
| Find Along Route… | | `search.along_route` |

## Create

| Item | Shortcut | Command |
|---|---|---|
| Waypoint at Coordinates… | ⌘L | `create.waypoint_at` |
| Plan Route… | ⇧⌘R | `route.plan` |
| Route from Track… | | `route.from_track` |
| Track from Route | | `track.from_route` |
| Avoid Area | | `route.new_avoid_area` |

## Item

These items act on the selection. The same actions appear in the context menu.

| Item | Shortcut | Command |
|---|---|---|
| Show Inspector | ⌘I | `view.inspector` |
| Show on Map | ⌘⇧M | `map.show_selection` |
| Rename | ↩ (in lists) | `item.rename` |
| Reverse | | `item.reverse` |
| Join | ⌘J | `item.join` |
| Split at Point | | `item.split` |
| Convert Route to Track | | `item.route_to_track` |
| Trim to Profile Selection | | `track.trim` |
| Simplify… | | `track.simplify` |
| Fill Elevations from Terrain | | `item.fill_elevation` |
| Recalculate Route | | `route.recalculate` |
| Remove Shaping Points | | `route.remove_shaping` |
| Replay Track | | `track.replay` |
| Geotag Photos from Track… | | `photos.geotag` |

## View

| Item | Shortcut | Command |
|---|---|---|
| Sidebar | ⌘⌥S | `view.sidebar` |
| Inspector | ⌘⌥I | `view.inspector` |
| Elevation Profile | ⌘⌥P | `view.profile` |
| Sort Items ▸ Type / Name / Newest / Oldest | | `view.sort` |
| Show Filter Bar | ⌘⌥F | `view.filter_bar` |
| Enter Full Screen | ⌃⌘F | system |

## Map

| Item | Shortcut | Command |
|---|---|---|
| Maps… | ⌘⌥L | `map.layers` |
| Send Map to Device… | — | `device.send_map` |
| Base Map ▸ (installed maps) | | `map.set_base` |
| Hillshade / Contours / Grid / Coverage / Steep Sections | | `map.toggle_overlay` |
| Labels | | `map.toggle_labels` |
| Zoom In / Out | ⌘+ / ⌘− | `map.zoom_in` / `map.zoom_out` |
| Zoom to Selection | ⌘0 | `map.zoom_selection` |
| North Up | ⇧⌘↑ | `map.north_up` |
| Maps… (installed maps info) | | `map.info` |

## Tools

The tool keys are single letters, active when the map or the window has focus and no text field is being edited.

| Item | Key | Command |
|---|---|---|
| Pan | H (hold Space: temporary) | `tool.pan` |
| Zoom Box | Z | `tool.zoom` |
| Select | V | `tool.select` |
| Waypoint | W | `tool.waypoint` |
| Route | R | `tool.route` |
| Track | T | `tool.track` |
| Measure | M | `tool.measure` |
| Routing Profiles… | | `route.profiles` |
| Custom Symbols… | | `symbols.manage` |

## Window / Help

These are standard macOS menus. Help ▸ MapCraft Help opens the bundled docs (`app.help`). Help ▸ Report a Problem opens the issue tracker in the browser (`app.report_issue`).

## Rules

- No shortcut is bound twice. A test enumerates the menu table and checks this.
- Every command id exists in the engine registry and in `mapcraft-cli command list`.
- Items that can't run on the current selection are disabled, never hidden. Their tooltip says why, e.g. "Select two or more tracks to join".
