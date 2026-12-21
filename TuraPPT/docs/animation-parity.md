# Transitions and animations: parity with PowerPoint

> **Last reviewed:** 2026-10-14 · **Last updated:** 2026-12-18 · **Change:** major (168 of 168 gallery effects with Drop and Curvy Right; text animated by word or letter and Sequence › All at Once; text colour and bold effects act on the letters; previous: major, 165 of 168 gallery effects, non-rectangular reveals, Effect Options amounts and colours; previous: trivial, animation Effect Options translate stored codes into readable labels; previous: minor, going back in the show reverses the left slide's transition, #1531; previous: minor, Animation Pane ▸ Play From plays from the selected effect; previous: community PR wave 2026-10-14: interactive-deck triggers, canvas preview, the Animation Pane timeline, repeat and bounce end round-trip; duplicated rows and headers folded; previous: major, transitions measured frame by frame against PowerPoint for Windows' video export) · **Target:** Microsoft PowerPoint for Mac 16.113 (Microsoft 365)

Transitions and animations are what make a deck a presentation, and the part of PowerPoint people
notice first when it's missing. Scores roll up into [target-app-parity.md](target-app-parity.md)
(Transitions ~80% ready, Animations ~65%); gaps are in [gaps.md](gaps.md).

## Transitions: 48 of 48

`crates/model/src/anim.rs` `TRANSITIONS` lists every transition in PowerPoint's gallery, in its
three groups, with its Effect Options (now also Page Curl Single, Glitter Hexagons, Shred In/Out
and Zoom and Rotate). All 48 round-trip through PPTX with the elements, attributes and defaults
PowerPoint itself writes (`every_transition_kind_round_trips`,
`transition_xml_matches_powerpoints_elements`, `transition_defaults_read_like_powerpoint`): 145 of
145 PowerPoint-built test slides reopen in PowerPoint with the same effect after a TuraPPT
save.

**Measured against PowerPoint (2026-10-13).** Synthetic two-colour decks with asymmetric markers
were built in PowerPoint for Windows over COM with every transition and option (150 variants,
2 s each), exported with `CreateVideo` at 30 fps, and compared frame by frame with
`turappt-cli render-transition` at the same progress (`plan/powerpoint/tools/synth_transitions.ps1`,
`trans_compare.py`). Mean absolute difference over all variants at t = 0.1…0.9 (0–255): **35.7
before, 15.0 after**. Curves (fades are a smoothstep, moves ease in-out; Cover, Uncover and Pan
have their own measured curves), directions and option meanings (e.g. Glitter starts on the
option's side, Ripple's corner is where the wave heads, Wind/Airplane/Origami "Left" is `invX`),
soft edges (Wipe, Split, Shape, Clock, Ripple) and the Dynamic Content transitions moving the
slides' contents over cross-fading backgrounds now follow PowerPoint. 3-D transitions are
perspective-projected cards (`crates/anim/src/transition_geom.rs`) drawn with
perspective-correct subdivided meshes.

| Group | PowerPoint | TuraPPT | Fidelity |
|---|---|---|---|
| Subtle (Morph, Fade, Push, Wipe, Split, Reveal, Cut, Random Bars, Shape, Uncover, Cover, Flash) | 12 | 12 | Matches PowerPoint's frames (mean diff 1–8; Random Bars and Reveal Through Black ~15) |
| Exciting (Fall Over, Drape, Curtains, Wind, Prestige, Fracture, Crush, Peel Off, Page Curl, Airplane, Origami, Dissolve, Checkerboard, Blinds, Clock, Ripple, Honeycomb, Glitter, Vortex, Shred, Switch, Flip, Gallery, Cube, Doors, Box, Comb, Zoom, Random) | 29 | 29 | Perspective 3-D cards with measured motion; cloth, paper and particle effects (Curtains, Peel Off, Page Curl, Airplane, Origami, Fracture, Crush, Honeycomb, Vortex, Shred) are flat approximations of PowerPoint's meshes |
| Dynamic Content (Pan, Ferris Wheel, Conveyor, Rotate, Window, Orbit, Fly Through) | 7 | 7 | Contents move over cross-fading backgrounds, as in PowerPoint (mean diff 5–17) |

| Transition feature | PowerPoint | TuraPPT |
|---|---|---|
| Effect Options per transition | yes | yes |
| Duration, advance on click / after time, Apply To All | yes | yes |
| Transition sounds | yes | yes: Transitions › Sound offers six built-in sounds (synthesised, no sound files shipped), Other Sound…, [Stop Previous Sound] and Loop Until Next Sound; they play in the show and round-trip |
| Preview in the editor | yes | yes |
| Going back in the show plays the left slide's transition in reverse | yes | yes (#1531); a jump (Go to Slide, links) plays the target slide's own transition |
| Morph: objects move, resize, recolour; unmatched text boxes fade in place; a picture's crop morphs | yes | yes (#119, #118) |
| Morph: Words and Characters | yes | yes (#5) |
| Morph: geometry (circle to star) | yes | yes (#27) |
| Morph: `!!` name forcing, pictures, 3-D models, ink | yes | names partly; no 3-D or ink |
| Frame-by-frame comparison with PowerPoint | | done (Windows, 2026-10-13); headless frames: `turappt-cli render-transition` |

## Animations: 168 of 168 gallery effects

PowerPoint 365's More Effects lists 40 entrances, 24 emphases, 40 exits and 64 motion paths (plus
Play, Pause and Stop for media). `crates/model/src/anim.rs` `ANIMATIONS` (and its twin in
`third_party/craft-pptx/src/anim.rs`) holds them with PowerPoint's preset ids;
`animation_category` files each under Basic / Subtle / Moderate / Exciting (Basic / Lines &
Curves / Special for paths), which is how Add Animation's submenus and the gallery's More list
group them.

| Class | PowerPoint (More Effects) | TuraPPT | Missing |
|---|---:|---:|---|
| Entrance | 40 | 40 | none |
| Emphasis | 24 | 24 | none |
| Exit | 40 | 40 | none |
| Motion paths | 64 presets + custom | 64 + Custom Path, plus our own Loops | none |
| Media (Play, Pause, Stop) | 3 (+ Seek) | 3 | Seek, bookmarks as triggers |

Drop and Curvy Right (second 2026-12-18 pass). Drop falls in from a slide's height above, tilted
−45°, swings through +45° and lands level with a small bounce; its exit tilts to 45° and falls a
slide's height. Both are written with preset id 38 and these behaviours; the id comes from the
behaviour of LibreOffice's effect tables (entrance 38 "falling in", exit 38 "swish"), not from a
file saved by PowerPoint, so it is unverified. Files whose exit preset 38 was PowerPoint's legacy
Swish now open as Drop › Out. Curvy Right is preset 61, a wave to the right. Our gallery's Loops
was given preset 61 too, and PowerPoint's 64 paths leave it no id of its own: Loops is still
written as preset 61, but with its own path, and preset 61 reads back as Loops only when its path
is that path (`LOOPS_PATH`); any other path under 61 is Curvy Right
(`preset_61_reads_as_loops_only_with_the_loops_path`). A PowerPoint user opening our Loops sees
Curvy Right's name on a looping path.

Added in the first 2026-12-18 pass: Plus, Wedge, Basic Zoom (6 options), Center Revolve, Compress,
Stretch (5 options), Basic Swivel, Boomerang, Credits, Curve Up, Flip, Float, Pinwheel, Spiral In
and Whip as entrances, with their exits (Collapse, Stretchy, Curve Down, Spiral Out and the
mirrored rest); Complementary Color 2, Contrasting Color, Grow With Color, Shimmer, Blink, Bold
Reveal and Brush Color as emphases; Pointy Star, Curved X, Curvy Star, Buzz Saw, Figure 8 Four,
Inverted Triangle, Inverted Square and Curvy Left as paths, and Turns' four PowerPoint variants
(Turn Down, Turn Down Right, Turn Up, Turn Up Right).

End to end, each effect has: its model row and group; playback in the show and the canvas preview
(`crates/anim/src/effects.rs`); PPTX write as PowerPoint's own `p:timing` (preset id, subtype and
`p:anim`/`p:animEffect`/`p:animScale`/`p:animRot`/`p:animClr`/`p:set` behaviours) and read back as
itself (`crates/pptx/tests/it/anim_effects.rs`: every effect and every option reads back
unchanged; only Circle and the non-circle Shape options, which PowerPoint stores under one id
and subtype, read back as Shape › Circle); a place in the Animations gallery, its More list and
Add Animation. Lines, Arcs, Turns, Shapes and Float Down are now written as PowerPoint writes
them, one preset per direction or shape (Lines Left is preset 35, Shapes › Hexagon preset 4…),
instead of one preset with a subtype PowerPoint doesn't use.

Reveals that aren't rectangles are drawn as such: Circle, Box, Diamond and Plus (In closes from
the edges, Out opens from the middle), Split In, Wedge, Wheel's spokes, Blinds, Checkerboard,
Random Bars, Dissolve and diagonal Strips clip the shape to the reveal's outline
(`crates/anim/src/mask.rs`, drawn by `crates/render/src/renderer.rs`); before, most of them were
fades or rectangle wipes.

Still approximate, and not measured against PowerPoint frame by frame (the transitions were;
the effects have not been): PowerPoint's 3-D effects (Flip, Basic Swivel, Boomerang, Pinwheel,
Swivel) are flat scales and turns; Strips is a diagonal wipe, not PowerPoint's saw-toothed edge;
Bold Flash and Bold Reveal draw the letters with the fake-bold stroke, not the family's bold face
(so the text does not reflow, which PowerPoint's does); Shimmer and Wave are whole-shape wobbles. Legacy effects that
PowerPoint 365 no longer lists (Crawl In, Flash Once, Random Effects, Color Typewriter, Ease In,
Fold, Glide, Light Speed, Magnify, Sling, Swish, Thread, Thin Line, Unfold, Zip, Change Font /
Size / Style, Color Blend, Color Wave, Blast, Vertical Grow, Style Emphasis…) open as Fade or
Pulse: their preset id is kept on save, their behaviours are rewritten as Fade/Pulse.

Text colour effects: on a shape with text, Font Color, Brush Color and Grow With Color move each
run's colour toward the effect's colour (a run keeps its own colour as the start), and Bold Flash
and Bold Reveal make the letters bold; the shape's fill is left alone. Without text they still
tint the shape. With Animate Text by word or letter they act word by word or letter by letter.

Text animated by word or by letter (Effect Options › Animate Text, `animation.options
{animateText: all|byWord|byLetter, textDelay: percent, textDelayMs: ms}`): each word or letter
plays the effect on its own, the next starting the delay later (10% of the duration by default,
as in PowerPoint), so a step lasts the duration plus the delays. Saved as PowerPoint's
`p:iterate type="wd"|"lt"` with `p:tmPct` (or `p:tmAbs`) on the effect, and read back. Words are
runs of non-blank characters, letters every non-blank character, counted per paragraph; with By
Paragraph the paragraphs step and each plays word by word. The rest of the shape follows the
first unit in and the last unit out. Limits: units are moved, faded, sized and turned about each
letter's middle, but the effects' clips, masks (Wipe, Circle…) and motion paths still act on the
paragraph or shape as a whole; WordArt-warped text, 3-D text and text reflections animate as a
whole; field text (slide numbers, dates) is counted from the stored text, so a field's units can
be off by the difference in length. Sequence › All at Once (`textBuild: allAtOnce`) plays every
paragraph of the text at the same time, written as PowerPoint writes it (`bldP build="p"` with
the paragraphs after the first With Previous) and read back as All at Once, not By Paragraph.

| Animation feature | PowerPoint | TuraPPT |
|---|---|---|
| Start On Click / With Previous / After Previous, duration, delay | yes | yes |
| Effect Options (direction, sequence by paragraph) | yes | yes; every gallery option has a readable label while retaining its stored code, translated through the catalog with the effect names. Headed Direction / Spokes / Shape / Vanishing Point, Amount (Spin: Quarter, Half, Full, Two Spins; Grow/Shrink: Smaller, Larger, Huge with Both / Horizontal / Vertical; Transparency 25–100%), Color (theme accents and the ten standard colours for Fill, Line, Font, Object and Brush Color, Color Pulse and Grow With Color), Sequence (As One Object, All at Once, By Paragraph; shown for shapes with text) and Animate Text (All at Once, By Word, By Letter). Zoom's Vanishing Point is Object Center / Slide Center (subtypes 16 / 528, taken from Basic Zoom's codes, not checked against a PowerPoint file; older files' In/Out still play). `animation.options {amount, color, textBuild, animateText, textDelay}`. Missing: More Colors… |
| Effect dialog: sound, after-animation dim/hide, animate text by word/letter, smooth start/end, bounce end, repeat, rewind | yes | partly; animate text by word/letter and its delay (through Effect Options and `animation.options`, there is no Effect dialog), repeat, bounce end and rewind round-trip |
| By-paragraph text builds, sub-bullets follow parents | yes | yes; builds edited in PowerPoint (own start per paragraph, other effects in between, by 2nd-level paragraphs) import as one effect per paragraph and keep their clicks (#844) |
| Triggers (on click of a shape) | yes | yes; played in the show: a step per click, the sequence starts over after its last step, a click completes a playing step. Separate click steps, mixed starts and paragraph builds survive PPTX save (`trigger_steps.rs`) |
| Triggers on a media bookmark | yes | no |
| Animation Painter | yes | yes (#54) |
| Animation Pane: list, reorder, remove | yes | yes |
| Animation Pane: advanced timeline (bars you drag) | yes | yes: bars from the show schedule, drag the body for delay, the right edge for duration, seconds ruler (`animpane_tests`) |
| Preview on the editor canvas (the current slide) | yes | yes |
| Preview from the selected effect | yes | yes: with an effect selected the pane's button reads Play From and starts at that effect, earlier effects already played (`animpane_tests`) |
| Motion path editing (edit points, reverse, lock) | yes | partly (no edit points) |
| Multiple animations on one object | yes | yes |
| Round trip of the timing tree | yes | flattened to the pane list on read, rebuilt on write (`every_animation_effect_survives`) |

## Estimates

| Work | Hours |
|---|---|
| Effect dialog depth | 3–5 |
| Check Drop's preset id and Zoom's Vanishing Point subtypes against files saved by PowerPoint; per-letter clips, masks and paths; 3-D fidelity of the effects above; frame comparison with PowerPoint | 3–5 |
| Transition sounds: the rest of PowerPoint's built-in list (Applause, Arrow, Bomb…) | 1 |
| Morph across pictures, `!!` names | 2–4 |
| Cloth, paper and particle transitions as real meshes (Curtains, Peel Off, Page Curl, Airplane, Origami, Vortex, Shred, Honeycomb) | 4–8 |
| **Total** | **~14–25** (the Transitions and Animations rows of the feature table; part of the Features dimension's 140–240 h) |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-12-18 | major | 168 of 168: Drop (entrance and exit, preset 38, unverified) and Curvy Right (preset 61; Loops keeps 61 and is told apart by its path). Animate Text by word or letter with its delay (`p:iterate`), Sequence › All at Once (`bldP build="p"`, later paragraphs With Previous), Zoom's Object Center / Slide Center, Font/Brush Color, Grow With Color, Bold Flash and Bold Reveal on the letters; effect names and options through `tl!` |
| 2026-12-18 | major | Effects 64 → 165 of PowerPoint 365's 168 (Drop ×2 and Curvy Right missing), grouped Basic/Subtle/Moderate/Exciting in Add Animation and the gallery; non-rectangular reveals drawn as such; Lines/Arcs/Turns/Shapes written with PowerPoint's per-direction preset ids; Effect Options gain Amount and Color; per-effect PPTX round-trip test |
| 2026-10-30 | trivial | Animation Effect Options show readable, effect-aware labels for all gallery option codes; stored values and command parameters stay unchanged |
| 2026-10-29 | minor | Going back in the show plays the transition of the slide being left, reversed, instead of the previous slide's entrance transition (#1531); new row in the transition features. Scores unchanged |
| 2026-10-22 | minor | Animation Pane ▸ Play From: with an effect selected, the preview starts at that effect on the play-all clock; the row says yes and the estimate drops to ~14–26 h |
| 2026-10-15 | trivial | PPTX interactive sequences preserve later On Click effects and one click per paragraph; no change to playback or feature scores |
| 2026-10-16 | trivial | PPTX paragraph builds edited in PowerPoint keep their clicks; sub-points save With Previous of their parent (#844) |
| 2026-10-14 | trivial | Community PR wave folded: the Animation Pane timeline row says yes (it landed), preview split into canvas (yes) and from the selected effect (no); estimates drop the timeline and transition sounds (~15–27 h) |
| 2026-10-14 | trivial | Repeat and bounce end round-trip through PPTX; rewind is still lost (#77) |
| 2026-10-13 | minor | Animations ▸ Preview and Animation Pane ▸ Play All play the current slide's animations on the editor canvas; preview from the selected effect is still open |
| 2026-10-13 | major | Transitions measured frame by frame against PowerPoint's video export and retuned (mean diff 35.7 → 15.0); PowerPoint's XML defaults and option meanings; new options |
| 2026-10-13 | minor | Triggers now play in the slide show (they were read and written but never started), effects of different triggers apply in the order they were clicked |
| 2026-10-11 | minor | Morph leaves unrelated text boxes unpaired: they fade in place (#119) |
| 2026-10-11 | minor | Morph animates a changed picture crop (#118) |
| 2026-10-10 | major | Created: 48/48 transitions, 64 of ~190 animation effects, pane and option depth, estimates |
