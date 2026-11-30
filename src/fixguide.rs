//! Plain-language help for each print-check problem: what it means, how to fix it, and the
//! one-click fixes RoboForge can do for it. Used by the "Fix it" card and the walkthrough.

/// A fix the app can do on the part the problem is about.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// mend holes, flipped and duplicate faces
    Repair,
    /// join the surface with itself, which removes the places it passes through itself
    CleanOverlaps,
    DropToBed,
    CentreOnBed,
    ArrangeAll,
    AutoOrient,
    LayFlat,
    ShowOverhangs,
    SeeThrough,
    /// open Big print for the part (cut it into pieces, or tidy up a heavy scan)
    BigPrint,
    /// group the part with the one it overlaps
    Group,
    Delete,
    /// open Print preview, where Save time merges similar colours
    SaveTime,
    PaintTool,
    PushPull,
}

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Act::Repair => "Repair it",
            Act::CleanOverlaps => "Clean up the overlaps",
            Act::DropToBed => "Drop it onto the plate",
            Act::CentreOnBed => "Move it to the centre",
            Act::ArrangeAll => "Arrange everything on the plate",
            Act::AutoOrient => "Turn it to its best side",
            Act::LayFlat => "Pick a face to lay flat",
            Act::ShowOverhangs => "Show what needs support",
            Act::SeeThrough => "See inside (see-through)",
            Act::BigPrint => "Open Big print",
            Act::Group => "Group them",
            Act::Delete => "Delete it",
            Act::SaveTime => "Open Print preview > Save time",
            Act::PaintTool => "Open the Paint tool",
            Act::PushPull => "Open Push/Pull",
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            Act::Repair => "Closes holes, turns flipped faces the right way and removes duplicates. Ctrl+Z undoes it.",
            Act::CleanOverlaps => "Merges the part with itself so no surface passes through another. Ctrl+Z undoes it.",
            Act::DropToBed => "Lowers it until it sits on the plate.",
            Act::CentreOnBed => "Moves it to the middle of the plate.",
            Act::ArrangeAll => "Spreads every part out on the plate so nothing hangs over the edge.",
            Act::AutoOrient => "Turns it so the most of it sits flat and the least needs support.",
            Act::LayFlat => "Then click the face that should sit on the plate.",
            Act::ShowOverhangs => "Colours the faces that need support orange.",
            Act::SeeThrough => "Makes parts see-through so you can spot problems inside.",
            Act::BigPrint => "Cut it into pieces that fit, or tidy up a scan.",
            Act::Group => "Joins the overlapping parts into one solid.",
            Act::Delete => "Removes it. Ctrl+Z brings it back.",
            Act::SaveTime => "Suggests similar colours to print with one filament.",
            Act::PaintTool => "Brush over the specks with the colour around them.",
            Act::PushPull => "Click a face and drag it out to make that wall thicker.",
        }
    }
}

pub struct Help {
    /// what it means, in a sentence or two
    pub why: &'static str,
    pub steps: &'static [&'static str],
    pub acts: &'static [Act],
}

/// Help for a check problem, by its title.
pub fn help(title: &str) -> Help {
    match title {
        "Walls too thin to print" => Help {
            why: "Some walls are thinner than the 0.4 mm nozzle, so the printer can't lay plastic there: they'd come out missing or full of holes.",
            steps: &[
                "Look at the numbered pink spots in the view. If they're inside the part, see-through is turned on for you.",
                "On a part you designed: make that wall thicker — drag the face out with Push/Pull, or make the part bigger.",
                "On a hollow Big print piece: go back to the original, choose a thicker skin (5 mm) in Big print and cut again.",
                "Specks on a sharp edge or the tip of a point can be ignored: the slicer simply skips them.",
            ],
            acts: &[Act::SeeThrough, Act::PushPull],
        },
        "Thin walls" => Help {
            why: "Some walls are only one or two nozzle widths thick. They'll print, but they'll be fragile and may have gaps.",
            steps: &["Look at the pink areas.", "If they need to be strong, make them thicker with Push/Pull or by making the part bigger.", "If they're just decoration, it's fine to print as they are."],
            acts: &[Act::SeeThrough, Act::PushPull],
        },
        "Tiny thin slivers" => Help {
            why: "A very small area is thinner than the nozzle — usually the tip of a point or a knife edge. The slicer will just leave it out.",
            steps: &["Nothing to do unless that tip matters. If it does, make it a little thicker or rounder."],
            acts: &[Act::SeeThrough],
        },
        "Holes in the surface (not watertight)" | "Non-manifold edges" | "Inconsistent face orientation" | "Inside-out mesh" | "Duplicate faces" | "Zero-area triangles" => Help {
            why: "The surface isn't a clean, closed skin, so the slicer has to guess what's inside. Imported files and scans are the usual cause.",
            steps: &["Click Repair it — that fixes most of these in one go.", "Run the check again. If it's still there, try Big print > Tidy up (Fill holes) on a scan, or re-export it from the program it came from."],
            acts: &[Act::Repair, Act::BigPrint],
        },
        "Self-intersecting surface" => Help {
            why: "Parts of the surface pass through each other. Slicers usually cope, but it can leave odd gaps or extra walls.",
            steps: &["Click Clean up the overlaps to merge the part with itself.", "If it was made of several shapes, grouping them does the same."],
            acts: &[Act::CleanOverlaps, Act::Repair],
        },
        "Floating above the build plate" | "Stack is floating above the build plate" => Help {
            why: "It isn't touching the plate, so the first layer would be printed in mid-air.",
            steps: &["Click Drop it onto the plate (or press D)."],
            acts: &[Act::DropToBed],
        },
        "Part floating in mid-air" => Help {
            why: "One piece of this part isn't connected to anything below it, so it would start in mid-air.",
            steps: &["Look at the pink piece.", "Move it down so it touches the rest, or connect it with another shape and Group.", "Or leave it and turn on supports in Bambu Studio."],
            acts: &[Act::ShowOverhangs, Act::SeeThrough],
        },
        "Below the build plate" => Help {
            why: "Part of it goes under the plate, and that part will be cut off.",
            steps: &["If you didn't mean that, click Drop it onto the plate."],
            acts: &[Act::DropToBed],
        },
        "Outside the print area" => Help {
            why: "Part of it hangs past the edge of the area the printer can reach.",
            steps: &["Click Move it to the centre, or Arrange everything on the plate.", "If it's simply too big, make it smaller or cut it into pieces with Big print."],
            acts: &[Act::CentreOnBed, Act::ArrangeAll, Act::BigPrint],
        },
        "Too tall" => Help {
            why: "It's taller than the printer can print.",
            steps: &["Lay it down: Turn it to its best side, or pick a face to lay flat.", "Or cut it into pieces that fit with Big print.", "Or make it smaller under Size."],
            acts: &[Act::AutoOrient, Act::BigPrint],
        },
        "No flat base" | "Small contact with the plate" | "Tall and narrow" => Help {
            why: "Only a little of it touches the plate, so it may wobble or come loose while printing.",
            steps: &["Turn it to its best side, or pick a flat face to lay on the plate.", "If it has to stand this way, add a brim in Bambu Studio (Others > Brim)."],
            acts: &[Act::AutoOrient, Act::LayFlat],
        },
        "Steep overhangs" | "Unsupported starting points" | "Flat downward faces (bridges)" => Help {
            why: "Some faces hang out over nothing. They need supports underneath, or they'll droop.",
            steps: &["Click Show what needs support to see the orange areas.", "Try Turn it to its best side — it often cuts the support needed.", "Otherwise leave it: Bambu Studio adds supports when you print (tree supports work well)."],
            acts: &[Act::ShowOverhangs, Act::AutoOrient],
        },
        "Separate objects overlap" => Help {
            why: "Two parts overlap without being grouped, so the slicer won't know which one wins where they meet.",
            steps: &["Click Group them to join them into one solid (each keeps its colour).", "Or move them apart if they shouldn't touch."],
            acts: &[Act::Group],
        },
        "Hole isn't cutting anything" => Help {
            why: "A hole only cuts when it's grouped with the solid it should cut. On its own it's left out.",
            steps: &["Select the hole and the part it should cut (Shift-click both), then press Group."],
            acts: &[],
        },
        "Too many colours" | "More colours than hotends" => Help {
            why: "More filaments are used than the printer holds at once, so it has to swap and purge more.",
            steps: &["Open Print preview and use Save time: it suggests similar colours to print with one filament."],
            acts: &[Act::SaveTime],
        },
        "Tiny colour specks" => Help {
            why: "Some colour patches are too small to show, and each one adds filament swaps.",
            steps: &["Paint over them with the colour around them, or use the eraser.", "On a colour scan, choose fewer colours under Scan colours."],
            acts: &[Act::PaintTool],
        },
        "Very heavy mesh" | "Detailed checks skipped" => Help {
            why: "The part has so many triangles that slicing will be slow, and some checks were skipped.",
            steps: &["Open Big print and use Tidy up with Detail set lower to reduce the triangles."],
            acts: &[Act::BigPrint],
        },
        "Empty object" | "Nothing to print" => Help {
            why: "There's nothing solid to print here — a hole may have cut everything away.",
            steps: &["Delete it, or Ungroup it to get the shapes back."],
            acts: &[Act::Delete],
        },
        "Too small to print" | "Thinner than one layer" | "Very small model" => Help {
            why: "It's too small for the nozzle to make. The units may be off (inches or metres).",
            steps: &["Make it bigger under Size, with Keep proportions ticked."],
            acts: &[],
        },
        "Sealed internal cavity" => Help {
            why: "There's an empty space sealed inside. It prints hollow, which is fine unless you wanted it solid.",
            steps: &["Nothing to do unless you need it solid or want to drain it."],
            acts: &[Act::SeeThrough],
        },
        _ => Help { why: "", steps: &[], acts: &[] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_check_problem_has_help() {
        // every title the print check can report
        let src = include_str!("check.rs");
        let mut missing = vec![];
        for part in src.split("push(&mut r, ").skip(1) {
            // push(&mut r, <severity>, <object>, "<title>", ...
            if let Some(q) = part.find('"') {
                let rest = &part[q + 1..];
                let title = &rest[..rest.find('"').unwrap()];
                let h = help(title);
                if h.why.is_empty() && !["Hidden object not exported", "Stacked on another part", "Boolean operation problem", "Mixed materials"].contains(&title) {
                    missing.push(title.to_string());
                }
            }
        }
        assert!(missing.is_empty(), "no help for {missing:?}");
    }
}
