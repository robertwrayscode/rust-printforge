# RoboForge

A Tinkercad-style 3D designer written in Rust, built for multi-colour printing on the
**Bambu Lab H2C**. It runs on Windows and macOS (and Linux). Design with simple shapes and
holes, colour them or paint them face by face, check the model for print problems, and
export a Bambu Studio project that opens with its colours and filaments already set.

![screenshot](docs/screenshot.png)

## Download

The version number is in the title bar, the status bar, and the download names; see CHANGELOG.md for what changed.

Get the latest version from **Releases** (<https://github.com/robertwrayscode/rust-printforge/releases>).
Every push to `main` that passes its tests is published there as a new version. From 1.25.0
on, RoboForge updates itself: it checks Releases when it starts and offers **Update now**
(Help → Check for updates… to look any time).

New to it? **Help → Feature guide** walks through every feature, with short videos for the
trickier ones.

| Platform | File | Notes |
|---|---|---|
| Windows 10/11 (x64) | `RoboForge-<version>-windows-x64.zip` | Unzip and run `RoboForge.exe`. SmartScreen may warn because the app isn't signed: click **More info → Run anyway**. |
| macOS 11+ (Apple Silicon and Intel) | `RoboForge-<version>-macos-universal.zip` | Unzip and drag `RoboForge.app` to Applications. It's ad-hoc signed, so the first time you open it, **right-click → Open**. If macOS still refuses, run `xattr -dr com.apple.quarantine /Applications/RoboForge.app` once in Terminal. |

To build it yourself, install Rust (1.96 or newer) from <https://rustup.rs> and run:

```
cargo run --release
```

## What it does

### Modeling (like Tinkercad)
- **Shape library:** box, rounded box, cylinder (optional bevel), sphere, half sphere,
  cone (with a top-size setting for a truncated cone), pyramid (any number of sides), roof,
  round roof, wedge, torus, tube (wall thickness), paraboloid, polygon, star, heart, and
  **3D text** (two built-in fonts, multi-line, letter spacing).
- **Solid / Hole:** any shape can be a hole. **Group** combines the selected shapes, and
  holes cut away what they overlap. Booleans use a robust Manifold-style engine, so the
  results stay watertight. Groups can be ungrouped, nested, scaled, and rotated.
- **Multi-colour groups:** a group keeps each part's colour by default. Turn off
  *Keep each part's colour* to give the whole group one colour, as Tinkercad does.
- **Snapping:** dragged parts ride up onto other parts and snap edge-to-edge or centre-to-centre with them (pink guide lines); **Snap faces** joins two parts face to face; drag shapes from the panel onto the plate or onto another part. Hold Shift to move freely.
- **Side handles and Push/Pull:** drag a side handle to stretch one side only; the Push/Pull tool extrudes or cuts any flat face by an exact distance.
- **Transforms:** drag objects on the plate with grid snapping. The on-screen gizmo moves,
  rotates (in 15° steps), and scales. Exact size, position, and rotation are in the
  inspector, with *Keep proportions* and quick ±90° rotate buttons.
- Align (min/centre/max on X, Y, Z), mirror, duplicate (or Alt-drag a copy), copy/paste,
  **pattern/array** (straight line or circular), **arrange all on the plate**,
  **drop to bed**, **centre on bed**, and **lay flat on a face**.
- **Measure tool**, dimension labels on the selection, outliner with show/hide and lock,
  undo/redo, and orthographic or perspective view with preset views.
- **Import STL, OBJ (with MTL colours), and 3MF** (including colours from Bambu,
  PrusaSlicer, and Orca 3MFs), plus **Repair** for broken meshes (closes holes, fixes
  flipped faces, removes duplicate faces).
- Projects save as `.pforge` files.

### Parts library
34 ready-made parts in three groups, all resizable (W/D/H or the side handles) with their
own settings in the Inspector:
- **Hardware:** gear, gear rack, bolt, nut, washer, standoff, print-in-place hinge, living hinge,
  snap hook, sliding dovetail, pulley, wheel, spring.
- **Mounting:** bracket, corner brace, wall hook, pegboard hook, pipe clamp, cable clip, cable comb,
  keyhole plate, desk grommet.
- **Home & storage:** box + lid, divided bin, screw-top jar + cap, planter + saucer, funnel, knob,
  drawer handle, phone stand, key tag.

### Pictures and logos
- **Picture to 3D:** lithophanes, raised reliefs and multi-colour photo plates from PNG/JPG.
- **QR code plaques** (Wi-Fi login or any link) with an optional NFC tag pocket.
- **Board cases** for Raspberry Pi 4/5, Arduino Uno, ESP32 or custom boards.
- **Print-in-place moving parts:** flexi snake/chain, spinning rings, gear pairs.
- **Joints for articulated toys:** side-to-side, up & down, dragon (both ways), print-in-place ball joint, and a snap-together ball joint.
- **Round/bevel edges, split into pieces with alignment pins, add threads, text on any surface, version history.**
- **Gridfinity bins & baseplates**, plus a **Fit test** print that tunes lids, caps, nuts and hinges to your printer.
- **AI helper:** describe a design in plain English; your local model (llama.cpp/Ollama/LM Studio) or Claude builds it from RoboForge parts.
- **Filament types & My Filaments:** Bambu's H2C presets per filament (PLA, PETG, ABS, ASA, TPU…), hex colour codes, and a saved spool library.
- **Print preview:** layer slider plus print time, grams per colour and colour-change estimates, and **Save time** suggestions that cut colour changes.
- **Sculpt and Raise/Sink:** push, pull, smooth and drag areas of a surface with a soft brush (with mirroring), or raise and sink exact rectangles, circles and outlines on a face.
- **Ready-to-print parts:** headphone hanger, coaster, drawer dividers, self-watering pot, key rack, 10-inch rack panels, tablet stand, cable tray, GT2 pulley, thumb knob, slide bolt, D6/D20 dice, holiday ornaments (round 3D baubles, 3D stars, slot-together trees, snowflakes, name ornaments), chess set, checkers, gyroscope, name plates, bin labels, Braille labels, and heads & animals.
- **Print helpers:** auto-orient, line up / space out, intersect, hollow out, parts list, starter templates, import from a link, photo silhouettes, and live printer status on your network.
- **My Parts:** save your own designs and reuse them from the Shapes panel, colours and settings included. Sort them into your own categories (e.g. Christmas), and add built-in parts to those categories too.
- **Big print from scans:** import a scan (STL, OBJ, PLY, GLB/glTF), tidy it up, and cut it into numbered pieces that fit the H2C with pin holes, magnet pockets or lip-and-groove joints, spread across plates. Tidy up can also smooth blocky low-poly models. Pieces can be solid or a hollow skin with solid pads for the pins. Each piece gets a map of where it goes pressed into a cut face, and the Assembly map shows them all put back together with the glue order (and saves as a PDF).
- **Colour scans:** keeps a scan's colour (texture or vertex colours), sharpens colour edges and boils it down to the filaments you choose.
- **Big objects:** free sample models to try big prints with, and a shelf for your own big scans (added straight from a downloaded zip, textures and all).
- **Shapes library:** search, section shortcuts, a recently-used row, and sections that show one row until you open them.
- **Quick makers:** name keychains, cookie cutters (draw or trace a picture), and round lithophane lamp shades.
- **Multiple plates:** tabs above the view (+ Plate); move parts between plates; Export to Bambu sends every plate in one project.
- **See-through view** (X): look inside parts to check holes and hollows.
- **Sketch tool:** draw an outline on a grid, then extrude it up or spin it into a vase, knob or ring.
- **Picture onto a part:** paint a photo or logo onto any part's surface in filament colours.
- **Logo from SVG:** multi-colour logos, one filament per SVG colour.

- **Mechanism kit:** Crank wheel, Link bar, Pivot peg and Push cap share one pin size and
  fit each other, for building things that move. *New from template → Crank and rod* shows
  them put together (plate 1, to watch with Try it) and laid out to print (plate 2). *Crank and lever*
  is the kit as a working four-bar linkage: a wheel rocking a lever. The AI helper builds these
  on request ("a wheel that flaps a wing") and runs Try it on the result.
- **Push toys:** a toy on four wheels whose legs (or wings) move as it's pushed along, made as
  two flat halves that glue back to back. Three templates, or ask the AI helper. One is a
  **winged unicorn**: head, horn, ears, mane and tail are part of both halves, its
  legs have knees and hooves, and its wings have feathers.
- **Step-down gears:** ask for a ratio from 1 to 100 and get a set of gears on a base, with the
  teeth, spacing and stacking worked out. Try it shows how far each gear goes. One template
  (12 to 1, like a clock's hands), or ask the AI helper for any other ratio.
- **Clock hands:** a clock face with an hour and a minute hand on one centre and the 12 to 1 gears
  behind it. Push the minute hand and the hour hand follows. One template, or ask the AI helper.
- **Tick-tock tester:** a pendulum, a ticking wheel and a weight on a thread, to hang on a wall.
  The first step towards a clock that runs by itself.

### Helpers
- **Try it:** see moving parts move before you print. RoboForge takes the design apart into its
  separate pieces, finds the joints (a pin in a hole, a ring in a groove, a ball in a cup) and
  shows how far each part turns, swings or slides and what stops it. Turning a gear turns the
  gears it meshes with, and turning a crank moves the rod and lever pinned to it (linkages). Pieces of a print-in-place part that sit too close to print apart are
  flagged and coloured in. It goes by shapes and gaps only, not by strength or springiness.
- **Make it printable** (best face down, onto the plate, spread out, checked), **Overhangs** view with a rough support preview,
  drag-and-drop files, **Open recent**, auto-save with crash recovery.

### Colour
- Up to **24 filaments**, matching the H2C's AMS limit. Set each filament's colour to match
  your spools.
- **Colour by height** stripes, and give every object a filament, or **paint** it: a round brush with adjustable radius (the surface refines itself under the brush), a
  **bucket fill** that stops at sharp edges (angle limit), and an eraser.
  **Refine for painting** subdivides a model so the brush can paint fine detail.

### Export
- **Export to Bambu (H2C)** writes a native Bambu Studio project: the *Bambu Lab H2C
  0.4 nozzle* printer, the *0.20mm Standard @BBL H2C* process, one *Bambu PLA Basic*
  filament per colour you used (with your colours), each object's filament, and painted
  faces saved in Bambu's own paint format. Open it and press **Slice**; there's no colour
  mapping dialog. Objects keep their positions on the plate.
- **3MF with colours** (standard 3MF Materials) for PrusaSlicer, OrcaSlicer, Cura, and
  others. **STL** (no colour). **OBJ + MTL** (with colour).

### Print check (runs automatically before every export)
Errors stop the export unless you choose *Export anyway*. Click any issue to see which
faces it affects, highlighted in pink.

| Check | What it catches |
|---|---|
| Watertight / manifold | open edges, edges shared by 3+ faces, inconsistent face winding, inside-out meshes |
| Degenerate / duplicate faces | zero-area and repeated triangles |
| Self-intersection | the surface passing through itself |
| Wall thickness | ray-cast thickness below the nozzle width (missing walls) or below 2× nozzle (fragile walls) |
| Minimum size | features too small for a 0.4 mm nozzle, objects thinner than one layer, likely unit mistakes (inches/metres) |
| Overhangs | faces steeper than your limit (45° by default), flat downward faces (bridges) |
| Unsupported starts | points where printing would begin in mid-air |
| Floating parts | pieces not connected to anything below them; objects hovering above or sunk below the plate |
| Bed adhesion | no flat base, small contact area, tall/narrow parts likely to wobble |
| Build volume | H2C limits: 305 × 320 mm single-colour, 300 × 320 mm multi-colour (dual nozzle), 325 mm height |
| Colours | more filaments than the H2C's 7 hotends (purge swaps) or its 24-filament AMS limit, and colour specks under 1 mm² |
| Scene | separate objects overlapping without being grouped, holes that aren't grouped (they do nothing), hidden objects, failed booleans, sealed internal cavities, very heavy meshes |

It also reports size, volume, estimated PLA weight, triangle count, and which filaments are used.

## Controls

Ctrl on Windows = Cmd on Mac.

- **Mouse:** left-drag an object to move it · left-drag empty space to
  orbit (or Shift+right-drag) · right-drag or middle-drag to slide the view · scroll or pinch zooms towards the pointer · double-click a part to zoom in on it ·
  Shift+drag on empty space to box-select · Alt+drag to drag out a copy.
- **Ctrl/Cmd:** Z undo · Shift+Z or Y redo · C / V copy, paste · D duplicate · G group ·
  Shift+G ungroup · A select all · S save.
- **Keys:** H hole · S solid · D drop to bed · F fit view · P paint · B fill ·
  1 / 2 / 3 move / rotate / scale gizmo · arrows nudge (Shift ×10, Ctrl/Cmd+↑↓ raise or
  lower) · Delete · Esc.

## Command line

```
roboforge check model.3mf            # printability report; exit code 1 if errors
roboforge tryit design.pforge        # moving parts: how far each goes, what's stuck; exit code 1 if anything is
roboforge export design.pforge out.3mf   # Bambu H2C project (add --generic for standard 3MF)
roboforge export design.pforge out.stl
roboforge demo sample.pforge         # sample multi-colour project
```

## Not included (compared to Tinkercad)
Codeblocks, Circuits, the community shape gallery, the sketch/scribble tool, SVG import,
and placing a workplane on a slanted face. 

## How the Bambu project is built
`assets/bambu_h2c_template.json` is generated by `tools/gen_bambu_template.py` from
Bambu Studio's own H2C system presets (printer, process, PLA Basic) and the layout of a
real dual-nozzle Bambu project file. If Bambu updates its presets, run the script again
against a newer Bambu Studio checkout.

## License
MIT. Uses egui/eframe, boolmesh, transform-gizmo, and the Ubuntu and Hack fonts
(their own licences apply).

## Credits

- Big objects samples (downloaded on first use): Avocado, Barramundi Fish and Water Bottle by Microsoft; Lantern by sbtron and Frank Galligan; all CC0, from the Khronos glTF Sample Assets.

The Heads & animals models are credited in `assets/models/CREDITS.txt` (public domain, CC BY 3.0 and CC BY 4.0).

The Head shape is made from "Infinite, 3D Head Scan" by Lee Perry-Smith (Infinite-Realities, http://www.ir-ltd.net/), licensed under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/); changes: smoothed, neck removed, flat base added, scaled. See `assets/head_scan_LICENSE.txt`.
