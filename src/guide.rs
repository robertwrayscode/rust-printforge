//! The Feature guide (Help > Feature guide): every feature with a short explanation, steps,
//! a "Show me" button and, for the harder ones, a short silent clip.
//!
//! Clips are animated WebP files kept in the repository under guide/clips and downloaded the
//! first time they're opened, so they don't make the app bigger.

use std::path::PathBuf;
use std::time::Duration;

/// What "Show me" does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Go {
    None,
    Tool(crate::app::Tool),
    Sketch,
    Ai,
    Overhangs,
    SeeThrough,
    Preview,
    Check,
    TryIt,
    MakePrintable,
    /// open a section of the Shapes panel ("big", "my", or a section name)
    Library(&'static str),
    /// open Big print for the selected part
    BigPrint,
    Shortcuts,
    Import,
    PictureTo3d,
    Updates,
}

pub struct Feature {
    pub title: &'static str,
    /// one or two sentences: what it's for
    pub what: &'static str,
    pub steps: &'static [&'static str],
    pub tip: &'static str,
    pub go: Go,
    /// clip name under guide/clips (without .webp)
    pub clip: Option<&'static str>,
    /// extra words people might search for
    pub keywords: &'static str,
}

pub struct Section {
    pub name: &'static str,
    pub features: &'static [Feature],
}

use crate::app::Tool;

pub const SECTIONS: &[Section] = &[
    Section {
        name: "Getting started",
        features: &[
            Feature {
                title: "Find your way around",
                what: "Shapes are on the left, the plate is in the middle and the Inspector (settings for whatever is selected) is on the right. The ribbon across the top holds the tools.",
                steps: &[
                    "Click a shape in the Shapes panel, or drag it onto the plate.",
                    "Drag empty space to turn the view; right-drag to slide it; scroll to zoom.",
                    "Click a part to select it. Its size, position and settings appear in the Inspector.",
                    "Use Home, Top, Front… at the top right of the view to jump to a standard view.",
                ],
                tip: "Double-click a part to zoom in on it. F fits everything in view.",
                go: Go::Shortcuts,
                clip: Some("basics"),
                keywords: "start begin view camera orbit zoom pan mouse",
            },
            Feature {
                title: "Move, turn and resize",
                what: "Drag a part to move it on the plate. The Move, Rotate and Scale buttons in the ribbon switch the on-screen handles; exact numbers go in the Inspector.",
                steps: &[
                    "Drag a part to slide it; it rides up onto other parts and snaps to their edges (pink lines).",
                    "Drag a side handle to stretch just that side.",
                    "Pick Rotate in the ribbon and drag a ring to turn it in 15° steps.",
                    "Type exact W, D, H in the Inspector; tick Keep proportions to scale evenly.",
                ],
                tip: "Hold Shift while dragging to move freely without snapping. Alt-drag drags out a copy.",
                go: Go::Tool(Tool::Select),
                clip: None,
                keywords: "move rotate scale size gizmo handles snap",
            },
            Feature {
                title: "Holes and grouping",
                what: "Any shape can be a hole. Group a hole with solid parts and it cuts away what it overlaps, like Tinkercad.",
                steps: &[
                    "Select a shape and choose Hole in the Inspector.",
                    "Place it where you want the cut.",
                    "Select it and the solid parts (Shift-click or drag a box), then Group (Ctrl+G).",
                ],
                tip: "Ungroup gets the pieces back. A group keeps each part's colour unless you turn that off.",
                go: Go::None,
                clip: None,
                keywords: "hole cut boolean group ungroup combine subtract",
            },
            Feature {
                title: "Undo, save and recovery",
                what: "Ctrl+Z undoes, Ctrl+Y redoes. Projects save as .pforge files, and RoboForge keeps an automatic backup in case it closes unexpectedly.",
                steps: &[
                    "File > Save (Ctrl+S) to keep your design.",
                    "File > Open recent to get back to recent projects.",
                    "If RoboForge closed without saving, it offers to recover the backup next time.",
                ],
                tip: "Exporting a 3MF doesn't save the project — save the .pforge too.",
                go: Go::None,
                clip: None,
                keywords: "save open undo redo backup autosave recover",
            },
        ],
    },
    Section {
        name: "Shapes & library",
        features: &[
            Feature {
                title: "The Shapes library",
                what: "Basic shapes, ready-made parts, holiday ornaments, heads and animals and more, in sections that show one row until you open them.",
                steps: &[
                    "Type in Search parts… to find anything by name.",
                    "Click a section button (Basic, Hardware, Holiday…) to jump to it.",
                    "Click a section's title to see all of it.",
                    "Recently used parts sit at the top.",
                ],
                tip: "Most parts have their own settings in the Inspector once added — teeth on a gear, text on a tag.",
                go: Go::Library("Basic"),
                clip: None,
                keywords: "library parts search shapes sections recent",
            },
            Feature {
                title: "My designs and categories",
                what: "Save your own designs to reuse them, and sort them — with any built-in parts you like — into your own categories, such as Christmas.",
                steps: &[
                    "Select your design and click ★ Save to My Parts… in the Inspector.",
                    "Click + New category under My designs to make one.",
                    "Right-click a built-in part > Add to my category, or drag a design onto a category.",
                ],
                tip: "Saved designs keep their colours and settings.",
                go: Go::Library("my"),
                clip: None,
                keywords: "my parts my designs category christmas save reuse",
            },
            Feature {
                title: "3D text",
                what: "Text as its own part, or raised or cut into the face of another part, flat or curved.",
                steps: &[
                    "For a text part: add Text from Basic shapes and type in the Inspector.",
                    "For text on a part: click Text in the ribbon, then click the face.",
                    "Choose Raised or Cut in, then the size and depth.",
                ],
                tip: "Two fonts are built in, with multiple lines and letter spacing.",
                go: Go::Tool(Tool::SurfaceText),
                clip: Some("text"),
                keywords: "text letters words font name label engrave emboss",
            },
            Feature {
                title: "Sketch your own shape",
                what: "Draw an outline on a grid, then push it up into a solid or spin it round into a vase, knob or ring.",
                steps: &[
                    "Click Sketch in the ribbon.",
                    "Click to place points; close the outline on the first point.",
                    "Choose Extrude (straight up) or Revolve (spin round), set the size, and add it.",
                ],
                tip: "Curved points make smooth outlines — great for vases and handles.",
                go: Go::Sketch,
                clip: Some("sketch"),
                keywords: "sketch draw outline extrude revolve vase lathe",
            },
            Feature {
                title: "AI helper",
                what: "Describe a design in plain English and your local model (or Claude) builds it from RoboForge parts.",
                steps: &[
                    "Click AI helper in the ribbon.",
                    "Pick your model in its settings the first time.",
                    "Describe what you want, e.g. \"a pegboard hook for a 25 mm pipe\".",
                    "For something that moves, say what should move and how, e.g. \"a wheel that flaps a wing\" or \"a handle that makes an arm wave\". The helper puts a working crank, rod and lever together, runs Try it on the result, and tells you what it found.",
                ],
                tip: "It builds from real parts, so you can still adjust every piece afterwards. Mechanisms it makes are flat on a base, put together to try: lay the parts flat (Drop to bed, then Edit > Arrange all on plate) before printing.",
                go: Go::Ai,
                clip: None,
                keywords: "ai helper llm claude ollama describe mechanism moving wing arm wave flap crank",
            },
            Feature {
                title: "Pictures, logos and QR codes",
                what: "Turn a photo into a lithophane, relief or colour plate, a lamp shade, a logo from an SVG, or a QR code plaque.",
                steps: &[
                    "File > Picture to 3D… for lithophanes, lamp shades, reliefs and colour plates.",
                    "File > Logo from SVG… for a multi-colour logo.",
                    "QR code plaques are in the Makers section of the Shapes panel.",
                ],
                tip: "Picture onto a part's surface (File menu) paints a picture onto any part in filament colours.",
                go: Go::PictureTo3d,
                clip: Some("picture"),
                keywords: "picture photo lithophane relief logo svg qr lamp shade",
            },
        ],
    },
    Section {
        name: "Editing tools",
        features: &[
            Feature {
                title: "Push / Pull a face",
                what: "Extrude a flat face out, or cut it in, by an exact distance.",
                steps: &[
                    "Click Push/Pull in the ribbon.",
                    "Click a flat face.",
                    "Drag, or type the distance in the Inspector.",
                ],
                tip: "",
                go: Go::Tool(Tool::PushPull),
                clip: None,
                keywords: "push pull extrude face",
            },
            Feature {
                title: "Sculpt",
                what: "Push, pull and smooth a surface with a soft brush, like modelling clay — for faces, organic shapes and touching up scans.",
                steps: &[
                    "Click Sculpt in the ribbon and choose Pull out, Push in, Smooth, Flatten or Drag.",
                    "Set the brush size and strength in the Inspector.",
                    "Drag over the part; tick Mirror left ↔ right to do both sides at once. [ and ] change the brush size.",
                ],
                tip: "Each stroke is one undo (Ctrl+Z). Smooth after pulling to blend it in.",
                go: Go::Tool(Tool::Sculpt),
                clip: Some("sculpt"),
                keywords: "sculpt brush push pull smooth flatten drag clay mirror",
            },
            Feature {
                title: "Raise / Sink an area",
                what: "Lift or sink an exact rectangle, circle or drawn outline on a flat face, with crisp edges — for buttons, panels, recesses and holes.",
                steps: &[
                    "Click Raise/Sink in the ribbon and pick Rectangle, Circle or Draw.",
                    "Drag out the shape on a flat face.",
                    "Set the height (a minus height sinks it in), then Apply.",
                ],
                tip: "The area becomes its own part, grouped with yours: Ungroup to move or resize it later.",
                go: Go::Tool(Tool::Raise),
                clip: Some("raise-sink"),
                keywords: "raise sink emboss recess button panel pocket hole rectangle circle",
            },
            Feature {
                title: "Snap faces and Lay flat",
                what: "Snap faces joins two parts face to face. Lay flat turns a part so the face you click sits on the plate.",
                steps: &[
                    "Click Snap faces, click a face on the part to move, then a face to join it to.",
                    "Click Lay flat, then the face that should go down.",
                ],
                tip: "",
                go: Go::Tool(Tool::SnapFaces),
                clip: None,
                keywords: "snap faces join lay flat orient",
            },
            Feature {
                title: "Edges, threads, splitting, hollowing",
                what: "Round or bevel edges, add a screw thread, split a part into pieces with alignment pins, or hollow it out — all in the Inspector for the selected part.",
                steps: &[
                    "Select a part.",
                    "Open Round / bevel edges, Add a thread, Split into pieces or Hollow it out in the Inspector.",
                    "Set the options and apply. Ctrl+Z undoes it.",
                ],
                tip: "For anything bigger than the plate, use Big print instead of Split.",
                go: Go::None,
                clip: None,
                keywords: "round bevel fillet chamfer thread screw split hollow",
            },
            Feature {
                title: "Copies and arranging",
                what: "Duplicate, make a row or circle of copies, align, mirror, and spread everything out on the plate.",
                steps: &[
                    "Edit > Pattern / array copies… for a line or circle of copies.",
                    "Edit > Arrange all on plate spreads parts out.",
                    "Make printable (ribbon) also turns parts onto their best face.",
                ],
                tip: "Ctrl+D duplicates the selection.",
                go: Go::MakePrintable,
                clip: None,
                keywords: "duplicate copy array pattern align mirror arrange",
            },
            Feature {
                title: "Measure",
                what: "Measure distances between any two points on your parts.",
                steps: &["Click Measure in the ribbon.", "Click two points."],
                tip: "",
                go: Go::Tool(Tool::Measure),
                clip: None,
                keywords: "measure distance ruler",
            },
        ],
    },
    Section {
        name: "Colour",
        features: &[
            Feature {
                title: "Filaments",
                what: "Up to 24 filaments, matching the H2C's AMS. Set each one's colour and type to match your spools.",
                steps: &[
                    "Open Filaments in the right-hand panel.",
                    "Click a swatch to change its colour, or pick from My Filaments.",
                    "Select a part and click a filament to give it that colour.",
                ],
                tip: "",
                go: Go::None,
                clip: None,
                keywords: "filament colour color ams spool",
            },
            Feature {
                title: "Paint and fill",
                what: "Paint colours straight onto a part with a round brush, or fill a whole area up to its sharp edges.",
                steps: &[
                    "Click Paint in the ribbon and choose a filament.",
                    "Set the brush size; brush over the part. The surface refines itself under the brush.",
                    "Click Fill, then click an area to fill it up to its edges.",
                ],
                tip: "The brush stays inside the edges it starts on. Refine for painting adds detail for very fine work.",
                go: Go::Tool(Tool::Paint),
                clip: Some("paint"),
                keywords: "paint brush fill bucket colour eraser",
            },
            Feature {
                title: "Colour by height",
                what: "Stripes of colour at the heights you choose — easy multi-colour without painting.",
                steps: &[
                    "Select a part.",
                    "Open Colour by height (stripes) in the Inspector.",
                    "Add stripes and choose a filament for each.",
                ],
                tip: "",
                go: Go::None,
                clip: None,
                keywords: "stripes height layers colour change",
            },
        ],
    },
    Section {
        name: "Scans & big prints",
        features: &[
            Feature {
                title: "Import a scan or model",
                what: "Bring in STL, OBJ, PLY, GLB/glTF or 3MF files — with their colours when they have them.",
                steps: &[
                    "File > Import STL / OBJ / PLY / GLB / 3MF… or drag the file onto the window.",
                    "From the MIRACO: export as PLY or OBJ (with its texture) to keep the colour.",
                ],
                tip: "Broken meshes? Edit > Repair selected mesh.",
                go: Go::Import,
                clip: None,
                keywords: "import scan stl obj ply glb gltf 3mf miraco revopoint",
            },
            Feature {
                title: "Big objects shelf",
                what: "Free sample models to try big prints with, and a shelf for your own big scans, textures and all.",
                steps: &[
                    "Click Big objects in the Shapes panel.",
                    "Click a sample to download it — it comes in at full size with Big print open.",
                    "+ Add puts your own scans (even a zip from a museum site) on the shelf.",
                ],
                tip: "",
                go: Go::Library("big"),
                clip: Some("big-objects"),
                keywords: "big objects samples avocado fish lantern bottle shelf",
            },
            Feature {
                title: "Big print — cut into pieces",
                what: "Tidy up a scan, set its final size, and cut it into numbered pieces that fit the H2C, with pins, magnets or a lip joining them.",
                steps: &[
                    "Select the part and open Big print in the Inspector.",
                    "1 Tidy up: remove floating bits, fill holes, Smooth for blocky models, then Tidy up.",
                    "2 Set the size under Size with Keep proportions ticked.",
                    "3 Choose how many pieces each way; slide the orange cuts away from faces and details.",
                    "4 Solid or hollow; 5 Pins, Magnets or Lip; Number the joining faces.",
                    "Cut into pieces, then Print.",
                ],
                tip: "Each joining face is numbered like 3-7: this is piece 3 and it joins piece 7.",
                go: Go::BigPrint,
                clip: Some("big-print"),
                keywords: "big print cut pieces scan large pins magnets lip tidy smooth",
            },
            Feature {
                title: "Hollow skin pieces",
                what: "Print big pieces as a skin instead of solid, using much less filament. Thick walls at the joins hold the pins, magnets or lip.",
                steps: &[
                    "In Big print step 4, choose Hollow skin.",
                    "Set the skin thickness (4 mm is a good start).",
                    "Keep Thick walls at the joins ticked.",
                ],
                tip: "The status line tells you how much plastic it saves.",
                go: Go::BigPrint,
                clip: Some("big-print"),
                keywords: "hollow skin shell wall filament save",
            },
            Feature {
                title: "Colour scans",
                what: "Keeps a scan's colours and boils them down to the few filaments you choose.",
                steps: &[
                    "Import a colour scan (PLY or OBJ with texture, or GLB).",
                    "Open Scan colours in the Inspector.",
                    "Choose how many colours, and which filament prints each one.",
                ],
                tip: "Pick the same filament for two colours to merge them, e.g. a shadow into skin.",
                go: Go::None,
                clip: Some("colour-scan"),
                keywords: "colour scan texture vertex colors palette",
            },
        ],
    },
    Section {
        name: "Printing",
        features: &[
            Feature {
                title: "Print check and fixing problems",
                what: "Looks for anything that won't print well — holes in the mesh, thin walls, overhangs, floating parts, too many colours — then walks you through fixing each one.",
                steps: &[
                    "Click Check in the ribbon (it also runs before every export).",
                    "Click Walk me through fixing these: the view turns to each problem and numbers the spots in pink.",
                    "Read what's wrong and how to fix it, then click a fix button — RoboForge checks again and moves on.",
                    "Or click any problem in the list for the same help.",
                ],
                tip: "Red ones must be fixed; orange ones are worth a look; blue are just for information.",
                go: Go::Check,
                clip: Some("fix-problems"),
                keywords: "check problems errors fix repair walkthrough watertight overhang thin wall",
            },
            Feature {
                title: "Overhangs and supports",
                what: "Shows faces that need support in orange, and roughly where the slicer's supports will go.",
                steps: &[
                    "Click Overhangs in the ribbon.",
                    "Turn or lay the part flat to reduce orange areas.",
                ],
                tip: "Bambu Studio builds the real supports when it slices.",
                go: Go::Overhangs,
                clip: None,
                keywords: "overhang support tree",
            },
            Feature {
                title: "Try it (see moving parts move)",
                what: "See whether a design works before you print it. RoboForge takes the design apart into its separate pieces, finds the joints, and shows how far each part turns, swings or slides and what stops it. It also warns about pieces that sit so close they would print stuck together.",
                steps: &[
                    "Put the parts where they go: gears on their posts, the lid on its box. Print-in-place parts (hinges, chains, spinners) are ready as they are.",
                    "Click Try it in the ribbon.",
                    "Click a part in the Moving parts list, or in the view, to set it moving. Drag the part itself, or the slider, to move it by hand.",
                    "Anything under 'to fix before printing' is coloured pink in the view when you click it.",
                    "Click Back to designing (or press Esc) when you're done.",
                ],
                tip: "Turning one gear turns the gears it meshes with, and turning a crank wheel moves the rod and lever pinned to it, so you can check a gear train or a linkage. File > New from template > Crank and lever is one to try. Try it goes by shapes and gaps only: it can't tell how strong or springy the print will be, and nothing falls under its own weight.",
                go: Go::TryIt,
                clip: Some("try-it"),
                keywords: "try test simulate simulation move moving motion mechanism gear hinge joint swing spin slide works stuck fused clearance gap animate",
            },
            Feature {
                title: "Push toys (legs and wings that move, and a winged unicorn)",
                what: "A toy that stands on four wheels. Push it along and each wheel works a leg, or a flapping wing, through a crank and a rod. The winged unicorn has a head, horn, ears, mane and tail built into its body, legs with hooves, and feathers on its wings. Every one prints as two flat halves that glue back to back, with no supports.",
                steps: &[
                    "File > New from template > Push toy: four legs, legs and wings, or winged unicorn. Plate 1 shows the two halves put together.",
                    "Click Try it, then click a wheel (or drag it) to watch its leg or wing move.",
                    "Plate 2 has every part laid flat to print. For your own version, click Lay the parts flat to print in Try it.",
                    "After printing: push the wheels, rods and legs onto their pins and cap each one. Put a rubber band in each wheel's groove so it grips.",
                    "Glue the two halves back to back, lined up on the two dowels.",
                ],
                tip: "Or ask the AI helper for \"a push toy with wings\" or \"a winged unicorn push toy\". Change the wheel size or the throw to change how far the legs swing.",
                go: Go::Library("Moving"),
                clip: None,
                keywords: "push toy pull toy walking trot legs wings flap wheels unicorn horn mane tail pegasus horse animal automata rolling",
            },
            Feature {
                title: "Step-down gears",
                what: "A set of gears on a base: twist the first one several times and the last one goes round once, slowly. You choose the ratio and RoboForge picks the teeth, spaces the posts and stacks the gears so they mesh.",
                steps: &[
                    "File > New from template > Step-down gears. It is 12 to 1, the same as a clock's minute hand to its hour hand.",
                    "Click Try it, then click the first gear (or drag it) to watch them all turn. Try it says how far each gear goes for one full turn.",
                    "For another ratio, ask the AI helper: \"step-down gears, 60 to 1\". Anything from 1 to 100 works.",
                    "Plate 2 has every part laid flat to print. For your own set, click Lay the parts flat to print in Try it.",
                    "After printing: put each gear on its pin, lowest first, and push a cap on top.",
                ],
                tip: "Count turns with the arrows on the first and last gears. If the gears feel stiff, turn them back and forth a few times to wear them in.",
                go: Go::Library("Moving"),
                clip: None,
                keywords: "gear gears gearbox gear train step down reduction ratio slow speed torque teeth clock hands",
            },
            Feature {
                title: "Clock hands",
                what: "A clock face with an hour hand and a minute hand on one centre, and the gears behind it. Push the minute hand round and the hour hand follows, one hour for each turn. You turn it by hand: it doesn't run by itself yet.",
                steps: &[
                    "File > New from template > Clock hands. The open face lets you see the gears.",
                    "Click Try it, then drag the minute hand round.",
                    "Or ask the AI helper: \"make a clock with a blue face showing 3:30\". A solid face hides the gears.",
                    "Plate 2 has every part laid flat to print, with no supports.",
                    "To put it together: minute gear on the middle pin, side gear on its peg with a cap, then the hour gear over the minute gear's rod, with the flat sides of both lined up.",
                    "Next the face on its four posts with caps, the hour hand, the minute hand, and the last cap. Point both hands at 12 as you push them on.",
                ],
                tip: "The holes in the hands have flat sides so they can't slip round. If a hand is loose, add a drop of glue.",
                go: Go::Library("Moving"),
                clip: None,
                keywords: "clock hands hour minute face dial time gears watch telling time teach",
            },
            Feature {
                title: "Tick-tock tester",
                what: "The part of a clock that keeps time: a pendulum lets a toothed wheel go one tooth for each full swing, and a cup of coins on a thread keeps it going. It has no hands. Print it to see that it ticks before a whole clock is built round it.",
                steps: &[
                    "File > New from template > Tick-tock tester. Plate 2 has every part laid flat to print, with no supports.",
                    "Tie about 1 m of thread through the small hole in the ticking wheel's rim, wind it clockwise round the drum, and tie the weight cup on the end.",
                    "Put the wheel on its pin with a cap. Hang the anchor on the notched post, push the pendulum onto the front of it, and add a cap.",
                    "Fill the pendulum's pockets with coins, then add the cover and the last cap.",
                    "Screw the back plate to the wall by the top hole. Tilt it until the tick and the tock sound even, then add the bottom screw.",
                    "Put about 15 quarters (85 g) in the cup, pull the pendulum about 3 cm to one side and let go. Add weight if it stops.",
                ],
                tip: "Try it can check that nothing catches, but not weight or rubbing. Smooth the anchor's two ends and the wheel's tips if it sticks.",
                go: Go::Library("Moving"),
                clip: None,
                keywords: "tick tock pendulum escapement clock weight swing anchor escape wheel time",
            },
            Feature {
                title: "Mechanism kit (cranks and link bars)",
                what: "Four parts that fit each other, for making things that move: a Crank wheel (a wheel with an off-centre pin), Link bars (rods and levers), Pivot pegs (a pin to turn on) and Push caps (to keep parts on). A turning wheel pushes a link back and forth, which is how toy legs walk and wings flap.",
                steps: &[
                    "File > New from template > Crank and lever shows a wheel rocking a lever, put together on plate 1 (click Try it to watch it) with the same parts laid flat to print on plate 2. Crank and rod is the simpler one.",
                    "To build your own: stand a Pivot peg on your body part and Group the two.",
                    "Put a Crank wheel on the peg and a Link bar on the wheel's pin. Keep the same pin size on every part.",
                    "To rock a lever: pin a second Link bar to another peg, and join it to the first bar with a loose Pivot peg set to hold 8.3 mm (two bars). Put the two bars at different heights so they pass each other.",
                    "Click Try it to check it turns.",
                    "To print, take it apart again: select each part and click Drop to bed, then Edit > Arrange all on plate. Print one Push cap for each pin.",
                ],
                tip: "Holes are made a little bigger than pins using your Fit test result, so parts turn freely. Caps are a snug push fit.",
                go: Go::Library("Moving"),
                clip: None,
                keywords: "mechanism crank wheel link bar rod lever peg pivot pin cap linkage walking legs wings automata toy",
            },
            Feature {
                title: "Print preview",
                what: "Layer-by-layer preview with print time, grams per colour and colour-change estimates, plus Save time tips.",
                steps: &[
                    "Click Preview in the ribbon.",
                    "Drag the layer slider to look through the print.",
                ],
                tip: "",
                go: Go::Preview,
                clip: Some("preview"),
                keywords: "preview layers time grams estimate",
            },
            Feature {
                title: "Print and export",
                what: "Print opens your design in Bambu Studio ready to slice, with the H2C, your colours and painted faces already set. Export saves the file instead.",
                steps: &[
                    "Click ▶ Print at the top right.",
                    "In Bambu Studio, press Slice, then Print.",
                ],
                tip: "Every plate goes over in one project. 3MF, STL and OBJ are in the File menu for other slicers.",
                go: Go::None,
                clip: None,
                keywords: "print export bambu studio slice 3mf stl",
            },
            Feature {
                title: "See-through view",
                what: "Makes every part see-through so you can check holes and hollows inside.",
                steps: &["Click See-through in the ribbon, or press X."],
                tip: "",
                go: Go::SeeThrough,
                clip: None,
                keywords: "xray see through inside",
            },
        ],
    },
    Section {
        name: "Updates",
        features: &[Feature {
            title: "Keeping RoboForge up to date",
            what: "RoboForge checks for a newer version when it starts. A bar offers Update now: it downloads, swaps in the new version and asks you to restart.",
            steps: &[
                "Click Update now on the bar, then Restart now.",
                "Help > Check for updates… looks any time and shows what's new.",
            ],
            tip: "Your designs and settings are kept. Turn the check off in the Help menu.",
            go: Go::Updates,
            clip: None,
            keywords: "update upgrade new version release",
        }],
    },
];

/// Features matching a search, as (section, feature) indices.
pub fn search(q: &str) -> Vec<(usize, usize)> {
    let words: Vec<String> = q
        .to_lowercase()
        .split_whitespace()
        .map(String::from)
        .collect();
    let mut out = vec![];
    for (si, s) in SECTIONS.iter().enumerate() {
        for (fi, f) in s.features.iter().enumerate() {
            let hay = format!(
                "{} {} {} {} {}",
                f.title,
                f.what,
                f.steps.join(" "),
                f.keywords,
                s.name
            )
            .to_lowercase();
            if words.iter().all(|w| hay.contains(w.as_str())) {
                out.push((si, fi));
            }
        }
    }
    out
}

// ------------------------------------------------------------------ clips

const CLIP_BASE: &str =
    "https://raw.githubusercontent.com/robertwrayscode/rust-printforge/main/guide/clips/";

fn clip_cache(name: &str) -> Option<PathBuf> {
    let d = crate::settings::dir()?.join("Guide clips");
    let _ = std::fs::create_dir_all(&d);
    Some(d.join(format!("{name}-{}.webp", env!("CARGO_PKG_VERSION"))))
}

/// The clip's bytes: from the cache, or downloaded (and cached).
pub fn fetch_clip(name: &str) -> Result<Vec<u8>, String> {
    // a local copy next to the source (when run from the repository) wins
    let local = PathBuf::from("guide/clips").join(format!("{name}.webp"));
    if let Ok(b) = std::fs::read(&local) {
        return Ok(b);
    }
    if let Some(p) = clip_cache(name) {
        if let Ok(b) = std::fs::read(&p) {
            return Ok(b);
        }
    }
    let agent = ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut resp = agent
        .get(&format!("{CLIP_BASE}{name}.webp"))
        .header("User-Agent", "RoboForge")
        .call()
        .map_err(|e| format!("Couldn't download the video ({e})."))?;
    if resp.status().as_u16() >= 400 {
        return Err(format!(
            "Couldn't download the video (GitHub answered {}).",
            resp.status().as_u16()
        ));
    }
    let b = resp
        .body_mut()
        .with_config()
        .limit(60 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    if let Some(p) = clip_cache(name) {
        let _ = std::fs::write(p, &b);
    }
    Ok(b)
}

/// Plays an animated WebP a frame at a time, decoding as it goes (so a long clip doesn't sit
/// in memory as hundreds of pictures).
pub struct Player {
    bytes: std::sync::Arc<Vec<u8>>,
    frames: Option<Box<dyn Iterator<Item = image::ImageResult<image::Frame>>>>,
    pub size: [usize; 2],
    pub current: Option<egui::ColorImage>,
    /// when the current frame should give way to the next
    due: f64,
    pub paused: bool,
}

impl Player {
    pub fn new(bytes: Vec<u8>) -> Result<Player, String> {
        let mut p = Player {
            bytes: std::sync::Arc::new(bytes),
            frames: None,
            size: [0, 0],
            current: None,
            due: 0.0,
            paused: false,
        };
        p.restart()?;
        p.advance(0.0);
        if p.current.is_none() {
            return Err("The video couldn't be played.".into());
        }
        Ok(p)
    }

    fn restart(&mut self) -> Result<(), String> {
        use image::AnimationDecoder;
        let cur = std::io::Cursor::new(SharedBytes(self.bytes.clone()));
        let dec = image::codecs::webp::WebPDecoder::new(cur)
            .map_err(|e| format!("The video couldn't be played ({e})."))?;
        self.frames = Some(Box::new(dec.into_frames().into_iter()));
        Ok(())
    }

    /// Move on to the frame for time `now` (seconds). Returns true when the picture changed.
    pub fn advance(&mut self, now: f64) -> bool {
        if self.paused || (self.current.is_some() && now < self.due) {
            return false;
        }
        for _ in 0..2 {
            let next = self.frames.as_mut().and_then(|f| f.next());
            match next {
                Some(Ok(fr)) => {
                    let (n, d) = fr.delay().numer_denom_ms();
                    let delay = if d == 0 {
                        0.1
                    } else {
                        (n as f64 / d as f64 / 1000.0).max(0.02)
                    };
                    let buf = fr.into_buffer();
                    self.size = [buf.width() as usize, buf.height() as usize];
                    self.current = Some(egui::ColorImage::from_rgba_unmultiplied(
                        self.size,
                        buf.as_raw(),
                    ));
                    self.due = now.max(self.due) + delay;
                    if self.due < now {
                        self.due = now + delay;
                    }
                    return true;
                }
                _ => {
                    // end of the clip: start again
                    if self.restart().is_err() {
                        return false;
                    }
                }
            }
        }
        false
    }
}

struct SharedBytes(std::sync::Arc<Vec<u8>>);

impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_by_title_and_keyword() {
        let r = search("lip");
        assert!(
            r.iter()
                .any(|(s, f)| SECTIONS[*s].features[*f].title.starts_with("Big print"))
        );
        let r = search("paint");
        assert!(
            r.iter()
                .any(|(s, f)| SECTIONS[*s].features[*f].title == "Paint and fill")
        );
        assert_eq!(
            search("").len(),
            SECTIONS.iter().map(|s| s.features.len()).sum::<usize>()
        );
    }

    #[test]
    fn plays_an_animated_webp() {
        // two frames, 4 x 2, made with the image crate's own encoder is not available for
        // animation, so this uses a tiny clip made by ffmpeg when present
        let p = std::path::Path::new("guide/clips/basics.webp");
        if let Ok(b) = std::fs::read(p) {
            let mut pl = Player::new(b).unwrap();
            assert!(pl.size[0] > 0);
            let mut changed = 0;
            for i in 1..50 {
                if pl.advance(i as f64 * 0.5) {
                    changed += 1;
                }
            }
            assert!(changed > 10);
        }
    }
}
