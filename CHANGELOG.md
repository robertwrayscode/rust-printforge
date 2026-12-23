# Changelog (RoboForge, formerly PrintForge)

The version shows in the window title and the status bar, and in the download file names.

## 1.39.0 — 2026-12-23
- **Tick-tock tester.** The part of a clock that keeps time, to print and try before a whole
  clock is built round it. A pendulum lets a toothed wheel go one tooth for each full swing, and
  a cup of coins on a thread keeps it going.
  - **File > New from template > Tick-tock tester.** Plate 1 is put together, plate 2 is laid
    flat to print, with no supports. Or ask the AI helper for something that ticks.
  - The pendulum rocks on a printed knife edge, which rubs far less than a pin.
  - The shapes are checked for prints that come out 0.15 mm fat or thin, and pins 0.4 mm out
    of place: one tooth goes by each time, and the wheel is never pushed back.
  - It hasn't been test printed yet. Try it can't check weight or rubbing.
- New parts in the mechanism kit: Ticking wheel, Clock anchor, Clock pendulum, Coin cover,
  Weight cup and Ticker back plate.

## 1.38.0 — 2026-12-23
- **Clock hands.** A clock face with an hour hand and a minute hand on one centre. Push the
  minute hand round and the hour hand moves on one hour for each turn.
  - **File > New from template > Clock hands (to try).** Plate 1 is put together for Try it,
    plate 2 is laid flat to print, with no supports.
  - **Ask the AI helper** for a clock: choose the colours, the time it shows, the size (150 to
    170 mm) and whether the face is open, to show the gears, or solid.
  - The hands push on over flat sides so they can't slip round.
- **Clock face, Clock hand, Clock minute gear and Clock hour gear** are new parts in the
  mechanism kit.
- **Try it** now knows that a sleeve round a rod can stay still, or turn at its own speed, while
  the rod turns inside it.
- Not yet: a clock that runs by itself. That still needs a weight or spring and a ticking part.

## 1.37.0 — 2026-12-23
- **Step-down gears.** A set of gears on a base: twist the first one several times and the last
  one goes round once.
  - **File > New from template > Step-down gears (to try).** 12 to 1, the same as a clock's
    minute hand to its hour hand. Plate 1 is put together for Try it, plate 2 is laid flat to
    print.
  - **Ask the AI helper** for "step-down gears, 60 to 1" or any ratio from 1 to 100. RoboForge
    picks the tooth counts, spaces the posts, stacks the gears and checks them with Try it. If
    no whole numbers of teeth make your ratio exactly, it uses the nearest and tells you.
  - The first gear is tall, to twist with your fingers. The first and last have an arrow so you
    can count turns. Everything prints flat without supports and is held on by push caps.
- **Step gear**, a new part in the mechanism kit: a gear with a smaller gear on its back.
- **Try it** now says how far each gear goes for one full turn of the one you're turning.
- Not yet: a clock that runs by itself. That still needs a weight or spring to drive it and a
  ticking part to keep time.

## 1.36.0 — 2026-12-23
- **Winged unicorn push toy.** A new look for the push toy with wings: the body is shaped like a
  unicorn, with a head, horn, ears, mane and tail, the front legs have knees
  and hooves, and the wings have feathers.
  - **File > New from template > Push toy: winged unicorn (to try).** Plate 1 is put together
    for Try it, plate 2 is laid flat to print.
  - The head, horn, ears, mane and tail are built into both halves, mirrored, so the halves
    still glue back to back. Everything prints flat without supports. The horn is short, wide
    and blunt so it won't snap off.
  - The new shapes stay below the wheels, rods, legs and wings, so nothing rubs as it rolls.
  - **Ask the AI helper** for "a winged unicorn push toy". You can choose the colours of the
    mane, horn, body, legs, wheels and wings.
  - Its wheels can be 44 to 52 mm across. If you ask the AI helper for another size it uses the
    nearest one that works and tells you.
- The other push toys are unchanged.
- **Lay the parts flat to print** now fills the gaps between big parts when plain rows would
  run off the back of the plate.

## 1.35.0 — 2026-12-23
- **Push toys.** A toy that stands on four wheels and moves as you push it along.
  - **File > New from template > Push toy: four legs** and **Push toy: legs and wings.**
    Each wheel has a crank pin that works a leg through a rod. In the winged one the back
    wheels flap a wing on each side instead of a back leg.
  - It is made as **two flat halves**, a left side and a right side, each with its two
    wheels, rods and limbs on the outer face. Each half prints flat with its pegs up and
    needs no support. Glue the halves back to back on the two dowels and it stands up.
  - RoboForge works out where every pivot goes: the wheels can turn all the way round, the
    feet swing just clear of the floor, and nothing crosses anything else. The cranks start
    out of step so the legs don't all move together.
  - **Try it** shows each wheel working its own leg or wing (four moving parts).
  - **Ask the AI helper** for "a push toy with four legs" or "a toy on wheels that flaps its
    wings" and it builds one and tries it.
- **Crank wheel** has a new rim setting: **Groove for a rubber band.** Push-toy wheels use
  it. Stretch a rubber band round each wheel so it grips the floor and turns instead of
  sliding.
- **Try it > Lay the parts flat to print**: takes a put-together mechanism apart, with every
  part flat on the plate and spread out. Ctrl+Z puts it back together.
- Try it now treats mechanisms that only share a body (a toy's front and back wheels) as
  separate moving parts, and lists only the pieces that really move.
- Not yet: the body is a plain plate, not an animal shape; you can add simple shapes to it
  and group them. And Try it shows the two halves lying flat, not the toy standing up.

## 1.34.1 — 2026-12-23
- **Try it: Play now keeps playing.** It was stopping after one step, so you had to keep
  clicking. (The slider beside it rounds the number it shows, and Try it mistook that for
  you moving the slider.)
- AI helper and Feature guide: menu paths read "Edit > Arrange all on plate" instead of
  showing an empty box where an arrow should be.

## 1.34.0 — 2026-12-23
- **The AI helper can build things that move.** Ask for "a wheel that flaps a wing" or "a
  handle that makes an arm wave" and it adds a working crank, rod and lever on a base.
  - The helper doesn't place pins and holes itself. It asks RoboForge for a mechanism by
    size and style, and RoboForge puts it together with every pin lined up, every part at a
    height where it clears the others, and the proportions checked so the wheel can go all
    the way round. Impossible sizes are refused with the reason.
  - Three styles: **rocker** (the lever rocks), **arm** (the far end swings twice as far, for
    arms, wings and legs) and **seesaw** (the far end goes the opposite way).
  - **It checks its own work.** After building, the helper runs Try it and tells you what it
    found ("the wheel turns all the way round… it moves Wing, Rod…"). If something is in the
    way it goes back once and fixes it before handing over.
  - Mechanisms are made put together, to try. Lay the parts flat before printing: select
    them, Drop to bed, then Edit → Arrange all on plate.
- Not yet: these are mechanisms on a flat base that you turn by hand. A toy that stands on
  its wheels and walks when pushed needs parts mounted on its sides, which the kit doesn't
  do yet.

## 1.33.0 — 2026-12-23
- **Try it now works out linkages**: parts joined in a ring, where no piece can move by
  itself. A wheel's crank pin pushes a rod, the rod rocks a lever, and the lever is pinned
  back to the same body. Turn the wheel (click it, drag it, or drag the lever) and the rod
  and lever follow, with every pin staying in its hole.
  - The moving part is listed once, under the piece that goes furthest (the crank), with the
    parts it moves named.
  - If the rods run out of reach before the wheel gets all the way round, Try it says so:
    "the rods are at full stretch: nothing is in the way, the linkage just can't reach any
    further". If a part is in the way it names the part, as before.
  - Anything hanging off a linkage piece (its cap, a part fixed to it) rides along.
- **File → New from template → Crank and lever (to try)**: the mechanism kit built into a
  working four-bar linkage. A wheel turns all the way round and rocks a lever back and forth
  through about 40°. This is the start of a walking leg or a flapping wing. Plate 1 is put
  together for Try it; plate 2 has the parts laid flat to print.
- In Try it you can now drag any part of a mechanism to move it, not only the driving one.
- Not yet: Try it doesn't combine linkages with gears pushing each other in the same
  mechanism, and it knows nothing of gravity or springs (a part won't fall back by itself).

## 1.32.0 — 2026-12-22
- **Mechanism kit** (Shapes → Moving): four parts that fit each other, for building things
  that move.
  - **Crank wheel**: a wheel with an off-centre pin. As it turns, whatever is on the pin is
    pushed back and forth. This is what makes toy legs walk and wings flap.
  - **Link bar**: a flat bar with 2 to 5 holes. Two holes make a connecting rod; more make a
    lever or a leg.
  - **Pivot peg**: a pin on a flat foot. Stand it on a body part, Group the two, and a wheel
    or link turns on it.
  - **Push cap**: pushes onto the tip of any pin in the kit to keep the part on.
  - All four share one pin size (5 mm unless you change it). Holes are opened up by your
    Fit test gap so parts turn freely; caps are a snug push fit.
- **File → New from template → Crank and rod (to try)**: plate 1 has the kit put together
  (click **Try it** to watch the wheel carry the rod round); plate 2 has the same parts laid
  flat, ready to print.
- **Try it** understands the kit: a cap pushed onto a pin stays with it and isn't listed as
  a moving part, and a peg standing on a body counts as part of the body. It is also
  stricter about what counts as a joint (surfaces must face each other across a gap).
- Not yet: Try it can't work out a rod that is pinned at **both** ends (a wheel driving a
  lever through a rod). That's next.
- Command line: `roboforge template <number> <file>` saves a starter template.

## 1.31.0 — 2026-12-22
- **▶ Try it** (new button at the right of the ribbon, also View → Try it…): see whether a
  design works before you print it.
  - RoboForge takes the design apart into its separate solid pieces and finds the joints
    between them from the shapes alone: a pin in a hole, a ring in a groove, a cone pin in its
    socket, a ball in a cup.
  - Each moving part is listed with how far it goes and what stops it: "swings 280°, stops
    against the other leaf", "turns all the way round", "slides 15 mm", "lifts straight off".
    Click one to watch it move; drag the part itself, or the slider, to move it by hand.
    The spot where it stops is coloured orange.
  - Moving one part pushes the parts it touches round their own joints, so **turning a gear
    turns the gears it meshes with** and you can check a whole gear train.
  - Pieces of a print-in-place part that sit too close to print apart ("will print stuck
    together", "may print stiff") and parts that run into each other are listed under
    **to fix before printing**, with the spot coloured pink. The gaps come from your Fit test
    result if you have set one.
  - It looks at parts where they sit, so put gears on their posts and lids on their boxes
    first. Print-in-place parts (hinge, flexi chain, spinner, joints, slide bolt) are ready
    as they are.
  - It goes by shapes and gaps. It can't tell how strong, bendy or springy the print will be.
- Command line: `roboforge tryit <file>` prints the same findings as text.
- Help → Feature guide has a new **Try it** entry with a short video.

## 1.30.1 — 2026-12-01
- **Menus show their keyboard shortcuts**: Undo Ctrl+Z, Redo Ctrl+Y, Copy, Paste,
  Duplicate, Delete, Select all, Save Ctrl+S, Fit all F (⌘ instead of Ctrl on a Mac).
- **Group and Ungroup are in the Edit menu** (Ctrl+G, Ctrl+Shift+G).

## 1.30.0 — 2026-11-30
- **Every Big print piece carries a map of where it goes.** Pressed into one of its cut
  faces: a grid of all the pieces with this one filled in, the front marked, which level it
  is on and how many are above and below, the pieces it joins, and a faint outline of the
  part. Small pieces get a compact version. Turn it off with "Press a map into each piece".
- **Assembly map.** Select any piece and click Assembly map in the Inspector (or View →
  Assembly map) to see every piece back together, numbered and coloured. Pull them apart
  with the slider, click a piece to see what it joins and which plate it's on, and follow
  the glue order. Esc or "Back to the plates" returns.
- **Save the assembly map as a PDF**: the picture, a grid of every level and the glue
  order, on one US Letter page to keep by your bench. The map is saved with the project.
- **Number tabs print without supports.** The raised tabs inside hollow pieces now have
  a 45° roof instead of a flat overhang.

## 1.29.0 — 2026-11-30
- **Hollow Big print pieces print open side up.** A top piece used to stand on its open rim,
  leaving a whole roof with nothing under it; now it's turned onto its closed end.
- **Make printable no longer lays pieces on their side.** Flat contact with the plate
  counted for too much, so a hollow box went on its side with a wall over nothing. Past a
  few thousand mm², more contact now counts for little — avoiding supports wins.
- **Make printable uses more plates when needed.** Parts that don't all fit go onto new
  plates instead of hanging off the edge.
- **Smooth keeps sharp edges**, so a box stays a box (it used to round it into a pillow),
  and it's no longer left ticked from one part to the next.
- **Pins fit with the default hollow settings.** The thick wall at the joins was just too
  thin for 6 mm pins in a 4 mm skin, so none were placed.
- **No more paper-thin folds** where three inside walls of a hollow piece meet; and Big
  print joins up the corners of STL files and turns inside-out files the right way first.

## 1.28.0 — 2026-11-30
- **Walk me through fixing these.** When the print check finds problems, one button opens a
  walkthrough that takes them one at a time, must-fix ones first: the view turns to the
  problem, the spots are ringed and numbered in pink (with see-through switched on when
  they're inside the part), and a card says in plain words what's wrong and how to fix it.
  Fix buttons do the job — Repair it, Clean up the overlaps, Drop it onto the plate, Move it
  to the centre, Turn it to its best side, Group them, Open Big print and more — then the
  check runs again and moves on to what's left. Clicking any problem in the list shows the
  same help.
- **Fixed: false "Walls too thin to print (~0.00 mm)"** on hollow Big print pieces and
  smoothed models. Smoothing could fold the inside of the skin into paper-thin fins; folds
  are now taken out after smoothing. The check also no longer counts inside corners (where a
  ledge meets a wall) as thin walls — a wall has to be thin from both sides.
- **Fixed: lip joints passing through themselves.** The lip and groove outlines were
  sometimes triangulated wrongly; a check now catches that and uses a sturdier method.
- New Feature guide video for the print check walkthrough.

## 1.27.0 — 2026-11-30
- Five more Feature guide videos: **Sculpt**, **Raise / Sink an area**, **3D text** (raised
  and cut in), **Picture to 3D** (lithophane, lamp shade, relief and colour plate) and
  **Print preview** (layer slider, estimates and Save time). Sculpt and Raise / Sink now
  have a page each.

## 1.26.0 — 2026-11-29
- **Feature guide** (Help > Feature guide): every feature in one place, grouped into
  Getting started, Shapes & library, Editing tools, Colour, Scans & big prints, Printing and
  Updates. Each has a short explanation, numbered steps, a tip and a **Show me** button that
  opens the tool or panel. Search finds features by any word; Back / Next walks through them
  all.
- **Short videos** for the trickier features (find your way around, sketching, painting,
  Big objects, Big print with hollow skins and lip joints, colour scans): silent clips with
  captions that loop in the guide, with Pause and **Show bigger**. They download the first
  time you open them, so the app stays small.
- A "New to RoboForge?" card on first start offers the guide.
- Tidy up sets the part back on the plate after smoothing; the hollow-skin note talks about
  the lip when Lip is chosen.

## 1.25.0 — 2026-11-29
- **Updates itself.** RoboForge checks GitHub for a newer version when it starts (turn it off
  in the Help menu). A bar offers **Update now**: it downloads the new version, puts it in
  place of the old one and asks you to restart — no more reinstalling. **Later** hides it for
  now, **Skip this version** until the next one. Help → Check for updates… looks any time and
  shows what's new. Your designs and settings are kept.
- Every build of main that passes its tests is published as a GitHub Release, which is
  where the updates come from.
- Downloads (updates, Big objects) trust the computer's own certificates, so they work on
  networks that inspect secure traffic.

## 1.24.0 — 2026-11-29
- **Smooth** in Big print → Tidy up: rounds off blocky, low-poly models (like the giant
  avocado). Triangles are split and the surface smoothed a step at a time, like Loop
  subdivision; colours stay put. Leave it off for crisp, boxy shapes.
- **Lip joints** in Big print: a raised lip just inside the outside edge of one piece slots
  into a matching groove in the next, so pieces line up by themselves and the seam is harder
  to see. Lip width and height are adjustable; the groove uses your fit gap. Lips skip pin
  spots and number tabs. Works on solid pieces and on hollow skins with thick walls at the
  joins.

## 1.23.0 — 2026-11-29
- **Big objects** shelf in the Shapes panel (and a "Big objects" shortcut):
  - Free CC0 sample models to try Big print with: a giant avocado, a barramundi fish, a
    water bottle and a street lantern (Khronos glTF sample models). They download the first
    time you click them, come in with their colours, are set to a big size and open Big
    print ready to cut.
  - **+ Add** your own big scans or models (a zip straight from a museum site, GLB, OBJ, PLY,
    STL or 3MF). They're copied into the Big objects folder with their texture files, get a
    thumbnail, and open with one click from then on. Right-click to remove one.
- **Tidy up joins overlapping parts** into one solid (e.g. a pit inside an avocado, a cap on
  a bottle), so they aren't printed twice inside each other.
- Models whose vertices are split along texture seams (most game and museum models) are
  joined up on import, so they come in as one closed surface.
- Thick walls at the joins work on more models (the skin is now made in a single step).

## 1.22.0 — 2026-11-29
- **GLB / glTF import**, as museums (Smithsonian 3D, Sketchfab) share scans: geometry from
  every mesh in the scene, converted from metres/Y-up to millimetres/Z-up, with its colour
  (base-colour texture, vertex colours or material colours) going straight into Scan colours.
  Draco-compressed files get a clear message to use the OBJ download instead.
- Web-link import also accepts PLY and GLB files.

## 1.21.0 — 2026-11-29
- **Thick walls at the joins** (hollow skin, on by default): the skin is made thick enough
  along every cut for the pins or magnets to sit inside the wall itself (e.g. 11 mm for 6 mm
  pins, 12 mm either side of the cut). Steadier joins and more to glue, for a little more
  plastic (about 8% of solid on the test duck instead of 6%). Untick it for the thin skin
  with pads.
- **Colour scans + Big print**: the new faces a cut or a hollow makes (the inside of the
  skin, the cut faces, the pads) take the colour of the outside nearest them, so a colour
  scan prints with no extra colour changes.

## 1.20.0 — 2026-11-29
- **Big print: hollow skin** (new option beside the original solid pieces). Each piece is a
  skin of the thickness you choose (2–10 mm), open where it was cut — on the test duck it
  uses about 6% of the plastic of solid pieces.
  - Pins and magnets sit in small solid pads just inside the skin, and the piece numbers in
    a small solid tab, so joints stay strong while the rest stays thin.
  - Parts thinner than two skins stay solid. Supports inside a piece come out through its
    open side.
  - The inside surface is built from a distance field, so it stays a clean closed surface
    even on messy scans, and is smoothed.
- The status line says how much plastic the skin saves.

## 1.19.1 — 2026-11-29
- Scan colours: asking for fewer colours now keeps the most different ones (e.g. yellow, orange
  and black eyes) instead of two shades of yellow; the filament list shows colour swatches.
- A model opened at start-up is framed in the view.
- Clearer Tidy up report.

## 1.19.0 — 2026-11-29
- **Colour scans**: importing a colour scan keeps its colour.
  - Reads texture colour (OBJ + MTL + JPG/PNG, PLY with texture coordinates) and vertex or
    face colours (PLY, OBJ), as Revo Scan exports them.
  - Sharpens the mesh where the colour changes, so edges like a bill or an eye stay crisp.
  - Boils the colours down to a few filaments (2–8), keeping small but different details
    like eyes while folding edge blends and specks into their neighbours.
  - New **Scan colours** section in the Inspector: choose how many colours, and which
    filament prints each one; pick the same filament for two colours to merge them, or make
    a new filament in that exact colour.
  - Colours survive Big print: Tidy up keeps them when it reduces triangles or fills holes,
    and the pieces keep them when cut.
- Files opened from the command line (or by double-click) are imported the same way as
  File ▸ Import, so colour scans get their colour tools.

## 1.18.0 — 2026-11-28
- **Big print — cut into pieces** (Inspector, for any part): made for 3D scans and anything
  too big for the plate.
  1. **Tidy up**: welds the scan, removes floating bits, fills holes, reduces the triangle
     count (Low / Medium / High / Keep all) and can slice a flat base.
  2. **Size**: set the final size with the normal Size boxes.
  3. **Pieces**: works out the fewest cuts so every piece fits the H2C; change the number of
     pieces per direction and slide each cut (shown as orange planes) away from details.
  4. **Joining**: holes for printed pins, pockets for magnets, or glue only. Every separate
     area of a cut (e.g. two legs) gets its own pins.
  - Each joining face is engraved with e.g. **3-7** (piece 3, joins piece 7).
  - Pieces and pins are spread across as many plates as needed; small pins fill the gaps.
- **PLY import** (ASCII and binary), as exported by Revopoint and other scanners.
- With many plates, the plate tabs turn into ◀ Plate 3 of 16 ▶ with a list, so they no longer
  run under the view buttons.

## 1.17.0 — 2026-11-28
- **Tidier Shapes library**:
  - Each section shows one row; "Show all" (or "+ N more") opens the rest, and it remembers.
  - **Search box** at the top finds parts from every section, your own designs included.
  - **Section shortcuts** (Basic, Holiday, Hardware…) jump straight to a section. The search
    and shortcuts stay at the top while the list scrolls.
  - **Recently used** row with the last parts you added.
  - Widen the panel to get more columns.
- **Your own categories** under ★ My designs:
  - "+ New category" (e.g. Christmas, Home lab, Gifts); right-click a heading to rename or
    delete it (your designs are kept and go back to Unsorted).
  - Pick the category when you save to My Parts, drag a design onto a heading to move it, or
    right-click → Move to.
  - Add built-in parts too: right-click any part → Add to my category, or drag it onto a
    heading. Right-click → Remove from … takes it out again.

## 1.16.0 — 2026-11-28
- **Support preview**: the Overhangs view now draws faint columns where the slicer will
  roughly put supports, and says how many there are. Red columns stand on the part itself and
  may leave marks; orange ones stand on the plate. (Bambu Studio still builds the real ones.)
- **New Holiday section** in the library:
  - **Round ornament**: ball, teardrop, onion dome or finial; smooth, ribbed, twisted-star or
    faceted-gem surface; raised stripes and a cap + loop in their own colours. Made as two
    halves that print flat with no supports; push filament pieces into the pin holes and glue.
  - **3D star**: a puffy faceted star in two flat-printing halves, 4–8 points.
  - **Slot-together tree**: two flat trees that slide into a 3D tree, adjustable slot gap.
  - **Snowflake**: three six-armed styles with a hanging loop.
  - The flat name ornament moved here too.

## 1.15.0 — 2026-11-28
- **New-look toolbar ribbon**: every tool has its own icon with the name underneath, in
  labelled groups — Tools, Shape, Arrange, Check & view. The current tool is highlighted,
  Move / Rotate / Scale is a neat switch, and Group / Ungroup grey out when they can't be used.
- **Print** is now a solid green button with **Export to Bambu** beside it in the top bar.
- **View buttons fixed**: Home / Top / Front / Right / Back / Left sit in one tidy bar lined up
  with the right edge of the 3D view (Right was being cut off).

## 1.14.1 — 2026-11-28
- **Paint brush stays inside edges** (on by default): the brush stops at sharp edges and
  corners, so colour doesn't spill out of a dimple, over a rim or round a corner — e.g. one
  click fills a dice pip cleanly. Untick "Stay inside edges" to paint across them.

## 1.14.0 — 2026-11-28
- **Auto-orient** (Inspector): turns a part to print with the fewest supports and the most
  on the plate.
- **Line up and space out**: with several parts selected, line them up Left / Centre /
  Right, Front / Back, Bottom / Middle / Top, or **space them out evenly**.
- **Keep only the overlap (intersect)**: replace the selected parts with the space they
  share.
- **Hollow it out** (Inspector): any part, with your wall thickness and a drain hole or an
  open bottom. Shows how much plastic it saves.
- **Parts list** (View menu): every part with its colour, how many, size, plastic and time,
  per plate, with totals and a Copy button.
- **New from template** (File menu): Holiday ornaments ×6, Gridfinity drawer, Home-lab rack
  starter, Chess set (both colours on two plates), Desk set.
- **Import from a link** (File menu): Thingiverse pages and direct STL / 3MF / OBJ / zip
  download links, downloaded in the background.
- **Printer status** (View menu): progress, time left and finish time, layer, and
  temperatures from the H2C on your network (needs LAN Only Mode + Developer Mode; read-only).
- **Photo silhouette** (File menu): trace a pet, person or logo from a photo and make it a
  cut-out, a two-colour keychain or a standee.

## 1.13.0 — 2026-11-28
- **20 new ready-to-print parts**, each with its own settings in the Inspector:
  - Home: **Headphone hanger**, **Coaster** (rings or hexagon pattern, optional raised text),
    **Drawer divider** (slot them into a grid), **Self-watering pot** (pot + water tank),
    **Key rack**.
  - Home lab: **10-inch rack panel** (blank, keystone or vented; 1–4U), **Tablet stand**,
    **Under-desk cable tray**.
  - Hardware: **GT2 pulley**, **Thumb knob** (M3–M8 nut pocket), **Slide bolt latch**
    (prints in place).
  - Fun: **D6** and **D20** dice, **Ornament** (bauble, star, tree or disc with a name),
    **Chess pieces** (all six, one scale), **Checker**, **Gyroscope spinner** (prints in place).
  - Signs & labels: **Name plate / sign**, **Clip-on bin label**, **Braille label**.
- **More animals:** Fox and Duck.
- Thumbnails for parts are drawn at their real proportions.

## 1.12.0 — 2026-11-28
- New **Heads & animals** section in Shapes: Male head, **Female head** (Nefertiti bust,
  neck cut off with a flat base), **Cat, Cow, Koala, Penguin, Fish, Goat head**. Each can be
  resized, coloured and reshaped with Sculpt and Raise/Sink. Credits are shown in the
  Inspector and listed in assets/models/CREDITS.txt.

## 1.11.1 — 2026-11-28
- **Head** is now realistic: made from a real head scan, smoothed, with the neck cut off and
  a flat base under the jaw so it stands and prints without supports (about 55 mm tall).
  Head scan by Lee Perry-Smith (Infinite-Realities), CC BY 3.0 — see
  assets/head_scan_LICENSE.txt.

## 1.11.0 — 2026-11-28
- **Head** in Basic shapes: a smooth, friendly human head on a neck with a flat base
  (about 55 mm tall). Resize it, then shape it with the Sculpt tool (turn on Mirror) or add
  details with Raise/Sink.

## 1.10.2 — 2026-11-28
- **See-through plate from below:** orbit under the plate and it turns see-through, and every
  part's area that sits on the plate shows in green. A part with no green isn't touching
  the plate (press D to drop it down).

## 1.10.1 — 2026-11-28
- **Getting around:** right-drag now slides the view (Shift+right-drag or left-drag on empty
  space still orbits). Scrolling zooms towards whatever is under the pointer, and
  double-clicking a part zooms in on it (F still does too).
- **Snap ball:** the socket fingers cracked when pressing the ball in. They're now long,
  thin and springy (split almost to the base) with a smaller lip, so PLA bends instead of
  breaking.

## 1.10.0 — 2026-11-28
- **Sculpt** tool (toolbar): shape any part's surface with a soft round brush.
  - **Pull out** / **Push in** — raise or press in the area under the brush.
  - **Smooth** — even out bumps; **Flatten** — level an area.
  - **Drag** — grab a spot and pull it anywhere; the area around follows smoothly.
  - Brush size (also [ and ] keys) and strength; **Mirror left ↔ right** for symmetrical
    things like faces and animals. A ring shows the brush on the surface.
  - Detail is added under the brush automatically so strokes stay smooth; each stroke is
    one Ctrl+Z. The part becomes a mesh the first time you sculpt it (shape settings no
    longer apply).
- **Raise/Sink** tool: draw a rectangle, circle or your own outline on a flat face, set a
  height in mm (negative sinks it in) and Apply. Crisp edges and exact sizes; the area is its
  own part grouped with yours, so Ungroup to move or resize it later. Esc cancels.

## 1.9.0 — 2026-11-28
- **Drag preview:** dragging a shape from the Shapes panel now shows a faint see-through copy
  of it on the plate, with its outline, exactly where it will land (on top of other parts
  too). Let go to drop it there.
- **My Parts** tiles can be dragged onto the plate as well.

## 1.8.2 — 2026-11-28
- **Ball joint:** the neck snapped while freeing a stuck ball. The ball is bigger, the neck is
  about 40% thicker with a flare where it meets the block, and the cup has extra room under
  the ball so its underside can't sag onto the floor and stick. The cup never opens wide
  enough for the ball to pull out, even with big gaps.

## 1.8.1 — 2026-11-28
- **Snap ball:** the socket was too stiff and too tight for the ball to go in. The cup is now a
  little roomier, the four fingers are split deeper so they spread, the lip is gentler and
  the top has a lead-in so the ball finds its way in.

## 1.8.0 — 2026-11-26
- **My Parts:** select anything you've made and click **★ Save to My Parts…** in the
  Inspector. It appears at the top of the Shapes panel with its own picture; click it to add
  it to any design. Parts keep their colours (matched to the closest filament you have
  loaded) and their settings: Ungroup to edit a saved keychain's name, a joint's gap, etc.
  Right-click a part to rename or delete it. They're stored in the RoboForge settings folder
  under *My Parts*, one file each.
- New parts now go to an empty spot on the plate instead of lining up off the edge.

## 1.7.0 — 2026-11-26
- New **Joints** section in Shapes, with five joints for articulated toys:
  - **Side-to-side:** coned pin in a coned socket, the classic flexi-animal joint.
  - **Up & down:** the same joint on its side, for jaws, necks and tails that curl.
  - **Dragon joint:** two pin joints at right angles with a short link, so it bends both
    ways like the articulated dragons that wrap round your arm.
  - **Ball joint:** a ball printed inside a cup; tilts every way and twists.
  - **Snap ball:** ball-on-peg and a split socket, printed apart and pushed together, for
    stiff poseable joints (action-figure shoulders and hips).
  Each has size, swing and gap settings (the gap follows your Fit test).
- New library parts now start at their real size.

## 1.6.1 — 2026-11-26
- **Flexi joint** (Moving parts): the joint that articulated toy animals use, on its own: a
  coned pin in a coned socket, printed in place, with two stubs to build the body pieces
  onto. Set its size, gap and how far it swings each way.

## 1.6.0 — 2026-11-26
- **Quick makers** (new section in Shapes):
  - **Name keychain:** type a name; the tag follows the letters, with a key-ring hole on the
    left or top and the letters raised in a second colour.
  - **Cookie cutter:** draw the outline or **trace a picture** (a dark shape on a light
    background). Walls stay the same thickness when you resize it; optional grip rim.
- **Lamp shade** in Picture to 3D: a round lithophane that slips over an LED tea light. Set the
  diameter and how many times the picture goes round.
- Fixed: flat tops of extruded shapes could have a few flipped triangles.

## 1.5.0 — 2026-11-26
- **Multiple plates:** tabs at the top-left of the view. **+ Plate** adds one; click a tab to
  work on that plate. **Move to: Plate N** in the Inspector moves the selected parts. Right-click
  an empty plate's tab to delete it. **Export to Bambu** and **Print** put every plate in one
  project, laid out the way Bambu Studio does, so **Slice all** prints them one after another.
  STL, OBJ and standard 3MF export the plate you're on. Older designs open as one plate.

## 1.4.0 — 2026-11-26
- **Save time** in the Print preview: "Find ways to cut colour changes" tries printing each
  colour as each of the others and lists the swaps that save the most changes, with the time
  saved and whether the colours look alike. **Apply** recolours the design (Ctrl+Z undoes it).

## 1.3.0 — 2026-11-26
- **Wi-Fi QR code** and **QR code** (Electronics): a plaque with the code raised in a second
  colour. Wi-Fi codes let guests join by pointing a phone camera at it (WPA or open networks);
  the other kind holds any link or text (Home Assistant dashboards, manuals…). Optional pocket
  underneath for a 25 mm NFC sticker. Only the top layers change colour, so it prints quickly.
  Checked by rendering and decoding the code.

## 1.2.0 — 2026-11-26
- **Board case** (new Electronics section): a case for Raspberry Pi 5, Raspberry Pi 4,
  Arduino Uno R3, ESP32 DevKitC or a custom board size. Screw posts with pilot holes at the
  board's mounting holes (ledges for boards without holes), openings for each port (USB-C,
  HDMI, USB, Ethernet, audio, microSD…), extra height for HATs/fans, vent slots in the lid,
  optional wall-mount tabs. The lid prints beside the base and drops into it (uses your fit gap).
  Raspberry Pi positions come from the official mechanical drawings.

## 1.1.0 — 2026-11-26
- **Moving parts** (new section in Shapes):
  - **Flexi snake** and **Flexi chain**: print in one piece and come off the plate already
    bending. Each joint is a round knuckle in a socket with 45° chamfers top and bottom, so it
    can't pull apart and needs no supports. Set segments, width and joint gap.
  - **Spinning rings**: 2–8 concentric rings locked by a 45° V-ridge — a print-in-place bearing.
  - **Gear pair**: two gears with any tooth counts plus a base with posts at exactly the right
    distance apart (shows the ratio). Push the gears onto the posts.
  - Joint gaps follow your Fit test result (+0.1 mm) when it's set.

## 1.0.0 — 2026-11-26
- **Version history** (File → Version history…): every save keeps a copy (the last 100 per
  design). See when each was saved and how many parts it had; **Restore** loads it (Ctrl+Z
  brings back what you had), or **Save a copy…** keeps it as its own file.
- 1.0: everything on the feature list is in — parts library, sketch, paint & picture decals,
  text on surfaces, threads, rounded edges, splitting, Gridfinity, fit test, print preview,
  filament types, AI helper, and one-click Print to Bambu Studio.

## 0.9.4 — 2026-11-26
- **Add a thread** (Inspector) to any part: a **screw thread** on the top or bottom end (that end
  becomes a screw of the diameter you pick) or a **threaded hole** down the middle with a lead-in.
  Standard metric pitch is picked for you (or set your own); threaded holes get your Fit test gap
  so a screw of the same size fits.

## 0.9.3 — 2026-11-26
- **Aa Text on part** (tools bar): raised or cut-in lettering on any face of a part — flat or
  curved (letters follow a cylinder's curve). Pick text, letter height, how far it sticks out or
  cuts in, turn, font and colour; a preview follows the mouse and a click puts it on.
  Cut-in letters are filled with the chosen colour, so they print as coloured inlays.

## 0.9.2 — 2026-11-26
- **Split into pieces** (Inspector): cut any part across X, Y or Z — an orange plane shows where.
  Optional alignment pins: RoboForge finds two spots well inside the cut, makes matching holes
  in both pieces (sized with your Fit test gap) and adds the pins as separate parts. Cutting
  across Z puts the top piece on the plate cut-face down, beside the bottom piece.

## 0.9.1 — 2026-11-26
- **Round / bevel edges** for any solid part (Inspector → "Round / bevel edges"): pick Round or
  Bevel and a size, then "Apply to all sharp outside edges". Works on boxes, text, groups,
  imported models and sketches; box corners get proper ball-shaped rounds. By default the edges
  sitting on the plate stay sharp (rounded bottoms print as overhangs). Colours are kept.

## 0.9.0 — 2026-11-26
- **Gridfinity** (Home & storage), Zack Freedman's open modular drawer system:
  - **Gridfinity bin**: 1–7 × 1–7 grid units (42 mm) and 2–20 height units (7 mm), compartments
    across and front-to-back, optional magnet holes (6×2 mm) and stacking lip. Standard feet so
    it drops into any Gridfinity baseplate.
  - **Gridfinity baseplate**: 1–7 × 1–7 open-frame plate with the standard pocket profile (ridges
    kept at a printable 0.9 mm and a 0.5 mm border).

## 0.8.1 — 2026-11-26
- Fit test: numbers moved in from the plate's front edge (0.8.0 cut them right at the edge).

## 0.8.0 — 2026-11-26
- **Fit test** (Hardware): a plate with six numbered holes, each 0.1 mm looser than the last
  (0.0–0.5 mm gap), plus a 10 mm peg. Print it, push the peg into each hole, and click the number
  of the tightest hole it slides into in the Inspector. RoboForge remembers it and from then on
  new lids, jar caps, nuts, hinges and dovetails (including ones the AI helper makes) are made
  with the right gap for your printer.

## 0.7.2 — 2026-11-26
- AI helper's text box: **right-click → Paste / Copy all / Clear**, and a backup for Ctrl+V that
  reads the clipboard directly if Windows doesn't deliver the paste.

## 0.7.1 — 2026-11-26
- **Make it printable** now spots a lid or jar cap sitting on its box/jar and moves it (with any
  raised text on it) onto the plate beside it, so they print as separate pieces instead of fused.
- **AI helper** instructions improved: it now knows which way is left/right/front/back, how to
  work out edges when placing parts against each other, to double-check placements, and to put
  lids and caps beside what they fit instead of stacking or grouping them.

## 0.7.0 — 2026-11-26
- **✨ AI helper** (tools bar): describe what you want — "a 60 mm box with a lid and ROBERT
  raised on top in blue", "make the selected part 10 mm taller" — and an AI model builds it.
  - Works with your own local model through any OpenAI-style server (llama.cpp, Ollama,
    LM Studio, vLLM…) or with Claude using an Anthropic API key. Set the address/model in
    ⚙ Settings and click "Save & test connection".
  - The AI doesn't draw triangles: it sends a plan made of RoboForge's own shapes and parts
    (sizes, positions, colours, settings, holes, groups), so the result is always clean and
    printable. It sees what's on the plate and what you've selected, so you can keep refining.
  - Ctrl+Z undoes anything it did. Reasoning models' "thinking" is ignored automatically.

## 0.6.2 — 2026-11-26
- **▶ Print** button (top right, or Ctrl+P / Cmd+P): checks the design, saves it to RoboForge's
  Prints folder and opens it straight in Bambu Studio — just press Slice plate, then Print.
  No save dialog. Finds Bambu Studio in its usual place; if it's somewhere else it asks once and
  remembers. "Export to Bambu" is still there for saving a file wherever you like.

## 0.6.1 — 2026-11-26
- **Filament types**: each filament in the Filaments list now has a type — 32 of Bambu Lab's own
  H2C presets (PLA Basic/Matte/Silk+/Tough+/Wood/CF…, PETG Basic/HF/CF, ABS, ASA, PC, TPU 95A HF,
  PA6-CF, PVA, Support for PLA, and Generic PLA/PETG/PCTG/ABS/ASA/TPU for other brands).
  - **Fixes**: exports used to label every filament "Bambu PLA Basic". Each filament now exports
    with its own preset, so Bambu Studio uses the right temperatures and speeds with no setup.
  - Older designs (type "PLA") open as PLA Basic.
- **Colour codes**: type an exact hex code (e.g. #C8102E) next to each filament.
- **★ My Filaments**: save spools once (★ next to a filament, or "Save all filaments in this
  design") and add them to any later design from the My Filaments window.
- **Mixed-material warnings** in the Filaments panel and the print check (PLA + PETG layers
  barely bond, PLA with ABS/ASA/PC, TPU in multi-colour prints, PVA).
- The preview's gram estimates use each preset's real density.

## 0.6.0 — 2026-11-25
- **Preview** (top bar): see your design as it will print.
  - Layer slider (and ◀ ▶ buttons) cuts the view at any layer, with the layer outline drawn in
    each filament colour; shows which colours are on that layer and how many changes it needs.
  - Estimates for the Bambu Lab H2C: print time, grams of each filament, number of colour changes
    and the waste they cause. Knows the H2C's 7 hotends: up to 7 filaments change by hotend swap
    (~45 s, almost no waste); more than 7 means some full purges and it says so.
  - Rough (±30%), based on 0.2 mm layers, 2 walls and 15% infill — Bambu Studio's numbers after
    slicing are the exact ones. Updates by itself when you change the design.

## 0.5.2 — 2026-11-25
- **Hollow spun shapes**: tick "Hollow (open top)" in the sketch window's Spin mode (or in the
  Inspector) and set the wall and floor thickness. The inside follows your outline, so the wall
  is the same thickness everywhere — narrow necks included. The inside is drawn dashed while you
  sketch; a warning appears if a neck is too narrow for the wall you chose.

## 0.5.1 — 2026-11-25
- **👁 See-through** button (top bar, or press X): every part turns see-through with its sharp
  edges outlined, so you can look inside — check a hole you cut, a hollow, or a hidden cavity.
  Press it again to go back to normal.
- The **Home** view button now also zooms to fit everything on the plate.

## 0.5.0 — 2026-11-25
- **Sketch tool** (✏ Sketch on the toolbar, File menu, or the Shapes panel): draw your own outline
  on a millimetre grid, then
  - **Extrude**: push it straight up to a height, or
  - **Spin**: spin a half side-view round an axis (vases, knobs, bottles, rings).
  - Click to add points, click on a line to insert one, drag to move, right-click to delete,
    double-click a point to round that corner. Grid snap, zoom/pan, undo, live size readout.
  - Warns in plain English if lines cross or a spin outline is on the wrong side of the axis.
  - Starters: square, rounded square, arrow, vase profile.
- Sketched parts stay editable: select one and click **Edit sketch…** in the Inspector.
  They resize, colour, paint and group like any other part.

## 0.4.2 — 2026-11-24
- **Picture onto a part** (File menu, the Shapes panel, or "On a part's surface" in the
  Picture dialog): paints a photo or logo onto a part's surface in your filament colours.
  - A see-through preview follows the mouse so you can see where it lands; click to paint.
  - Width, turn (rotation), "leave the background unpainted" (skips the white around a
    logo; transparent PNG areas are always skipped) and which filaments it may use.
  - Lies flat on the face you point at, or "Project from my view" to wrap round parts.
  - Only surfaces facing the picture and not hidden behind other parts get painted; the
    surface is finely subdivided under the picture so detail is kept. Undo works as usual.

## 0.4.1 — 2026-11-24
- **24 more ready-made parts**, and the parts are now grouped into Hardware, Mounting and
  Home & storage:
  - Hardware: washer, standoff (hex), pulley, wheel with spokes, compression spring, gear rack
    (meshes with the Gear), sliding dovetail joint, living hinge.
  - Mounting: wall hook, pegboard hook (1/4" pegboard), pipe clamp (sized from the pipe),
    corner brace, keyhole hanging plate, cable comb, desk grommet.
  - Home & storage: divided bin (rows × columns), screw-top jar with matching cap (adding a jar
    adds its cap), planter with drain hole, saucer, funnel, drawer handle, phone stand, key tag.
- Every part was run through the print check; none has errors.
- `roboforge parts-sheet <file.pforge>` lays out every part and prints any check warnings.

## 0.4.0 — 2026-11-24
- **Parts library** (new PARTS section in the Shapes panel), all adjustable in the Inspector:
  - **Box + lid** — open container (wall, floor, corner radius) plus a matching lid with a lip
    and fit clearance (prints face-down).
  - **Bracket** — L-bracket with gusset and screw holes.
  - **Gear** — involute spur gear with any number of teeth and a bore.
  - **Knob** — grippy knob with a D-shaft hole.
  - **Cable clip** — sized from the cable diameter, with screw tab.
  - **Bolt** and **Nut** — metric coarse threads (M3–M20), nut with print clearance and
    countersunk ends so they actually screw together.
  - **Hinge** — print-in-place hinge (prints already assembled).
  - **Snap hook** — cantilever snap-fit with adjustable arm and catch.
- Print check: very small knife-edge slivers (e.g. thread tips) are now a warning, not an error.

## 0.3.0 — 2026-11-24
- **Picture to 3D** (File menu, Shapes panel, or drop a PNG/JPG onto the window):
  - *Lithophane* — thin where the photo is bright, thick where dark; glows when lit from behind.
  - *Raised relief* — a plate with the picture raised (or sunk, with Invert).
  - *Colour plate* — a flat plate coloured with your filaments, each spot using the closest
    filament colour (pick which filaments it may use).
  - Width, thicknesses, frame and detail are adjustable.
- **Logo from SVG**: each colour in the SVG becomes a part in the matching filament (new
  filaments are added automatically), stacked shapes are cut so they don't overlap, and the
  parts are grouped into one multi-colour logo. Strokes (outlines) are supported too.

## 0.2.0 — 2026-11-24
- **✨ Make it printable:** one click turns each part onto its best face (more flat contact,
  fewer overhangs), puts everything on the plate, spreads overlapping parts out, flags tall
  parts that need a brim, then runs the print check.
- **Overhangs view:** toggle to see in orange every face that will need support.
- **Colour by height (stripes):** in the Inspector, list heights and filaments
  ("from 5 mm use red…") and press Apply — the part gets crisp horizontal colour bands.
- **Drag and drop:** drop STL/OBJ/3MF files or .pforge projects onto the window.
- **Open recent** in the File menu (projects and imports).
- **Auto-save and crash recovery:** unsaved work is backed up every minute; if RoboForge
  closes unexpectedly, it offers to recover the design next time.
- Toolbar split into two rows so nothing is cut off on smaller screens.

## 0.1.10 — 2026-11-24
- **Fixed:** on Windows (and Macs) set to light mode, the menus and side panels stayed light
  while the rest of the app was dark. RoboForge now uses the theme chosen under
  View ▸ Dark theme regardless of the operating system's light/dark setting.

## 0.1.9 — 2026-11-24
- **New name: RoboForge** (was PrintForge). Downloads are now `RoboForge-<version>-…`.
  Existing `.pforge` project files still open.
- **Dark professional theme** by default, with section headers, a blue accent colour, and a
  darker 3D workspace so filament colours stand out. Switch back under View ▸ Dark theme
  (your choice is remembered).
- The Inspector no longer jumps around when you switch a part between Solid and Hole.
- Colour swatches have an outline so dark filaments (e.g. black) are visible.

## 0.1.8 — 2026-11-24
- **Side handles (Tinkercad-style):** a selected part shows small white squares on its sides
  and top. Drag one and only that side moves — the opposite side stays put. The new size
  shows while dragging and snaps to the grid (hold Shift for free sizing).
- **Push/Pull tool:** click any flat face and drag it outward to extrude or inward to cut,
  with a live green/red preview and distance readout; or type an exact distance and press
  Apply. Works on any part, including imported and painted ones (the part becomes a mesh).

## 0.1.7 — 2026-11-24
- **Shape tiles:** the Shapes panel shows a small 3D picture of each shape (drawn from the
  real shape) instead of text buttons. Click a tile to add it, or drag it straight into the
  workspace or onto another part.

## 0.1.6 — 2026-11-24
- **Print check verdict:** a clear green "Ready to print" or red "Not ready to print" box at
  the top of the results, with a colour key (red = must fix, orange = worth knowing,
  blue = info only).
- **Unsaved-changes warning:** closing the app, starting a New design or opening another
  project with unsaved work asks *Save / Don't save / Cancel*. The window title shows ● and
  the status bar says "unsaved changes" until you save.
- **Fixed:** clicking a shape in the Shapes panel didn't add it (only dragging worked) since 0.1.2.

## 0.1.5 — 2026-11-24
- **Fixed:** a part sitting on top of another part (e.g. a cone on a box) was reported as
  "Floating above the build plate" and blocked export. It's now recognised as stacked.
- Stacked parts are exported to Bambu Studio as **one object with several parts**, each keeping
  its own filament and paint. (Separate objects would be dropped to the plate by Bambu Studio.)
- A stack that genuinely floats above the plate is still reported as an error.
- Importing a Bambu 3MF now keeps each part's own filament colour.

## 0.1.4 — 2026-11-24
- **The paint brush now paints like a brush:** a round dab the size of the brush radius,
  and smooth strokes when you drag, instead of colouring whole triangles (which on a box
  meant half a side at a time). The surface is refined automatically just under the brush.
  Painting a shape turns it into a mesh (size and position stay editable).
- Bucket fill still fills whole flat areas up to sharp edges.

## 0.1.3 — 2026-11-24
- **Fixed:** couldn't line parts up exactly. Grid snap now snaps the part's *position*
  (e.g. X = 0.0), not the distance moved, so a part that started at X = -8.57 no longer
  stays stuck on .57 values.
- **Fixed:** edge/centre snapping now works at any zoom level (it uses a distance on screen),
  and also works when moving with the gizmo arrows.
- **Fixed:** grabbing the middle of a part sometimes grabbed the gizmo's centre circle, which
  moved parts parallel to the screen and changed their height (e.g. 20 → 19.88). The
  centre handles are removed; drag the part itself, or the arrows/plane square.
- Dragging only follows upward-facing surfaces (tops), not side walls.

## 0.1.2 — 2026-11-24
- **Objects snap to each other.**
  - *Ride on top:* drag a part over another and it sits on that part's top surface;
    drag it off and it drops back to the plate. Dragging follows the surface under the cursor.
  - *Edge snapping:* while dragging, edges and centres line up with nearby parts (or butt
    flush against them), shown with a pink guide line.
  - *Snap faces* tool: click a face on the part to move, then a face on another part; the
    first is turned and moved so the two faces sit flush.
  - Shapes can be dragged from the Shapes panel straight onto the plate or onto another part.
  - Hold **Shift** while dragging to move freely without any snapping.

## 0.1.1 — 2026-11-24
- **Fixed:** clicking and dragging in the 3D view stopped working once anything was selected
  (the move/rotate/scale gizmo was capturing every click). Selecting, moving, orbiting and
  deselecting now work with the gizmo showing; it only takes clicks on its own handles.
- Gizmo handles now respect Windows display scaling.
- Smoother dragging with large models (picking data is rebuilt after the drag, not every frame).
- Version number shown in the title bar, status bar and download names.

## 0.1.0 — 2026-11-23
- First release: shapes, holes, groups, 3D text, painting, print checker, Bambu H2C colour 3MF export, STL/OBJ/3MF import and export.
