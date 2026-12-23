//! AI helper: describe what you want, an AI model (local or cloud) writes a plan made of
//! RoboForge building blocks, and RoboForge builds it.
//!
//! The model never makes triangles itself. It returns JSON "actions" (add a shape with a
//! size/position/colour/settings, change or delete a part, group parts). RoboForge
//! validates and applies them, so whatever comes back is clean and printable.

use crate::scene::{Document, Filament, Kind, Object};
use crate::shapes::{Shape, LIBRARY};
use glam::DVec3;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    /// llama.cpp server, Ollama, LM Studio, vLLM, OpenAI…
    OpenAi,
    /// Anthropic's Claude API
    Anthropic,
}

#[derive(Clone, Debug)]
pub struct AiSettings {
    pub provider: Provider,
    pub url: String,
    pub model: String,
    pub key: String,
}

impl AiSettings {
    pub fn load() -> Self {
        let g = |k: &str, d: &str| crate::settings::get(k).first().cloned().unwrap_or_else(|| d.to_string());
        let provider = if g("ai_provider", "openai") == "anthropic" { Provider::Anthropic } else { Provider::OpenAi };
        Self { provider, url: g("ai_url", "http://localhost:8080/v1"), model: g("ai_model", ""), key: g("ai_key", "") }
    }
    pub fn save(&self) {
        let s = |k: &str, v: &str| crate::settings::set(k, &[v.to_string()]);
        s("ai_provider", if self.provider == Provider::Anthropic { "anthropic" } else { "openai" });
        s("ai_url", &self.url);
        s("ai_model", &self.model);
        s("ai_key", &self.key);
    }
}

#[derive(Clone, Debug)]
pub struct Msg {
    pub user: bool,
    pub text: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(600))).http_status_as_error(false).build().new_agent()
}

/// Send a chat and return the model's text reply.
pub fn chat(s: &AiSettings, system: &str, history: &[Msg]) -> Result<String, String> {
    let msgs: Vec<Value> = history.iter().map(|m| json!({"role": if m.user {"user"} else {"assistant"}, "content": m.text})).collect();
    let a = agent();
    match s.provider {
        Provider::OpenAi => {
            let mut all = vec![json!({"role": "system", "content": system})];
            all.extend(msgs);
            let mut body = json!({"messages": all, "temperature": 0.2, "max_tokens": 6000, "stream": false});
            if !s.model.trim().is_empty() {
                body["model"] = json!(s.model.trim());
            }
            let url = format!("{}/chat/completions", s.url.trim().trim_end_matches('/'));
            let mut req = a.post(&url).header("Content-Type", "application/json");
            if !s.key.trim().is_empty() {
                req = req.header("Authorization", &format!("Bearer {}", s.key.trim()));
            }
            let mut resp = req.send_json(&body).map_err(|e| friendly(&e.to_string(), &s.url))?;
            let status = resp.status();
            let v: Value = resp.body_mut().read_json().map_err(|e| format!("Unexpected reply from the AI ({status}): {e}"))?;
            if !status.is_success() {
                return Err(format!("The AI server said {status}: {}", v["error"]["message"].as_str().or(v["error"].as_str()).unwrap_or(&v.to_string())));
            }
            let msg = &v["choices"][0]["message"];
            let text = msg["content"].as_str().unwrap_or("").to_string();
            if text.trim().is_empty() {
                return Err("The AI sent an empty answer (it may have run out of room while thinking). Try again or use a shorter request.".into());
            }
            Ok(text)
        }
        Provider::Anthropic => {
            let model = if s.model.trim().is_empty() { "claude-sonnet-5-5" } else { s.model.trim() };
            let body = json!({"model": model, "max_tokens": 6000, "system": system, "messages": msgs, "temperature": 0.2});
            let base = if s.url.contains("anthropic.com") { s.url.trim().trim_end_matches('/').to_string() } else { "https://api.anthropic.com/v1".into() };
            let mut resp = a
                .post(&format!("{base}/messages"))
                .header("x-api-key", s.key.trim())
                .header("anthropic-version", "2023-06-01")
                .header("Content-Type", "application/json")
                .send_json(&body)
                .map_err(|e| friendly(&e.to_string(), &base))?;
            let status = resp.status();
            let v: Value = resp.body_mut().read_json().map_err(|e| format!("Unexpected reply ({status}): {e}"))?;
            if !status.is_success() {
                return Err(format!("Claude API said {status}: {}", v["error"]["message"].as_str().unwrap_or(&v.to_string())));
            }
            Ok(v["content"].as_array().map(|c| c.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("")).unwrap_or_default())
        }
    }
}

fn friendly(e: &str, url: &str) -> String {
    if e.contains("onnect") || e.contains("refused") || e.contains("resolve") || e.contains("dns") {
        format!("Couldn't reach the AI at {url}. Is the model server running, and is the address right? ({e})")
    } else if e.contains("imeout") {
        "The AI took too long to answer (10 minutes).".into()
    } else {
        format!("Couldn't talk to the AI: {e}")
    }
}

/// Quick connection test: list models (OpenAI-style) or send a tiny message.
pub fn test(s: &AiSettings) -> Result<String, String> {
    if s.provider == Provider::OpenAi {
        let url = format!("{}/models", s.url.trim().trim_end_matches('/'));
        let mut req = agent().get(&url);
        if !s.key.trim().is_empty() {
            req = req.header("Authorization", &format!("Bearer {}", s.key.trim()));
        }
        if let Ok(mut r) = req.call() {
            if r.status().is_success() {
                if let Ok(v) = r.body_mut().read_json::<Value>() {
                    let names: Vec<String> = v["data"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).take(8).collect();
                    if !names.is_empty() {
                        return Ok(format!("Connected. Models: {}", names.join(", ")));
                    }
                }
            }
        }
    }
    let r = chat(s, "Reply with the single word OK.", &[Msg { user: true, text: "ping".into() }])?;
    Ok(format!("Connected. The AI replied: {}", r.trim().chars().take(60).collect::<String>()))
}

// ------------------------------------------------------------------ prompt

pub fn system_prompt(doc: &Document, selected: &[u64]) -> String {
    let mut shapes = String::new();
    for info in LIBRARY {
        let s = (info.shape)();
        let params = serde_json::to_value(&s).ok().and_then(|v| v.as_object().and_then(|o| o.values().next().cloned())).filter(|p| p.is_object()).map(|p| p.to_string()).unwrap_or_else(|| "{}".into());
        let d = info.default_size;
        shapes.push_str(&format!("- \"{}\" ({}) default size [{}, {}, {}] params {}\n", info.name, info.category, d[0], d[1], d[2], params));
    }
    let fils: Vec<String> = doc.filaments.iter().enumerate().map(|(i, f)| format!("{i}: {} {}", f.name, f.hex())).collect();
    let mut scene = String::new();
    for o in &doc.objects {
        let kind = match &o.kind {
            Kind::Shape(s @ Shape::Sketch { .. }) => s.label().to_string(),
            Kind::Shape(s) => {
                let p = serde_json::to_value(s).ok().and_then(|v| v.as_object().and_then(|o| o.values().next().cloned())).filter(|p| p.is_object()).map(|p| format!(" params {p}")).unwrap_or_default();
                format!("{}{p}", s.label())
            }
            Kind::Mesh(_) => "imported mesh".into(),
            Kind::Group { .. } => "group".into(),
        };
        scene.push_str(&format!(
            "- id {} \"{}\" ({kind}) size [{:.1}, {:.1}, {:.1}] pos [{:.1}, {:.1}, {:.1}] rot [{:.0}, {:.0}, {:.0}] colour {} {}{}\n",
            o.id, o.name, o.size.x, o.size.y, o.size.z, o.pos.x, o.pos.y, o.pos.z, o.rot.x, o.rot.y, o.rot.z, o.color,
            if o.hole { "HOLE" } else { "" },
            if selected.contains(&o.id) { " SELECTED" } else { "" }
        ));
    }
    if scene.is_empty() {
        scene = "(empty)\n".into();
    }
    format!(
        r#"You are the design assistant inside RoboForge, a Tinkercad-style 3D design program for a Bambu Lab H2C multi-colour 3D printer. You build designs from RoboForge's building blocks. You do NOT write meshes or code.

Answer with ONE JSON object and nothing else:
{{"say": "one or two friendly sentences for the user", "actions": [ ... ]}}

Actions:
- {{"op":"add","id":"a1","shape":"<shape name>","name":"Lid","size":[W,D,H],"pos":[x,y,z],"rot":[rx,ry,rz],"color":<filament number or name>,"hole":false,"params":{{...}}}}
- {{"op":"modify","target":<object id or your new id>,"size":[...],"pos":[...],"rot":[...],"color":..,"hole":..,"name":"..","params":{{...}}}}  (only include what changes)
- {{"op":"delete","target":<object id>}}
- {{"op":"group","targets":[ids...],"name":"..."}}  (merges them into one part; HOLE parts cut away from solid parts in the same group)

Rules:
- Units are millimetres. size = [width X, depth Y, height Z] of the part's bounding box.
- Directions as the user sees the plate: LEFT = -X, RIGHT = +X, FRONT (towards the user) = -Y, BACK = +Y, UP = +Z.
  A part's edges: left x - W/2, right x + W/2, front y - D/2, back y + D/2, top z + H.
  Example: to stand a 30 mm cup against the outside of the LEFT wall of a tray centred at x=0 that is 120 wide, put the cup at x = -60 - 15 = -75 (same y as the tray).
  To put a feature INSIDE a part along its back edge, keep it within the part: y = back - (feature depth)/2.
- Before answering, check every part: is it where the user said (left/right/front/back/on top), touching what it should touch, and not sticking out where it shouldn't?
- Parts that come apart (lids, jar caps, separate pieces) go BESIDE what they fit, on the plate (z = 0), at least 10 mm apart — never stacked on top and never in the same group. (The one exception is a "mechanism" action, below, which is put together on purpose.) Decorations like raised text that belong to the lid sit on the lid and may be grouped with the lid only.
- Only group parts that must become one solid piece (or holes with what they cut).
- pos is the CENTRE OF THE BOTTOM of the part. z=0 means sitting on the print plate. To put B on top of A: B.z = A.z + A.height.
- rot is in degrees around X, Y, Z (applied in that order). Usually [0,0,0].
- To cut a hole or pocket: add a shape with "hole":true overlapping the solid, then group them. Holes should poke slightly out of the surface (0.5 mm) so the cut is clean.
- Text: shape "Text" with params {{"text":"ABC"}}; size is the size of the whole text block. Raised text sits on a surface (z = top of that surface), about 1-2 mm tall.
- Make parts touch or overlap slightly (0.1 mm) when they must join; keep separate parts at least 5 mm apart.
- The build plate is 300 x 320 mm and 325 mm tall; centre is [0,0].
- Walls at least 1.2 mm, small details at least 0.8 mm. Prefer flat bottoms; avoid overhangs steeper than 45°.
- Use the ready-made parts (hinges, bolts, gears, jars, hooks…) when they fit the request, and set their params.
- Use existing object ids from the scene when changing what is already there. Your own new parts get ids you choose (like "a1").
- If the request is unclear, make a sensible choice and mention it in "say".

Moving mechanisms:
- For anything that should MOVE when a wheel is turned (a waving arm, a flapping wing, a nodding head, a kicking or rocking leg, a seesaw), use ONE action. RoboForge then puts a whole working mechanism together with every pin lined up with its hole:
  {{"op":"mechanism","id":"m1","kind":"crank_lever","pos":[x,y],"wheel":40,"throw":12,"rod":40,"lever":40,"style":"rocker","colors":{{"base":1,"wheel":2,"rod":3,"lever":4}}}}
  wheel = wheel diameter. throw = how far the crank pin is from the middle of the wheel: a bigger throw gives a bigger movement, but it must be well under both rod and lever. rod = rod length. lever = distance from the lever's pivot to where the rod pushes it.
  style "rocker": the lever is pinned at one end and rocks. "arm": pinned at one end and pushed in the middle, so its far end swings twice as far (use this for arms, wings and legs). "seesaw": pinned in the middle, so the far end goes the opposite way.
  It makes a flat base with the wheel, rod and lever on it, put together the way it works, not laid out for printing. pos is the middle of the base. All sizes are in mm; leave out any you don't care about.
  Later actions in the same answer can refer to its parts as "m1.base", "m1.wheel", "m1.rod" and "m1.lever" (to rename or recolour them).
- For a TOY THAT ROLLS ALONG and moves its legs or wings as it goes (a push toy, a pull-along animal, a walking or trotting creature, something with flapping wings on wheels), use:
  {{"op":"mechanism","id":"t1","kind":"push_toy","pos":[x,y],"wheel":50,"throw":10,"rear":"leg","colors":{{"body":0,"wheel":1,"rod":3,"leg":2}}}}
  It stands on four wheels. Each front wheel swings a front leg as it rolls. "rear":"leg" gives back legs too (four legs that trot); "rear":"wing" gives a flapping wing on each side instead of back legs. wheel = wheel diameter (40 to 80); throw = how far the legs and wings are swung (8 to about a quarter of the wheel).
  RoboForge makes it as two flat halves (left and right), put together, which the user glues back to back. Its body halves can be referred to as "t1.body_left" and "t1.body_right".
  For a UNICORN push toy (a winged unicorn, a pegasus with a horn, a unicorn on wheels) add "look":"unicorn". RoboForge then shapes both body halves like a unicorn, with a head, horn, ears, mane and tail built in, and gives it legs with hooves and feathered wings that flap:
  {{"op":"mechanism","id":"t1","kind":"push_toy","look":"unicorn","rear":"wing","colors":{{"body":0,"wheel":1,"rod":0,"leg":3,"wing":2,"mane":3,"horn":4}}}}
  "mane" colours the mane and the tail; "horn" colours the horn and the hooves. Its wheels can be 44 to 52 mm; leave out "wheel" and "throw" unless the user asks for a size, and leave out "pos" (it fills most of the plate). Never add your own head, horn, mane, tail, legs or wings to it: they are already there.
  Any other horse, dog, dragon or bird "that walks" or "that flaps" is the plain toy: use "rear":"wing" when it has wings. You cannot sculpt those animals' shapes; say so briefly in "say" and offer to add simple decorations (a head, a tail) grouped onto the body halves afterwards.
- For GEARS (a step-down or reduction gear set, a gearbox, "make it turn slower", a speed-up gear set) use:
  {{"op":"mechanism","id":"g1","kind":"gears","ratio":12,"colors":{{"base":5,"first":2,"middle":3,"last":4,"arrow":0}}}}
  ratio = how many turns of the first gear make one turn of the last (1 to 100). RoboForge picks the tooth counts, spaces the posts and stacks the gears. The first gear is tall, to twist with the fingers; the last has an arrow so turns can be counted. Common ones: 12 = a clock's minute hand to its hour hand; 60 = seconds to minutes.
  Optional: "tooth" = tooth size, 1 to 3 (bigger is chunkier; 1.5 is normal). Leave out "pos": gears can fill most of the plate. Its parts are "g1.base", "g1.first", "g1.last", and "g1.gear2", "g1.gear3" for those between.
- For a CLOCK or CLOCK HANDS use:
  {{"op":"mechanism","id":"k1","kind":"clock_hands","time":"10:10","face":"open","colors":{{"base":3,"gears":4,"face":0,"numbers":1,"hands":2,"caps":1}}}}
  A clock face with an hour hand and a minute hand on one centre and the 12 to 1 gears behind it. Pushing the minute hand round moves the hour hand. "face":"open" shows the gears, "solid" hides them. Optional: "size" = across the face, 150 to 170 mm. Leave out "pos". Its parts are "k1.base", "k1.face", "k1.hour_hand", "k1.minute_hand", "k1.minute_gear", "k1.side_gear", "k1.hour_gear".
  It is turned by hand. RoboForge can't make a clock that runs by itself yet (that needs a weight or spring and a ticking part): if asked for a working clock, build this, say so plainly, and mention the tick-tock tester below.
- For something that TICKS (a pendulum, an escapement, the ticking part of a clock) use:
  {{"op":"mechanism","id":"p1","kind":"ticker","colors":{{"back":3,"wheel":4,"anchor":2,"pendulum":0,"caps":1,"cup":5}}}}
  A wall-hung tester: a swinging pendulum lets a ticking wheel go one tooth at a time, driven by a cup of coins on a thread. It has no hands, and it hasn't been proved in print yet: say that. Leave out "pos". Its parts are "p1.back", "p1.wheel", "p1.anchor", "p1.pendulum", "p1.cover", "p1.cup". Its size can't be changed.
- Never add "Step gear", "Clock face", "Clock hand", "Clock pendulum", "Crank wheel", "Link bar", "Pivot peg" or "Push cap" yourself. Their pins and holes must line up exactly and sit at the right heights, and only the mechanism action gets that right.
- To decorate a moving part (a hand on the arm, a feather on the wing): the scene list below shows where a mechanism's parts ended up once it exists. Add a shape that overlaps the Lever slightly and sits on top of it, then group the two. Keep decorations clear of the other moving parts.
- When you add a mechanism, say in "say" that Try it will show it moving, and that before printing the parts must be laid flat: select them, Drop to bed, then Edit > Arrange all on plate.

Shapes (name, category, default size, settings you may set in params):
{shapes}
Filaments (use the number):
{fils}

Current scene ("SELECTED" = what the user has selected; "this", "it" or "the selected part" usually means those):
{scene}"#,
        fils = fils.join("\n")
    )
}

// ------------------------------------------------------------------ apply

/// Pull the JSON object out of a reply (models sometimes add thinking or ``` fences).
pub fn extract_json(text: &str) -> Option<Value> {
    let mut t = text.to_string();
    while let (Some(a), Some(b)) = (t.find("<think>"), t.find("</think>")) {
        if b < a {
            break;
        }
        t.replace_range(a..b + 8, "");
    }
    if let Ok(v) = serde_json::from_str::<Value>(t.trim()) {
        return Some(v);
    }
    // try every '{' from the first, matched to the last '}'
    let end = t.rfind('}')?;
    for (i, _) in t.match_indices('{') {
        if i < end {
            if let Ok(v) = serde_json::from_str::<Value>(&t[i..=end]) {
                if v.get("actions").is_some() || v.get("say").is_some() {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn vec3(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some(DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?))
}

fn colour(v: &Value, fils: &[Filament]) -> Option<u8> {
    if let Some(n) = v.as_u64() {
        return (n < fils.len() as u64).then_some(n as u8);
    }
    let s = v.as_str()?.trim();
    if let Ok(n) = s.parse::<u8>() {
        return ((n as usize) < fils.len()).then_some(n);
    }
    if let Some(i) = fils.iter().position(|f| f.name.eq_ignore_ascii_case(s)) {
        return Some(i as u8);
    }
    let rgb = crate::materials::parse_hex(s).or_else(|| named_rgb(s))?;
    let d = |c: [u8; 3]| (0..3).map(|k| (c[k] as f64 - rgb[k] as f64).powi(2)).sum::<f64>();
    (0..fils.len()).min_by(|&a, &b| d(fils[a].color).total_cmp(&d(fils[b].color))).map(|i| i as u8)
}

/// A time on a clock: "10:10", "3:05 pm".
fn clock_time(s: &str) -> Option<(u32, u32)> {
    let s = s.to_ascii_lowercase().replace("am", "").replace("pm", "");
    let (h, m) = s.trim().split_once(':')?;
    let (h, m) = (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?);
    (h <= 24 && m <= 59).then_some((h % 12, m))
}

/// A gear ratio: 12, "12", "12:1", "12 to 1" or "1:12".
fn ratio(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let s = v.as_str()?.to_ascii_lowercase().replace("to", ":").replace('/', ":");
    let n: Vec<f64> = s.split(':').map(|p| p.trim().parse::<f64>()).collect::<Result<_, _>>().ok()?;
    match n[..] {
        [a] => Some(a),
        [a, b] if b != 0.0 => Some(a / b),
        _ => None,
    }
}

fn named_rgb(s: &str) -> Option<[u8; 3]> {
    Some(match s.to_ascii_lowercase().as_str() {
        "white" => [240, 240, 240],
        "black" => [20, 20, 20],
        "red" => [200, 30, 30],
        "blue" => [20, 80, 200],
        "green" => [30, 160, 70],
        "yellow" => [245, 200, 20],
        "orange" => [240, 120, 20],
        "purple" => [120, 40, 170],
        "pink" => [240, 120, 170],
        "grey" | "gray" => [128, 128, 128],
        "brown" => [110, 70, 40],
        _ => return None,
    })
}

/// Make a library shape by name and apply `params` on top of its defaults.
fn make_shape(name: &str, params: Option<&Value>) -> Result<(Shape, DVec3), String> {
    let info = LIBRARY
        .iter()
        .find(|i| i.name.eq_ignore_ascii_case(name))
        .or_else(|| LIBRARY.iter().find(|i| i.name.to_ascii_lowercase().replace(' ', "") == name.to_ascii_lowercase().replace([' ', '_', '-'], "")))
        .ok_or_else(|| format!("unknown shape \"{name}\""))?;
    let mut shape = (info.shape)();
    if let Some(g) = crate::settings::fit_gap() {
        shape.apply_fit(g);
    }
    if let Some(p) = params.and_then(|p| p.as_object()) {
        if let Ok(mut v) = serde_json::to_value(&shape) {
            if let Some(inner) = v.as_object_mut().and_then(|o| o.values_mut().next()).and_then(|i| i.as_object_mut()) {
                for (k, val) in p {
                    if inner.contains_key(k) {
                        inner.insert(k.clone(), val.clone());
                    }
                }
                if let Ok(s) = serde_json::from_value::<Shape>(v) {
                    shape = s;
                }
            }
        }
    }
    let size = shape.natural_size().unwrap_or(DVec3::from(info.default_size));
    Ok((shape, size))
}

pub struct Applied {
    pub say: String,
    pub changed: Vec<u64>,
    pub problems: Vec<String>,
    /// what RoboForge worked out for itself along the way (shown to the user)
    pub notes: Vec<String>,
    /// how many mechanisms were put together (worth a Try it afterwards)
    pub mechanisms: usize,
}

/// Apply a plan to the document. Returns what to tell the user.
pub fn apply(plan: &Value, doc: &mut Document, cache: &mut crate::scene::MeshCache) -> Applied {
    let say = plan["say"].as_str().unwrap_or("").to_string();
    let mut ids: std::collections::HashMap<String, u64> = Default::default();
    let mut changed = vec![];
    let mut problems = vec![];
    let mut notes = vec![];
    let mut mechanisms = 0;
    let resolve = |v: &Value, ids: &std::collections::HashMap<String, u64>| -> Option<u64> {
        if let Some(n) = v.as_u64() {
            return Some(n);
        }
        let s = v.as_str()?;
        ids.get(s).copied().or_else(|| s.parse().ok())
    };
    for a in plan["actions"].as_array().into_iter().flatten() {
        match a["op"].as_str().unwrap_or("") {
            "add" => {
                let name = a["shape"].as_str().unwrap_or("Box");
                match make_shape(name, a.get("params")) {
                    Ok((shape, natural)) => {
                        let natural_sized = shape.natural_size().is_some();
                        let size = vec3(&a["size"]).filter(|s| s.min_element() > 0.05 && !natural_sized).unwrap_or(natural);
                        let id = doc.alloc_id();
                        let label = a["name"].as_str().map(String::from).unwrap_or_else(|| shape.label().to_string());
                        let mut o = Object::new(id, &label, Kind::Shape(shape), size.min(DVec3::splat(400.0)));
                        o.pos = vec3(&a["pos"]).unwrap_or(DVec3::ZERO);
                        o.rot = vec3(&a["rot"]).unwrap_or(DVec3::ZERO);
                        o.hole = a["hole"].as_bool().unwrap_or(false);
                        o.color = colour(&a["color"], &doc.filaments).unwrap_or(0);
                        doc.objects.push(o);
                        if let Some(k) = a["id"].as_str() {
                            ids.insert(k.to_string(), id);
                        }
                        changed.push(id);
                    }
                    Err(e) => problems.push(e),
                }
            }
            "modify" => {
                let Some(id) = resolve(&a["target"], &ids) else {
                    problems.push("a change pointed at no part".into());
                    continue;
                };
                let fils = doc.filaments.clone();
                let Some(o) = doc.find_mut(id) else {
                    problems.push(format!("no part with id {id}"));
                    continue;
                };
                if let Some(p) = a.get("params").filter(|p| p.is_object()) {
                    if let Kind::Shape(s) = &o.kind {
                        if let Ok(mut v) = serde_json::to_value(s) {
                            if let Some(inner) = v.as_object_mut().and_then(|o| o.values_mut().next()).and_then(|i| i.as_object_mut()) {
                                for (k, val) in p.as_object().unwrap() {
                                    if inner.contains_key(k) {
                                        inner.insert(k.clone(), val.clone());
                                    }
                                }
                            }
                            if let Ok(ns) = serde_json::from_value::<Shape>(v) {
                                if let Some(n) = ns.natural_size() {
                                    o.size = n;
                                }
                                o.kind = Kind::Shape(ns);
                            }
                        }
                    }
                }
                if let Some(s) = vec3(&a["size"]).filter(|s| s.min_element() > 0.05) {
                    o.size = s;
                }
                if let Some(p) = vec3(&a["pos"]) {
                    o.pos = p;
                }
                if let Some(r) = vec3(&a["rot"]) {
                    o.rot = r;
                }
                if let Some(h) = a["hole"].as_bool() {
                    o.hole = h;
                }
                if let Some(c) = colour(&a["color"], &fils) {
                    o.color = c;
                    o.paint = None;
                }
                if let Some(n) = a["name"].as_str() {
                    o.name = n.into();
                }
                changed.push(id);
            }
            "delete" => {
                if let Some(id) = resolve(&a["target"], &ids) {
                    doc.objects.retain(|o| o.id != id);
                    changed.retain(|&c| c != id);
                }
            }
            "group" => {
                let t: Vec<u64> = a["targets"].as_array().into_iter().flatten().filter_map(|v| resolve(v, &ids)).filter(|id| doc.find(*id).is_some()).collect();
                if t.len() >= 2 {
                    if let Some(g) = doc.group(&t, cache) {
                        if let Some(n) = a["name"].as_str() {
                            if let Some(o) = doc.find_mut(g) {
                                o.name = n.into();
                            }
                        }
                        changed.retain(|c| !t.contains(c));
                        changed.push(g);
                        if let Some(k) = a["id"].as_str() {
                            ids.insert(k.to_string(), g);
                        }
                    }
                }
            }
            "mechanism" if matches!(a["kind"].as_str().unwrap_or("").to_ascii_lowercase().replace([' ', '-'], "_").as_str(), "push_toy" | "toy" | "walker" | "pull_toy" | "unicorn" | "winged_unicorn" | "unicorn_push_toy" | "winged_unicorn_push_toy") => {
                use crate::mechanism::{Look, PushToy, Rear};
                let says_unicorn = |k: &str| a[k].as_str().unwrap_or("").to_ascii_lowercase().contains("unicorn");
                let mut spec = if says_unicorn("look") || says_unicorn("kind") { PushToy::unicorn() } else { PushToy::default() };
                let num = |k: &str, d: f64| a[k].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(d);
                spec.wheel = num("wheel", spec.wheel);
                spec.throw = num("throw", spec.throw);
                spec.pin = num("pin", spec.pin);
                if a["rear"].as_str().unwrap_or("").to_ascii_lowercase().starts_with("wing") || a["wings"].as_bool() == Some(true) {
                    spec.rear = Rear::Wing;
                } else if a["rear"].as_str().unwrap_or("").eq_ignore_ascii_case("leg") {
                    spec.rear = Rear::Leg;
                }
                if let Some(p) = a["pos"].as_array().filter(|p| p.len() >= 2) {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                        spec.at = glam::DVec2::new(x, y);
                    }
                }
                for (k, keys) in [["body", "base"], ["wheel", "wheels"], ["rod", "rods"], ["leg", "legs"], ["caps", "cap"], ["peg", "pegs"]].iter().enumerate() {
                    if let Some(c) = keys.iter().find_map(|key| colour(&a["colors"][*key], &doc.filaments)) {
                        spec.colors[k] = c;
                    }
                }
                if spec.look == Look::Unicorn {
                    // its legs and wings have a colour each
                    let pick = |keys: [&str; 2]| keys.iter().find_map(|key| colour(&a["colors"][*key], &doc.filaments));
                    spec.trim[3] = pick(["leg", "legs"]).unwrap_or(spec.trim[3]);
                    spec.colors[3] = pick(["wing", "wings"]).unwrap_or(PushToy::unicorn().colors[3]);
                }
                for (k, keys) in [["mane", "tail"], ["horn", "horn"], ["eye", "eyes"]].iter().enumerate() {
                    if let Some(c) = keys.iter().find_map(|key| colour(&a["colors"][*key], &doc.filaments)) {
                        spec.trim[k] = c;
                    }
                }
                match spec.build(doc, cache) {
                    Ok(b) => {
                        if let Some(k) = a["id"].as_str() {
                            ids.insert(format!("{k}.body_left"), b.bodies[0]);
                            ids.insert(format!("{k}.body_right"), b.bodies[1]);
                        }
                        changed.extend(b.bodies);
                        changed.extend(&b.wheels);
                        changed.extend(&b.rods);
                        changed.extend(&b.levers);
                        changed.extend(&b.small);
                        notes.extend(b.notes);
                        let wings = b.wing_swing.map(|w| format!(" and the wings flap through about {w:.0}°")).unwrap_or_default();
                        notes.push(format!("Standing up it is about {:.0} mm long and {:.0} mm tall. The legs swing through about {:.0}°{wings}.", b.length, b.height, b.leg_swing));
                        notes.push("It is in two halves, lying flat with their outer faces up. To print: open Try it and click \"Lay the parts flat to print\". To build: push the parts onto their pins, put a rubber band round each wheel, then glue the two halves back to back on the two dowels.".into());
                        if spec.look == Look::Unicorn {
                            notes.push("The head, horn, ears, mane and tail are part of both halves, so they line up when you glue them.".into());
                        }
                        mechanisms += 1;
                    }
                    Err(e) => problems.push(format!("the toy: {e}")),
                }
            }
            "mechanism" if ["tick", "pendulum", "escapement"].iter().any(|w| a["kind"].as_str().unwrap_or("").to_ascii_lowercase().contains(w)) => {
                let mut spec = crate::ticker::Ticker::default();
                for (k, key) in ["back", "wheel", "anchor", "pendulum", "caps", "cup"].iter().enumerate() {
                    if let Some(c) = colour(&a["colors"][*key], &doc.filaments) {
                        spec.colors[k] = c;
                    }
                }
                match spec.build(doc, cache) {
                    Ok(b) => {
                        for (part, id) in [("back", b.back), ("wheel", b.wheel), ("anchor", b.anchor), ("pendulum", b.pendulum), ("cover", b.cover), ("cup", b.cup)] {
                            if let Some(k) = a["id"].as_str() {
                                ids.insert(format!("{k}.{part}"), id);
                            }
                            changed.push(id);
                        }
                        changed.extend(&b.caps);
                        notes.extend(b.notes);
                        notes.push("To print: open Try it and click \"Lay the parts flat to print\".".into());
                        notes.push(crate::ticker::PUT_TOGETHER.into());
                        mechanisms += 1;
                    }
                    Err(e) => problems.push(format!("the ticker: {e}")),
                }
            }
            "mechanism" if a["kind"].as_str().unwrap_or("").to_ascii_lowercase().contains("clock") => {
                let mut spec = crate::clock::ClockHands::default();
                if let Some(v) = a["size"].as_f64().filter(|v| *v > 0.0) {
                    spec.size = v;
                }
                if let Some(t) = a["time"].as_str() {
                    match clock_time(t) {
                        Some(t) => spec.time = t,
                        None => notes.push("I couldn't read the time asked for, so the hands show 10:10.".into()),
                    }
                }
                spec.open = !matches!(a["face"].as_str().unwrap_or("").to_ascii_lowercase().as_str(), "solid" | "closed" | "plain");
                if let Some(p) = a["pos"].as_array().filter(|p| p.len() >= 2) {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                        spec.at = glam::DVec2::new(x, y);
                    }
                }
                for (k, key) in ["base", "gears", "face", "numbers", "hands", "caps"].iter().enumerate() {
                    if let Some(c) = colour(&a["colors"][*key], &doc.filaments) {
                        spec.colors[k] = c;
                    }
                }
                match spec.build(doc, cache) {
                    Ok(b) => {
                        let parts = [("base", b.base), ("face", b.face), ("hour_hand", b.hour_hand), ("minute_hand", b.minute_hand), ("minute_gear", b.minute_gear), ("side_gear", b.side_gear), ("hour_gear", b.hour_gear)];
                        for (part, id) in parts {
                            if let Some(k) = a["id"].as_str() {
                                ids.insert(format!("{k}.{part}"), id);
                            }
                            changed.push(id);
                        }
                        changed.extend(&b.caps);
                        notes.extend(b.notes);
                        notes.push("To print: open Try it and click \"Lay the parts flat to print\".".into());
                        notes.push(crate::clock::PUT_TOGETHER.into());
                        mechanisms += 1;
                    }
                    Err(e) => problems.push(format!("the clock: {e}")),
                }
            }
            "mechanism" if a["kind"].as_str().unwrap_or("").to_ascii_lowercase().contains("gear") => {
                let mut spec = crate::gears::GearTrain::default();
                if !a["ratio"].is_null() {
                    let Some(r) = ratio(&a["ratio"]) else {
                        problems.push("the gears: the ratio must be a number, like 12".into());
                        continue;
                    };
                    spec.ratio = r;
                }
                let num = |k: &str, d: f64| a[k].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(d);
                spec.tooth = num("tooth", spec.tooth);
                spec.pin = num("pin", spec.pin);
                if let Some(p) = a["pos"].as_array().filter(|p| p.len() >= 2) {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                        spec.at = glam::DVec2::new(x, y);
                    }
                }
                for (k, key) in ["base", "first", "middle", "last", "arrow", "caps"].iter().enumerate() {
                    if let Some(c) = colour(&a["colors"][*key], &doc.filaments) {
                        spec.colors[k] = c;
                    }
                }
                match spec.build(doc, cache) {
                    Ok(b) => {
                        if let Some(k) = a["id"].as_str() {
                            ids.insert(format!("{k}.base"), b.base);
                            for (i, g) in b.gears.iter().enumerate() {
                                let part = if i == 0 { "first".to_string() } else if i + 1 == b.gears.len() { "last".into() } else { format!("gear{}", i + 1) };
                                ids.insert(format!("{k}.{part}"), *g);
                            }
                        }
                        changed.push(b.base);
                        changed.extend(&b.gears);
                        changed.extend(&b.caps);
                        notes.extend(b.notes);
                        notes.push("To print: open Try it and click \"Lay the parts flat to print\". Then put each gear on its pin, lowest first, and push a cap on top.".into());
                        mechanisms += 1;
                    }
                    Err(e) => problems.push(format!("the gears: {e}")),
                }
            }
            "mechanism" => {
                use crate::mechanism::{CrankLever, Lever};
                let mut spec = CrankLever::default();
                let num = |k: &str, d: f64| a[k].as_f64().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(d);
                spec.wheel = num("wheel", spec.wheel);
                spec.throw = num("throw", spec.throw);
                spec.rod = num("rod", spec.rod);
                spec.lever = num("lever", spec.lever);
                spec.pin = num("pin", spec.pin);
                spec.style = match a["style"].as_str().unwrap_or("rocker").to_ascii_lowercase().as_str() {
                    "arm" | "wing" | "leg" | "wave" => Lever::Arm,
                    "seesaw" | "see-saw" => Lever::Seesaw,
                    _ => Lever::Rocker,
                };
                if let Some(p) = a["pos"].as_array().filter(|p| p.len() >= 2) {
                    if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                        spec.at = glam::DVec2::new(x, y);
                    }
                }
                for (k, key) in ["base", "wheel", "rod", "lever", "caps", "peg"].iter().enumerate() {
                    if let Some(c) = colour(&a["colors"][*key], &doc.filaments) {
                        spec.colors[k] = c;
                    }
                }
                match spec.build(doc, cache) {
                    Ok(b) => {
                        if let Some(k) = a["id"].as_str() {
                            for (part, id) in [("base", b.base), ("wheel", b.wheel), ("rod", b.rod), ("lever", b.lever)] {
                                ids.insert(format!("{k}.{part}"), id);
                            }
                        }
                        changed.extend([b.base, b.wheel, b.rod, b.lever]);
                        changed.extend(&b.small);
                        notes.extend(b.notes);
                        notes.push(format!("The lever rocks through about {:.0}°, so its far end travels about {:.0} mm.", b.swing, b.travel));
                        mechanisms += 1;
                    }
                    Err(e) => problems.push(format!("the mechanism: {e}")),
                }
            }
            other => problems.push(format!("unknown step \"{other}\"")),
        }
    }
    Applied { say, changed, problems, notes, mechanisms }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_builds_a_box_with_raised_text_and_a_hole() {
        let mut doc = Document::default();
        let mut cache = crate::scene::MeshCache::default();
        let reply = r#"<think>user wants {a box}</think>
```json
{"say":"Here is a 60 mm box with your name.","actions":[
 {"op":"add","id":"b","shape":"Box","size":[60,40,20],"pos":[0,0,0],"color":"red"},
 {"op":"add","id":"t","shape":"Text","params":{"text":"ROBERT"},"size":[50,10,1.5],"pos":[0,0,20],"color":1},
 {"op":"add","id":"h","shape":"Cylinder","size":[6,6,22],"pos":[25,15,-1],"hole":true},
 {"op":"group","targets":["b","h"],"name":"Box"},
 {"op":"add","shape":"Screw jar","params":{"wall":2.5},"pos":[100,0,0]}
]}
```"#;
        let plan = extract_json(reply).expect("json");
        let r = apply(&plan, &mut doc, &mut cache);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.say, "Here is a 60 mm box with your name.");
        assert_eq!(doc.objects.len(), 3); // group, text, jar
        let text = doc.objects.iter().find(|o| matches!(&o.kind, Kind::Shape(Shape::Text { text, .. }) if text == "ROBERT")).unwrap();
        assert_eq!(text.pos.z, 20.0);
        assert_eq!(text.color, 1);
        let jar = doc.objects.iter().find(|o| matches!(o.kind, Kind::Shape(Shape::Jar { wall }) if wall == 2.5)).unwrap();
        assert_eq!(jar.pos.x, 100.0);
        // red resolved to the palette's red
        let g = doc.objects.iter().find(|o| o.name == "Box").unwrap();
        assert!(matches!(g.kind, Kind::Group { .. }));
        let p = system_prompt(&doc, &[]);
        assert!(p.contains("\"Hinge\"") && p.contains("Current scene") && p.contains("ROBERT"));
    }

    #[test]
    fn plan_builds_a_working_mechanism() {
        let mut doc = Document::default();
        let mut cache = crate::scene::MeshCache::default();
        let plan = json!({"say":"A waving arm. Click Try it to watch it.","actions":[
            {"op":"mechanism","id":"m1","kind":"crank_lever","pos":[20,10],"throw":14,"rod":45,"lever":35,"style":"arm","colors":{"lever":"yellow","wheel":"red"}},
            {"op":"modify","target":"m1.lever","name":"Arm"},
            {"op":"modify","target":"m1.wheel","name":"Handle wheel"}
        ]});
        let r = apply(&plan, &mut doc, &mut cache);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.mechanisms, 1);
        assert!(r.notes.iter().any(|n| n.contains("rocks through")), "{:?}", r.notes);
        let arm = doc.objects.iter().find(|o| o.name == "Arm").expect("the lever was renamed");
        assert!(matches!(&arm.kind, Kind::Shape(Shape::Extra { key, p, .. }) if key == "link_bar" && p[1] == 3.0), "an arm is a three-hole bar");
        assert!(doc.objects.iter().any(|o| o.name == "Handle wheel"));
        assert!(doc.objects.iter().any(|o| o.name == "Base with pegs"));
        // and it really works: the wheel goes all the way round and takes the arm with it
        let mut input = crate::tryit::Input::from_doc(&doc, &mut cache, &[]);
        (input.stuck_gap, input.tight_gap) = (0.2, 0.3);
        let t = crate::tryit::run(input, &crate::tryit::Progress::default());
        let at = |n: &str| t.pieces.iter().position(|p| p.name == n).unwrap();
        let m = t.motions.iter().find(|m| m.piece == at("Handle wheel")).unwrap_or_else(|| panic!("{:?}", t.lines()));
        assert!(m.full && m.driven.contains(&at("Arm")) && t.close.is_empty(), "{:?}", t.lines());
        // an impossible one is refused with a reason and leaves nothing behind
        let before = doc.objects.len();
        let r = apply(&json!({"actions":[{"op":"mechanism","throw":30,"rod":20,"lever":20,"wheel":80}]}), &mut doc, &mut cache);
        assert!(r.problems.iter().any(|p| p.contains("throw")), "{:?}", r.problems);
        assert_eq!(doc.objects.len(), before);
        let p = system_prompt(&doc, &[]);
        assert!(p.contains("\"op\":\"mechanism\"") && p.contains("Never add \"Step gear\", \"Clock face\", \"Clock hand\", \"Clock pendulum\", \"Crank wheel\"") && p.contains("\"kind\":\"push_toy\""));
        // a push toy with wings, asked for the way the prompt describes
        let mut doc = Document::default();
        let r = apply(&json!({"say":"A winged pony.","actions":[{"op":"mechanism","id":"t1","kind":"push_toy","rear":"wing","colors":{"body":"white","leg":"red"}},{"op":"modify","target":"t1.body_left","name":"Pony (left half)"}]}), &mut doc, &mut cache);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(r.mechanisms, 1);
        assert!(doc.objects.iter().any(|o| o.name == "Pony (left half)"));
        assert_eq!(doc.objects.iter().filter(|o| o.name.contains("wing")).count(), 2);
        assert_eq!(doc.objects.iter().filter(|o| o.name.contains("wheel")).count(), 4);
        assert!(r.notes.iter().any(|n| n.contains("wings flap")), "{:?}", r.notes);
        assert!(!doc.objects.iter().any(|o| o.name.contains("Unicorn")), "a plain toy stays plain");
    }

    #[test]
    fn plan_builds_clock_hands() {
        let p = system_prompt(&Document::default(), &[]);
        let line = p.lines().find(|l| l.contains("\"kind\":\"clock_hands\"")).expect("the AI is told about clocks");
        let shown: Value = serde_json::from_str(line.trim()).expect("the example is good JSON");
        let (mut doc, mut cache) = (Document::default(), crate::scene::MeshCache::default());
        let r = apply(&json!({"say":"A clock.","actions":[shown, {"op":"modify","target":"k1.hour_hand","name":"Short hand"}]}), &mut doc, &mut cache);
        assert!(r.problems.is_empty() && r.mechanisms == 1, "{:?}", r.problems);
        assert!(doc.objects.iter().any(|o| o.name == "Short hand") && doc.objects.iter().any(|o| o.name == "Clock face"));
        assert!(r.notes.iter().any(|n| n.contains("doesn't run by itself")), "{:?}", r.notes);
        for (t, want) in [("10:10", Some((10, 10))), ("3:05 PM", Some((3, 5))), ("12:00", Some((0, 0))), ("15:30", Some((3, 30))), ("noon", None), ("9:75", None)] {
            assert_eq!(clock_time(t), want, "{t}");
        }
        // a daft size is put right, and said
        let mut doc = Document::default();
        let r = apply(&json!({"actions":[{"op":"mechanism","kind":"clock","size":600,"time":"whenever"}]}), &mut doc, &mut cache);
        assert!(r.problems.is_empty() && r.notes.iter().any(|n| n.contains("170 mm")) && r.notes.iter().any(|n| n.contains("couldn't read the time")), "{:?}", r.notes);
    }

    #[test]
    fn plan_builds_a_ticker() {
        let p = system_prompt(&Document::default(), &[]);
        let line = p.lines().find(|l| l.contains("\"kind\":\"ticker\"")).expect("the AI is told about the ticker");
        let shown: Value = serde_json::from_str(line.trim()).expect("the example is good JSON");
        let (mut doc, mut cache) = (Document::default(), crate::scene::MeshCache::default());
        let r = apply(&json!({"actions":[shown, {"op":"modify","target":"p1.pendulum","name":"Swinger"}]}), &mut doc, &mut cache);
        assert!(r.problems.is_empty() && r.mechanisms == 1, "{:?}", r.problems);
        assert!(doc.objects.len() == 9 && doc.objects.iter().any(|o| o.name == "Swinger"));
        assert!(r.notes.iter().any(|n| n.contains("only a print shows")), "{:?}", r.notes);
    }

    #[test]
    fn plan_builds_step_down_gears() {
        let p = system_prompt(&Document::default(), &[]);
        let line = p.lines().find(|l| l.contains("\"kind\":\"gears\"")).expect("the AI is told about gears");
        let shown: Value = serde_json::from_str(line.trim()).expect("the example is good JSON");
        let (mut doc, mut cache) = (Document::default(), crate::scene::MeshCache::default());
        let r = apply(&json!({"say":"Clock hand gears.","actions":[shown, {"op":"modify","target":"g1.last","name":"Hour gear"}]}), &mut doc, &mut cache);
        assert!(r.problems.is_empty() && r.mechanisms == 1, "{:?}", r.problems);
        assert!(doc.objects.iter().any(|o| o.name == "Hour gear"));
        assert!(r.notes.iter().any(|n| n.contains("Twist the first gear 12 times")), "{:?}", r.notes);
        assert!(crate::gears::has_gears(&doc));
        // however a model writes the ratio
        for (v, want) in [(json!("60:1"), 60.0), (json!("5 to 1"), 5.0), (json!("7.5"), 7.5), (json!("1:4"), 0.25), (json!(3), 3.0)] {
            assert_eq!(ratio(&v), Some(want));
        }
        assert_eq!(ratio(&json!("lots")), None);
        // too much is refused, with a reason and nothing left behind
        let mut doc = Document::default();
        let r = apply(&json!({"actions":[{"op":"mechanism","kind":"gear_train","ratio":100000}]}), &mut doc, &mut cache);
        assert!(doc.objects.is_empty() && r.problems.iter().any(|p| p.contains("too big a step")), "{:?}", r.problems);
    }

    #[test]
    fn plan_builds_a_winged_unicorn() {
        let p = system_prompt(&Document::default(), &[]);
        assert!(p.contains("\"look\":\"unicorn\""), "the AI is told about the unicorn");
        // the very action the prompt shows, and a shorter way a model might put it
        let line = p.lines().find(|l| l.contains("\"look\":\"unicorn\"") && l.trim().starts_with('{')).unwrap();
        let shown: Value = serde_json::from_str(line.trim()).expect("the example is good JSON");
        for action in [shown, json!({"op":"mechanism","id":"t1","kind":"winged unicorn","colors":{"mane":"orange","horn":"green"}})] {
            let mut doc = Document::default();
            let mut cache = crate::scene::MeshCache::default();
            let r = apply(&json!({"say":"A winged unicorn.","actions":[action.clone(), {"op":"modify","target":"t1.body_left","name":"Star"}]}), &mut doc, &mut cache);
            assert!(r.problems.is_empty(), "{:?}", r.problems);
            assert_eq!(r.mechanisms, 1);
            let half = doc.objects.iter().find(|o| o.name == "Star").expect("the left half can be renamed");
            let Kind::Group { children, .. } = &half.kind else { panic!("a half is a group") };
            let color = |n: &str| children.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no {n}")).color;
            let want = if action["colors"]["mane"] == "orange" { (6, 6, 5) } else { (3, 3, 4) };
            assert_eq!((color("Mane"), color("Tail"), color("Horn")), want);
            assert_eq!(doc.objects.iter().filter(|o| o.name.contains("wing")).count(), 2);
            let limb = |n: &str, part: &str| {
                let Kind::Group { children, .. } = &doc.objects.iter().find(|o| o.name == n).unwrap().kind else { panic!("{n} is a group") };
                children.iter().find(|c| c.name == part).unwrap().color
            };
            assert_eq!((limb("Front leg (left)", "Leg"), limb("Back wing (left)", "Feathers")), (3, 2));
            assert!(r.notes.iter().any(|n| n.contains("wings flap")) && r.notes.iter().any(|n| n.contains("horn")), "{:?}", r.notes);
        }
    }

    #[test]
    fn modify_and_delete_existing() {
        let mut doc = Document::default();
        let mut cache = crate::scene::MeshCache::default();
        let id = doc.alloc_id();
        doc.objects.push(Object::new(id, "Box", Kind::Shape(Shape::Box { radius: 0.0, steps: 1 }), DVec3::splat(20.0)));
        let plan = json!({"say":"ok","actions":[{"op":"modify","target":id,"size":[30,30,5],"color":"2"},{"op":"add","id":"x","shape":"Sphere","pos":[50,0,0]},{"op":"delete","target":"x"}]});
        let r = apply(&plan, &mut doc, &mut cache);
        assert!(r.problems.is_empty());
        assert_eq!(doc.objects.len(), 1);
        assert_eq!(doc.objects[0].size, DVec3::new(30.0, 30.0, 5.0));
        assert_eq!(doc.objects[0].color, 2);
    }
}
