//! Player-facing display strings.
//!
//! Kept in one place so they can move into a localization table later.
//! Systems must use these instead of inline string literals.

use crate::assets::zone::ZoneProp;
use crate::zone::inventory::Refusal;

pub const SPLASH_TITLE: &str = "ROADSIDE PICNIC";
pub const SPLASH_LOADING: &str = "Loading the Zone...";
pub const SPLASH_READY: &str = "Press any key to continue";
/// The splash's status once the save menu is up.
pub const SPLASH_CHOOSE: &str = "Choose a game";
pub const SPLASH_FAILED: &str =
    "Could not load the Zone. Press Enter or Esc to quit, then try again.";
pub const ENTERING_ZONE: &str = "Entering the Zone...";
/// The death splash.
pub const DEATH_TITLE: &str = "THE ZONE TOOK YOU";
pub const DEATH_LINE: &str = "You wake at the hangar, alive and empty-handed.";
/// The stalker's death splash, by what took them; a death of no anomaly's
/// doing, or a heart that stopped, gets `DEATH_TITLE`.
pub const DEATH_TITLE_BALD: &str = "THE BALD PRESSED YOU FLAT";
pub const DEATH_TITLE_GRINDER: &str = "THE MEAT GRINDER WRUNG YOU OUT";
pub const DEATH_TITLE_GHOST: &str = "THE MERRY GHOST THREW YOU DOWN";
pub const DEATH_TITLE_LIGHTNING: &str = "THE BOLT FOUND YOU";
pub const DEATH_TITLE_HEAT: &str = "THE GROUND BURNED YOU THROUGH";
pub const DEATH_TITLE_SHIMMER: &str = "THE SHIMMER TOOK YOU";
pub const DEATH_TITLE_JELLY: &str = "THE WITCHES' JELLY HAD YOU";
/// The death splash when the Zone takes Arthur on Chapter 4's walk.
pub const DEATH_TITLE_ARTHUR: &str = "ARTHUR IS GONE";
/// The death splash when the Zone takes one of Chapter 1's crew.
pub const DEATH_TITLE_KIRILL: &str = "KIRILL IS GONE";
pub const DEATH_TITLE_TENDER: &str = "TENDER IS GONE";
/// The line under either title while the walk is under way: it starts over.
pub const DEATH_LINE_WALK: &str = "The walk is lost.";

/// Title shown in the HUD corner.
pub const HUD_TITLE: &str = "THE ZONE";
pub const HUD_FPS_PENDING: &str = "FPS: --";
pub const HUD_POSITION_PENDING: &str = "X: -- Y: -- Z: --";

/// Shown for a moment after progress is saved (from the F5 list, every minute, on quitting).
pub const PROGRESS_SAVED: &str = "Progress saved";

/// On foot: the keys for things carried and thrown.
const HINT_ITEMS: &str = "G throw nut | R take / put prop | I carried (U put down, J throw)";
/// Always: the camera, saving, time and the testing aids.
const HINT_EXTRA: &str =
    "Arrows pan | F5 save | T time-lapse (hold) | K show anomalies | V / F7 reveal all";
/// On Chapter 4's walk: Red's orders to Arthur.
const HINT_WALK: &str = "X Arthur down! | Z Arthur wait";

/// Hint shown in the HUD corner. It names every key that has no prompt of its
/// own (F, H and the number keys prompt where they apply): add a new key here.
pub fn controls_hint(driving: bool, muted: bool, walking: bool) -> String {
    let movement = if driving {
        "W/S accelerate or reverse | A/D steer | Space brake | F exit | Click to drive"
    } else {
        "WASD move | Shift run | Space jump | Alt crouch | Ctrl crawl\nRoll: Q left | E right | 2 forward | 3 back (tap short, hold 2s for full distance)"
    };
    let sound = if muted { "unmute" } else { "mute" };
    let mut hint = String::from(movement);
    if !driving {
        hint.push_str(&format!("\n{HINT_ITEMS}"));
    }
    hint.push_str(&format!(
        "\nP free camera | C follow | M map | O head lamp | N {sound} | Esc pause / quit\n{HINT_EXTRA}"
    ));
    if walking {
        hint.push_str(&format!("\n{HINT_WALK}"));
    }
    hint
}
/// Shown while the view roams away from the stalker.
pub const HUD_FREE_CAMERA: &str = "FREE CAMERA - P or C: follow the stalker";
pub const HUD_LIFT: &str = "F: lift the full empty";
pub const HUD_STASH: &str = "F: put carried items in the stash";
pub const HUD_RETRIEVE: &str = "F: retrieve the last item from the stash";
/// A few steps from the stash locker, out of F's reach: what F will do there.
pub const HUD_STASH_TIP: &str = "Step up to the stash locker: F puts what you carry in the stash";
pub const HUD_RETRIEVE_TIP: &str =
    "Step up to the stash locker: F takes back the last thing stored";
pub const HUD_ENTER_VEHICLE: &str = "Press F to enter vehicle";
/// The rescue helicopter's menu by its pad, and the call out in the Zone.
pub const RESCUE_MENU_TITLE: &str = "EXTRACT FROM THE ZONE";
pub const RESCUE_NOTHING: &str = "Nothing of ours is out in the Zone.";
pub const RESCUE_CALL: &str = "H: call the rescue helicopter to fly you out";
pub const RESCUE_FLYING_OUT: &str = "Rescue helicopter: flying out";
pub const RESCUE_WINCHING: &str = "Rescue helicopter: winching";
pub const RESCUE_FLYING_HOME: &str = "Rescue helicopter: flying home";
pub const RESCUE_SETTING_DOWN: &str = "Rescue helicopter: setting down";

/// One numbered line of the rescue helicopter's menu.
pub fn rescue_option(number: usize, title: &str) -> String {
    format!("{number}  {title}")
}
pub const HUD_EXIT_VEHICLE: &str = "Press F to exit vehicle";
/// Aboard a hull the witches' jelly is sinking: out before it has them.
pub const HUD_SUNK_IN_JELLY: &str = "The jelly has the wheels. Get out! (F)";
/// Aboard a hull stopped on a heat patch, its tyres burst: out before it scalds them.
pub const HUD_STUCK_ON_HEAT: &str = "The tyres have burst and the floor is scalding. Get out! (F)";

/// A described thing: its name and a line or two about it.
pub struct Entry {
    pub title: &'static str,
    pub description: &'static str,
}

/// Source for the hangar's baked field-notes poster. Each row is
/// kind | name | look | sound | behaviour; rebake with
/// `python3 tools/bake_hangar_poster.py` after editing.
pub const ANOMALY_POSTER: &str = r#"ANOMALY FIELD NOTES
HARMONT  /  THE ZONE  /  FIELD REFERENCE  /  BIRDS AND INSECTS HUSH NEAR AN ANOMALY; INSECTS IN THE ZONE ONLY
LOOK|SOUND|BEHAVIOUR
MosquitoBald|MOSQUITO BALD|Flattened stems; little else shows.|A low thrum and hiss. Both hush 15 m from its edge.|Yanks and flattens nuts; crushes up to 25 m high.
MeatGrinder|MEAT GRINDER|Spiral stems; carcasses and flies.|Both hush 20 m from its edge even at rest; creaks after feeding.|Nut passes. Wrings the living; rests 600 seconds.
WitchsJelly|WITCH'S JELLY|Dark heaving skin; blue night flames.|Bubbles fizz and pop. Insects hush 8 m from its edge.|Swallows a nut; softens a leg. Stay in and it kills.
BurningFluff|BURNING FLUFF|White tufts drifting on the wind.|Silent. Insects hush 8 m from its edge.|Burns the unsuited; a suit protects.
SilverCobweb|SILVER COBWEB|Some show their threads after 1.5 s within 6 m in dim light.|Dry crackle when torn. Insects hush 6 m from its edge.|Touch stops the heart 180 seconds later.
MerryGhost|MERRY GHOST|Some show a dust devil; calm after.|Rising whistle and a gust. Insects hush 12 m from its edge.|Tosses nuts; kills standing, flings the prone clear.
Shadow|SHADOW|Some cast a tyre's shadow toward the sun.|Silent. Insects hush 8 m from its edge.|Harmless.
Lightning|GREEN LIGHTNING|Lilac sparks, then bolts; glass streaks.|Rising buzz, crack, thunder. Around each strike, both hush 30 m from its edge.|Strikes every 9 s, even nuts; the prone are safe.
HeatPatch|HEAT PATCH|Wavering air over cracked, dry soil.|A whine; grass crackles underfoot. Insects hush 12 m from its edge.|A nut glows. Flesh scorches after 2.5 seconds.
CrawlingShimmer|CRAWLING SHIMMER|Some drift as a refracting lump of air.|Ticks like a clock. Insects hush 10 m from its edge.|Takes whatever moves; hold perfectly still.
SOME GIVE NO SIGN UNTIL SOMETHING FALLS IN.  WATCH THE GROUND.  TEST WITH A NUT.  COME BACK ALIVE."#;

pub const ARTIFACT_READOUT_LABEL: &str = "RECOVERED ARTIFACT";

pub const ARTIFACT_COPY: [Entry; 14] = [
    Entry {
        title: "Death Lamp",
        description: "A cylinder that emits invisible radiation lethal to living things within its range.",
    },
    Entry {
        title: "Golden Sphere / Golden Ball",
        description: "A heavy, warm sphere said to reveal a person's deepest true desire and grant it, with a human sacrifice required to bypass its guardian anomaly.",
    },
    Entry {
        title: "Itcher",
        description: "Proximity can cause severe distress, panic, aggression, and uncontrollable barking or howling in animals and humans.",
    },
    Entry {
        title: "Lobster Eyes",
        description: "Glassy, iridescent spheres whose optical properties remain unexplained.",
    },
    Entry {
        title: "Spinning Ring / Perpetual Ring",
        description: "A white metal ring that spins endlessly on a flat surface without visible friction or energy loss.",
    },
    Entry {
        title: "Sponge",
        description: "A porous object believed to absorb and neutralize certain Zone toxins or radiation.",
    },
    Entry {
        title: "White Ring / Rattling Napkin",
        description: "A strange, non-reactive curiosity; no reliable practical use has been discovered.",
    },
    Entry {
        title: "Wriggling Magnet",
        description: "A magnetic object that vibrates and oscillates continuously despite having no visible power source.",
    },
    Entry {
        title: "Black Spark / Black Spray",
        description: "A black bead or droplet that absorbs and delays light, making movement appear visually out of step.",
    },
    Entry {
        title: "Bracelet",
        description: "A metallic ring that emits radiation or stimulates biological processes, affecting health and metabolism.",
    },
    Entry {
        title: "Empty / Spacer",
        description: "Two copper discs held about eighteen inches apart; the empty gap resists forces trying to close or separate them.",
    },
    Entry {
        title: "Full Empty",
        description: "An Empty containing luminous blue fluid within the gap. It is rarer, heavier, and less understood than a standard Empty.",
    },
    Entry {
        title: "Pins & Needles",
        description: "Small crystalline or metallic objects that emit faint colored flashes or magnetic pulses; their purpose is unknown.",
    },
    Entry {
        title: "So-So / Etak",
        description: "Small black cylinders or discs called batteries. They generate endless electricity and can self-replicate under certain conditions.",
    },
];

/// Hover descriptions: kind labels.
pub const KIND_LANDMARK: &str = "Landmark";
pub const KIND_SITE: &str = "Site";
pub const KIND_BUILDING: &str = "Building";
pub const KIND_FIXTURE: &str = "Hangar fixture";
pub const KIND_SWAMP: &str = "Swamp";
pub const KIND_LAKE: &str = "Lake";
pub const KIND_COAST: &str = "Coast";
pub const KIND_WILDLIFE: &str = "Wildlife";
pub const KIND_MUTANT: &str = "Mutant";
pub const KIND_MACHINE: &str = "Machine";
pub const KIND_VEHICLE: &str = "Vehicle";
pub const KIND_AIRCRAFT: &str = "Aircraft";
pub const KIND_GUARD: &str = "Cordon guard";
pub const KIND_TOWNSFOLK: &str = "Townsperson";
pub const KIND_PASSAGE: &str = "Hidden passage";
pub const KIND_ARTIFACT: &str = "Recovered artifact";
pub const KIND_ZONE_ARTIFACT: &str = "Artifact";
pub const KIND_EXPEDITION: &str = "Institute expedition";
pub const KIND_LEFT_BEHIND: &str = "Left in the Zone";

pub const UNEXPLORED_DESCRIPTION: &str =
    "Not surveyed yet. Get within 150 m on foot or by car to learn what it is.";

pub fn unexplored(kind: &str) -> String {
    format!("Unexplored {}", kind.to_lowercase())
}

pub const TOWN: Entry = Entry {
    title: "New Harmont",
    description: "The clean districts around the old square, where the evacuated and the UN staff live as far from the Zone as the town allows.",
};

/// Indexed like the world's site kinds.
pub const SITE_COPY: [Entry; 24] = [
    Entry {
        title: "International Institute",
        description: "Thirteen storeys on the Perimeter itself. From its leaded top-floor windows you can see almost the whole Zone.",
    },
    Entry {
        title: "The Borscht",
        description: "A sagging two-storey tavern at the edge of town where stalkers drink. The back room buys what came out of the Zone last night, and the police know it.",
    },
    Entry {
        title: "The Old Borscht",
        description: "Ernest's first bar, gutted in a police raid. He reopened down the lane; the broken sign still hangs over the door.",
    },
    Entry {
        title: "Plague Quarter",
        description: "The streets nearest the Zone, abandoned by all but a few holdouts. The dead have been known to come home here.",
    },
    Entry {
        title: "Evacuated house",
        description: "Left the day of the Visitation, with the table still laid. Nobody came back for the furniture.",
    },
    Entry {
        title: "Schoolhouse",
        description: "Desks still in rows, and a clock stopped at the hour of the Visitation.",
    },
    Entry {
        title: "Cemetery",
        description: "A toppled cross over disturbed earth. Locals say not everyone here stayed buried.",
    },
    Entry {
        title: "Abandoned Suburbs",
        description: "Crumbling houses and overgrown yards just inside the Perimeter. Stalkers crawl through the drainage ditches; mosquito balds wait in the lanes.",
    },
    Entry {
        title: "Old Factory",
        description: "Rusted machinery and trenches on the near side of the Zone. Hell slime pools in the pits, and the ground is heavy in places.",
    },
    Entry {
        title: "Brick factory",
        description: "Gutted kilns and a collapsed drying hall under a chimney wrapped in dangling cable.",
    },
    Entry {
        title: "Grain silos",
        description: "Concrete silos whose grain turned to fine grey ash overnight.",
    },
    Entry {
        title: "Substation",
        description: "Dead transformers that sometimes spark, though the lines carry no current.",
    },
    Entry {
        title: "Abandoned substation",
        description: "A switchyard of rusted transformers and sagging lines. Compasses spin near its busbars.",
    },
    Entry {
        title: "Broken Asphalt Highway",
        description: "The cracked main road from the Institute gate into the middle of the Zone. The air shimmers over it like heat, even in winter.",
    },
    Entry {
        title: "The Garage",
        description: "A ruined transport depot halfway in. Red used it as a staging point; silver cobweb hangs in its corners.",
    },
    Entry {
        title: "Motor pool",
        description: "A repair shop abandoned mid-job; tools still lie where the mechanics dropped them.",
    },
    Entry {
        title: "Railway embankment",
        description: "An overgrown rail bed, raised above the anomalies. Stalkers follow it to slip past the worst of them.",
    },
    Entry {
        title: "Locomotive",
        description: "An engine stopped where its crew left it. The rails hum before a storm.",
    },
    Entry {
        title: "The Marsh",
        description: "Treacherous wetland deep inside. Toss a nut before every step: witches' jelly lies in the pools.",
    },
    Entry {
        title: "Witches' jelly flats",
        description: "Grey mud that eats through boots and bone alike. Nothing grows here but dead trunks.",
    },
    Entry {
        title: "The Ridge",
        description: "Bare rocky hills beyond the marsh, overlooking the quarry basin. Jolly ghosts spin in the hollows.",
    },
    Entry {
        title: "Crater amphitheater",
        description: "A bowl of glassy slag pressed into the earth, terraced like seats around a stage no one built.",
    },
    Entry {
        title: "Quarry rim",
        description: "The narrow way down into the pit. The Meat Grinder waits at the bottleneck; someone always goes first.",
    },
    Entry {
        title: "The Golden Sphere",
        description: "At the bottom of the old quarry: the wish machine. Happiness for everybody, free, and no one will go away unsatisfied.",
    },
];

pub const DERAILED_TRAIN: Entry = Entry {
    title: "Derailed train",
    description: "A freight train thrown off the embankment. Its cargo was never claimed.",
};
pub const HANGAR: Entry = Entry {
    title: "Institute hangar",
    description: "Base camp on the Harmont side: the workshop, the map board, the boot and the recovered artifacts. The Zone's creatures stay out.",
};
pub const LOCKER: Entry = Entry {
    title: "Stash locker",
    description: "A steel locker against the hangar wall. F beside it leaves what you carry; with empty hands, F takes the last thing back.",
};
pub const CHECKPOINT: Entry = Entry {
    title: "UN checkpoint",
    description: "Sandbags, a turnstile and a watchtower. Passes are checked here on the way to the Perimeter gate; beyond it, the Zone begins.",
};
pub const YARD: Entry = Entry {
    title: "Hangar yard",
    description: "Walled, level staging ground around the hangar, kept clear for the car.",
};
pub const QUARRY: Entry = Entry {
    title: "The Quarry",
    description: "The vast excavation at the far end of the Zone, with the Golden Sphere at the bottom of its deepest pit.",
};
pub const BALD_HILL: Entry = Entry {
    title: "Bald hill",
    description: "A scorched mound where nothing has grown since the Visitation.",
};
pub const STAGNANT_FLATS: Entry = Entry {
    title: "Stagnant flats",
    description: "A sunken, waterlogged lowland. Fog settles here first.",
};
pub const SWAMP: Entry = Entry {
    title: "Swamp",
    description: "Shallow pools between mossy hummocks. Wade with care: the mud keeps what it takes.",
};
pub const LAKE: Entry = Entry {
    title: "Lake",
    description: "A broad basin lake beyond the quarry, past the edge of the map.",
};
pub const COAST: Entry = Entry {
    title: "Coast",
    description: "The grey southern sea at the edge of the Zone.",
};
pub const VEHICLE: Entry = Entry {
    title: "Armored vehicle",
    description: "The stalkers' armored car. Press F beside it to get in, then click to drive.",
};
pub const GUARD: Entry = Entry {
    title: "UN soldier",
    description: "One of the international cordon's sentries, pacing beside the opening and watching who comes through.",
};
pub const PATROL: Entry = Entry {
    title: "UN patrol car",
    description: "A white armored car of the international forces, driving the length of the Perimeter wall on the Harmont side.",
};
pub const CARRIER: Entry = Entry {
    title: "Institute carrier",
    description: "The International Institute's tracked carrier, the only vehicle that enters the Zone on official papers. It goes out with an expedition, comes back with samples, and is hosed down twice.",
};
pub const HELICOPTER: Entry = Entry {
    title: "Institute helicopter",
    description: "An Institute helicopter on survey, flying back and forth over the Zone from the Institute's roof. The pilots keep high: nobody wants to learn what hangs in the air down there.",
};
pub const RESCUE_HELICOPTER: Entry = Entry {
    title: "Rescue helicopter",
    description: "The hangar's own heavy lifter. Stand by it to send it for anything of ours stuck in the Zone; out there on Institute business, press H and it comes for you.",
};
pub const HELIPAD: Entry = Entry {
    title: "Helipad",
    description: "Steel plates laid east of the hangar for the rescue helicopter. What it brings back on the cable is set down just north of it.",
};
pub const SWEEPER: Entry = Entry {
    title: "Street sweeper",
    description: "Harmont's sweeper, brushing the dust off New Harmont's avenue. Nobody in town asks where the dust comes from.",
};
pub const SEDAN: Entry = Entry {
    title: "Harmont sedan",
    description: "Townsfolk about their business between New Harmont, the Institute and the Borscht.",
};
/// Indexed like the townsfolk's roles.
pub const TOWNSFOLK: [Entry; 3] = [
    Entry {
        title: "Institute scientist",
        description: "One of the International Institute's researchers, walking between the town and the labs. They pay well for what the Zone gives up, as long as nobody asks where it came from.",
    },
    Entry {
        title: "Factory worker",
        description: "A hand from one of Harmont's plants on his way along the block. The town's factories have done well since the Visit, and nobody there likes to say why.",
    },
    Entry {
        title: "Construction worker",
        description: "New Harmont keeps building: offices for the Institute, flats for its staff. The work never stops, though the ground under the town is said to move.",
    },
];
pub const AMBULANCE: Entry = Entry {
    title: "Ambulance",
    description: "An old ambulance running between the Institute and the Borscht. It is seldom in a hurry: by the time anyone sends for it from the Zone, there is rarely anything left to hurry for.",
};
pub const FIRE_TRUCK: Entry = Entry {
    title: "Fire engine",
    description: "Harmont's fire engine, doing its rounds of the ring street with the ladder strapped down. Fires in town get put out. Nobody drives out to the ones in the Zone.",
};
pub const PANEL_VAN: Entry = Entry {
    title: "Black panel van",
    description: "A black van with a skull on its flank, between the Borscht and the Institute. Its owner says it carries amplifiers. The customs men stopped looking a long time ago.",
};
pub const CRAWL_HOLE: Entry = Entry {
    title: "Crawl hole",
    description: "Someone has dug under the Perimeter here and let the weeds grow over it. Lie flat (hold Ctrl) to crawl under the wall.",
};
pub const TURRET: Entry = Entry {
    title: "Perimeter gun",
    description: "An automatic UN gun on top of the Perimeter wall. Its green laser sweeps the Zone, and whatever it touches without leave to be there, beast or stalker, it shoots. Near the wall the beam passes overhead; further out, lie flat under it.",
};

pub const GALOSH: Entry = Entry {
    title: "Galosh",
    description: "The Institute's hover platform: an open deck that floats over the Zone at a man's height and more, slow ahead along the marked road. Its course recorder keeps the way it came, so it can fly the same way home.",
};
pub const KIRILL: Entry = Entry {
    title: "Kirill Panov",
    description: "A Soviet physicist at the Institute, and Red's friend. He trusts the Zone a little more than a stalker would.",
};
pub const TENDER: Entry = Entry {
    title: "Tender",
    description: "A lab assistant, along for the ride and sweating in his suit. He stays aboard the galosh.",
};
pub const ARTHUR: Entry = Entry {
    title: "Arthur",
    description: "Vulture Burbridge's son, young and sure of himself, along to see the Golden Sphere. He walks where Red walked, ten paces back. Down! (X) drops him flat; Wait (Z) holds him until Z again.",
};
pub const MARKER: Entry = Entry {
    title: "Marker",
    description: "An iron pole with a red disc: the Institute's marked road into the Zone. Between the markers the way has been tried; past the last one, nobody vouches for anything.",
};

/// Each anomaly kind's short name, indexed like `zone::AnomalyKind`: what
/// the stalker pencils on his map, and K's testing labels.
pub const ANOMALY_NAMES: [&str; 10] = [
    "Mosquito bald",
    "Meat grinder",
    "Witch's jelly",
    "Burning fluff",
    "Silver cobweb",
    "Merry ghost",
    "Shadow",
    "Green lightning",
    "Heat patch",
    "Crawling shimmer",
];

/// Indexed like the world's creature kinds.
pub const CREATURE_COPY: [Entry; 16] = [
    Entry {
        title: "Frostwolf",
        description: "A pale wolf whose breath fogs even in summer. It hunts the hexadeer near the hangar.",
    },
    Entry {
        title: "Hexadeer",
        description: "A six-legged deer, skittish and fast.",
    },
    Entry {
        title: "Skyglider",
        description: "A broad-winged glider that rides the thermals over the Zone.",
    },
    Entry {
        title: "Venom chameleon",
        description: "It clings to its perch and takes on the colors of the light. Do not touch.",
    },
    Entry {
        title: "Hawk",
        description: "Circles high above the open ground.",
    },
    Entry {
        title: "Heron",
        description: "Wades the shallows of the river and the lake.",
    },
    Entry {
        title: "Owl",
        description: "A night hunter; its eyes catch the moonlight.",
    },
    Entry {
        title: "Raven",
        description: "Lands, struts and takes off around the hangar. Clever and watchful.",
    },
    Entry {
        title: "Sparrow",
        description: "Small flocks dart between the bushes.",
    },
    Entry {
        title: "Mutant bovine",
        description: "A hulking grazer. It gives way unless cornered.",
    },
    Entry {
        title: "Chimera",
        description: "A predator stitched from several animals. It stalks, braces and lunges.",
    },
    Entry {
        title: "Fleshdeer",
        description: "Curious and unsettling: it comes close to look at you.",
    },
    Entry {
        title: "Mutt",
        description: "A feral mutant dog. It chases, so keep the car close.",
    },
    Entry {
        title: "Mecha stag",
        description: "A stag of plates and servos that walks out of the middle of the Zone. Nobody built it. It looks at nothing and turns for nothing, east toward the wall.",
    },
    Entry {
        title: "Claw drone",
        description: "A walker on two clawed feet, its sensor head swept back. It comes from the Zone's heart in a file with others and marches on the Perimeter until the guns stop it.",
    },
    Entry {
        title: "Disc walker",
        description: "A flat disc carried on two thin legs. It strides blindly for the wall, through water and over stone, as if something beyond it were calling.",
    },
];

/// Title shown in the pause menu.
pub const PAUSE_TITLE: &str = "PAUSED";
pub const MAP_TITLE: &str = "HARMONT AND THE ZONE";
/// One short line under the map frame at 1280 x 720.
pub const MAP_HINT: &str =
    "M: close | wheel: zoom | arrows: pan | 1-5: ink | drag: draw | Bksp: undo | RMB: pin/erase";
/// The hint while a pin's note is being typed.
pub const MAP_HINT_NOTE: &str = "Type a note | Enter: keep it | Esc: drop the pin";
/// The hint when the map holds as many pins as it can.
pub const MAP_HINT_FULL: &str = "The map holds no more pins: right click one to rub it out";
/// The text cursor after a note being typed.
pub const MAP_NOTE_CARET: &str = "_";
/// A bird on the map, its wings up and down.
pub const MAP_BIRD: [&str; 2] = ["v", "-"];

/// Hint shown in the pause menu.
pub const PAUSE_RESUME: &str = "Resume";
pub const PAUSE_SAVE: &str = "Save";
pub const PAUSE_LOAD: &str = "Load";
pub const PAUSE_SETTINGS: &str = "Settings";
pub const PAUSE_QUIT: &str = "Quit";
pub const PAUSE_CONFIRM: &str = "Are you sure you want to quit?";
pub const PAUSE_CANCEL: &str = "Cancel";
pub const PAUSE_HINT: &str = "Up/Down: choose | Enter: select | Esc: resume | L load | F5 save\nClick to move | Shift+click to queue | Wheel to zoom\nArrows / middle drag to pan | H rescue | Hold T for time-lapse";

// The settings screen (`ui/settings.rs`): its own words are `gt_settings`'.
/// The volume channel of everything the world does, under Master.
pub const VOLUME_EFFECTS: &str = "Effects";
/// The graphics presets, after the crate's own `Auto`; each caps the shadow
/// ladder (`render::governor::PRESET_CAPS`).
pub const GRAPHICS_PRESETS: [&str; 3] = ["Low", "Medium", "High"];

// The Controls tab (`player/controls.rs`): the groups' headers and each action's
// label. The hint above still names the default keys.
pub const CONTROLS_FOOT: &str = "On foot";
pub const CONTROLS_VIEW: &str = "View";
pub const CONTROLS_CAR: &str = "In a vehicle";
pub const ACTION_FORWARD: &str = "Move forward";
pub const ACTION_BACK: &str = "Move back";
pub const ACTION_LEFT: &str = "Move left";
pub const ACTION_RIGHT: &str = "Move right";
pub const ACTION_JUMP: &str = "Jump";
pub const ACTION_ROLL_LEFT: &str = "Roll left";
pub const ACTION_ROLL_RIGHT: &str = "Roll right";
pub const ACTION_ROLL_FORWARD: &str = "Roll forward";
pub const ACTION_ROLL_BACK: &str = "Roll back";
pub const ACTION_INTERACT: &str = "Use (vehicle, stash, lift)";
pub const ACTION_RESCUE: &str = "Call the rescue helicopter";
pub const ACTION_THROW: &str = "Throw the carried thing";
pub const ACTION_DROP: &str = "Put the carried thing down";
pub const ACTION_INVENTORY: &str = "Carried list";
pub const ACTION_NUT: &str = "Throw a nut";
pub const ACTION_PROP: &str = "Take or put down a prop";
pub const ACTION_LAMP: &str = "Head lamp";
pub const ACTION_MAP: &str = "Map";
pub const ACTION_FREE_CAMERA: &str = "Free camera";
pub const ACTION_FOLLOW: &str = "Follow the stalker";
pub const ACTION_MUTE: &str = "Mute";
pub const ACTION_TIME_LAPSE: &str = "Time-lapse (hold)";
pub const ACTION_DRIVE_FORWARD: &str = "Accelerate";
pub const ACTION_DRIVE_BACK: &str = "Reverse";
pub const ACTION_DRIVE_LEFT: &str = "Steer left";
pub const ACTION_DRIVE_RIGHT: &str = "Steer right";
pub const ACTION_BRAKE: &str = "Brake";

// The save menu (`ui/saves.rs`).
pub const SAVE_LOAD_TITLE: &str = "LOAD GAME";
pub const SAVE_SAVE_TITLE: &str = "SAVE GAME";
pub const SAVE_LOAD_HINT: &str = "Up/Down: choose | Enter: load | Del: delete | Esc: back";
pub const SAVE_SAVE_HINT: &str = "Up/Down: choose | Enter: save | Del: delete | Esc: back";
pub const SAVE_CONFIRM_HINT: &str = "Left: yes | Right: no | Enter: answer | Esc: no";
pub const SAVE_DELETE: &str = "Delete";
pub const SAVE_YES: &str = "Yes";
pub const SAVE_NO: &str = "No";
/// After a save's wall-clock time, which the game shows in UTC.
pub const SAVE_UTC: &str = "UTC";
pub const SAVE_CONTINUE: &str = "Continue";
pub const SAVE_AUTOSAVE: &str = "Autosave";
pub const SAVE_NEW_GAME: &str = "New game";
/// An empty slot in the save list.
pub const SAVE_EMPTY: &str = "New save";
/// A slot whose file cannot be read.
pub const SAVE_UNREADABLE: &str = "Unreadable save";
pub const SAVE_CHAPTER_DETAIL: &str = "replay from the briefing";
/// Where a save stands, when it is at no named place.
pub const SAVE_PLACE_ZONE: &str = "the Zone";
pub const SAVE_PLACE_HARMONT: &str = "Harmont";
pub const SAVE_CONFIRM_NEW_GAME: &str = "Start a new game? Anything not saved is lost.";
/// The save list's note while a chapter is under way.
pub const SAVE_CHAPTER_RESTARTS: &str = "A chapter under way is saved from its start";
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A player's save slot, by number.
pub fn save_slot(number: u8) -> String {
    format!("Save {number}")
}

/// A finished chapter, offered to replay.
pub fn save_chapter(number: u8) -> String {
    format!("Chapter {number}")
}

pub fn save_confirm_delete(name: &str) -> String {
    format!("Delete {name}?")
}

pub fn save_confirm_overwrite(name: &str) -> String {
    format!("Save over {name}?")
}

/// Formats the per-run Zone statistics line for the HUD.
/// The HUD's line for a moment after the stalker takes an artifact.
/// What a stalker's stash holds, once taken.
pub const STASH_LOOT: &str = "a stalker's stash: nuts and a flask";

pub fn nuts_left(count: u8) -> String {
    format!("Nuts: {count}")
}

/// The carried list (I): its title, hint, slot names and an empty slot.
pub const INVENTORY_TITLE: &str = "CARRIED";
pub const INVENTORY_HINT: &str =
    "Up/Down or Tab: choose   U: put it down   J: throw it   I or Esc: close";
pub const INVENTORY_SMALL: &str = "Small";
pub const INVENTORY_BIG: &str = "Big";
pub const INVENTORY_EMPTY_SLOT: &str = "-";

/// What a carried prop is called (R, `zone::carry`): the HUD's taken and
/// refusal lines and the carried list.
pub fn prop_title(prop: ZoneProp) -> &'static str {
    use ZoneProp::*;
    match prop {
        Boot | BootSoftened => "Boot",
        BootPair => "Pair of boots",
        GasMask | GasMaskCracked => "Gas mask",
        CeramicContainer => "Ceramic container",
        AmpouleBundle => "Bundle of ampoules",
        CairnStone => "Stone",
        LeadCanister => "Lead canister",
        PapersAndBoards => "Boards",
        MetalScrap => "Scrap metal",
        _ => "Prop",
    }
}

/// The HUD's line when a pickup is refused: the thing stays where it lies.
pub fn pickup_refused(reason: Refusal, title: &str) -> String {
    match reason {
        Refusal::NoRoom => format!("No room to carry {title}"),
        Refusal::HandsFull => format!("Already carrying something big: {title} stays"),
        Refusal::NeedsHelper => format!("{title} is too heavy to lift alone: it needs a helper"),
    }
}

/// The Zone's dressing, by `world::dressing::Sight`.
pub const DRESSING_COPY: [Entry; 16] = [
    Entry {
        title: "Abandoned car",
        description: "Left on the road out in the evacuation. Nobody came back for it.",
    },
    Entry {
        title: "Dead machine",
        description: "An expedition's machine. It got this far, and its crew did not get it home.",
    },
    Entry {
        title: "Rolling stock",
        description: "Wagons stranded on the old line since the Visit. The rust has not touched the wheels.",
    },
    Entry {
        title: "Abandoned",
        description: "Things left where they stood the day everyone ran.",
    },
    Entry {
        title: "Pylon",
        description: "The old power line. No current has run through it for years.",
    },
    Entry {
        title: "Cordon tower",
        description: "A UN watchtower and its searchlight, facing into the Zone.",
    },
    Entry {
        title: "Sensor pole",
        description: "The cordon listens and watches here for anyone going in.",
    },
    Entry {
        title: "Remains",
        description: "Someone walked the wrong way. Whatever killed them is still near.",
    },
    Entry {
        title: "Dead bird",
        description: "Fallen out of the air. Something overhead does not let birds pass.",
    },
    Entry {
        title: "Dropped gear",
        description: "Kit dropped in a hurry. Nobody drops kit here without a reason.",
    },
    Entry {
        title: "Cairn",
        description: "Stones a stalker stacked: the way on from here was walked.",
    },
    Entry {
        title: "Hollow stump",
        description: "Stalkers hide what they cannot carry out in stumps like this one.",
    },
    Entry {
        title: "Glassy tree",
        description: "Dead wood gone hard and cold as glass. It snaps if anything leans on it.",
    },
    Entry {
        title: "Bog",
        description: "Sucking mud. Wading through it is slow, and running is out of the question.",
    },
    Entry {
        title: "Dead grove",
        description: "Trees killed where they stand, all at once, all the same way.",
    },
    Entry {
        title: "Painted mark",
        description: "A stalker's sign on the wall, for whoever comes next.",
    },
];

pub fn thing_laid(title: &str) -> String {
    format!("Put down: {title}")
}

/// What went into the stash; `full` adds that the locker stopped taking things.
pub fn things_stashed(titles: &[&str], full: bool) -> String {
    let line = format!("Stashed: {}", titles.join(", "));
    if full {
        format!("{line}. {STASH_FULL}")
    } else {
        line
    }
}

pub fn thing_taken_from_stash(title: &str) -> String {
    format!("Took from the stash: {title}")
}

pub const STASH_FULL: &str = "The stash is full: the rest stays with you";

pub fn thing_thrown(title: &str) -> String {
    format!("Threw: {title}")
}

pub fn thing_too_heavy(title: &str) -> String {
    format!("{title} is too heavy to throw; U sets it down")
}

pub fn artifact_taken(title: &str) -> String {
    format!("Taken: {title}")
}

pub fn hud_zone_stats(artifacts: u32, anomalies: u32) -> String {
    format!("Artifacts: {artifacts} | Anomalies triggered: {anomalies}")
}

pub const SKY_CLEAR: &str = "Clear";
pub const SKY_HUMID: &str = "Humid";
pub const SKY_OVERCAST: &str = "Overcast";
pub const SKY_RAIN: &str = "Rain";

/// Formats the clock and weather line, e.g. `06:15 | 9 C | 97% humidity | Humid`.
pub fn hud_weather(hour: f32, temperature: f32, humidity: f32, sky: &str) -> String {
    let minutes = (hour * 60.0) as u32 % (24 * 60);
    format!(
        "{:02}:{:02} | {temperature:.0} C | {:.0}% humidity | {sky}",
        minutes / 60,
        minutes % 60,
        humidity * 100.0
    )
}

pub fn hud_fps(fps: f64) -> String {
    format!("FPS: {fps:.0}")
}

/// The stalker's world position in meters (Y is up).
pub fn hud_position(at: [f32; 3]) -> String {
    let [x, y, z] = at;
    format!("X: {x:.1} Y: {y:.1} Z: {z:.1}")
}

/// Chapter 1's title, over its objective line.
pub const CHAPTER_ONE_TITLE: &str = "Chapter 1: The full empty";

/// What to do now in Chapter 1, indexed like `story::Stage`.
pub const CHAPTER_ONE_OBJECTIVES: [&str; 12] = [
    "Kirill and Tender wait by the galosh in the yard. Board it (F).",
    "Fly slow ahead along the markers into the Zone (click ahead on the road).",
    "Stop and hold still until it passes.",
    "Keep along the markers to the last one, the twenty-seventh.",
    "Past the last marker nobody vouches for the way. Throw nuts (G) toward the Garage, find the bald and fly around it.",
    "A bald lies across the way. Fly round it, wide, to the Garage.",
    "Set the galosh down by the Garage and climb off (F).",
    "Find the full empty in the Garage. Mind the pit, and keep Kirill close.",
    "Lift it with Kirill.",
    "Carry the full empty to the galosh, slowly, and load it (F).",
    "Kirill has set the course recorder: the galosh flies the same way home.",
    "Chapter 1 is done.",
];

/// What Red says on reaching each stage, indexed like `story::Stage`.
pub const CHAPTER_ONE_LINES: [&str; 12] = [
    "Red: \"Suits on, visors down. Kirill, you fly. Tender, sit and don't touch anything.\"",
    "Red: \"Slow ahead along the markers. Five meters, no higher.\"",
    "Red: \"Stop. Nobody moves. Not a finger.\"",
    "Red: \"It's gone. Slow ahead.\"",
    "Red: \"Kirill, stop here. From now on, nuts.\"",
    "Red: \"See that? Like a stone. That's a bald. Round it, Kirill, wide.\"",
    "Red: \"There it is. Down, slowly. Tender stays aboard.\"",
    "Red: \"Step where I step, Kirill. Not a pace to the side.\"",
    "Red: \"Careful. Take your side... lift.\"",
    "Red: \"Heavy devil. Sideways, sideways. Don't hurry.\"",
    "Red: \"Course recorder on. Same way back, same speed.\"",
    "",
];

/// Chapter 4's title, over its objective line.
pub const CHAPTER_FOUR_TITLE: &str = "Chapter 4: The Golden Sphere";

/// What to do now in Chapter 4, indexed like `story::expedition::Leg`.
pub const CHAPTER_FOUR_OBJECTIVES: [&str; 10] = [
    "Arthur waits at the Borscht's door after dark. Go to him.",
    "Listen to the plan.",
    "Crawl through the hole under the Perimeter (Ctrl) and stay low under the guns' beams.",
    "Through the dead suburbs. Nuts (G) before every step; never pass between two things.",
    "Over the railway embankment. Whatever drifts behind you, keep going.",
    "Along the marsh. The dry line through the reeds looks easy: that is why it is not.",
    "Over the ridge. If Arthur bolts, drop him at once: Down! (X).",
    "To the quarry's rim, where the way down begins.",
    "Down the ramp to the Sphere.",
    "",
];

/// What Red says on reaching each leg, indexed like `story::expedition::Leg`.
pub const CHAPTER_FOUR_LINES: [&str; 10] = [
    "",
    "Red: \"You walk where I walked, ten paces back. I say down, you drop. I say wait, you wait.\"",
    "Red: \"Flat on your belly, Arthur. The guns see anything taller than a dog.\"",
    "Red: \"Nobody has lived here for thirteen years. Don't touch the walls.\"",
    "Red: \"Up over the rails, and don't look back. Whatever is behind us, let it be.\"",
    "Red: \"It's getting light. Mind the pools: that green shine is jelly.\"",
    "Red: \"Hot here. Feel it on your face? Step where I step.\"",
    "Red: \"There's the quarry. Easy now. Easy.\"",
    "",
    "",
];

/// Arthur, on seeing the Sphere, as he runs for it.
pub const ARTHUR_SHOUT: &str = "Arthur: \"Happiness for everyone... for nothing!\"";
/// Red's words before the Sphere, on a black card.
pub const RED_LAST_WORDS: &str =
    "\"Happiness for everybody, for nothing, and let nobody walk away cheated!\"";
/// The title card as the walk reaches the marsh.
pub const DAWN: &str = "Dawn";
/// Red's prompt while Arthur bolts for a hazard.
pub const SHOUT_DOWN: &str = "Down! (X)";
/// Said when a vehicle or the rescue helicopter is asked for on the walk.
pub const ON_FOOT: &str = "The walk is on foot.";

/// The epilogue's opening cards, once the galosh is home.
pub const CHAPTER_ONE_EPILOGUE: [&str; 2] = [
    "Decontamination: three boiling waters, three lyes. Five hours and ten minutes in the Zone, by the clock outside.",
    "A full empty for the Institute, and a double bonus for the run.",
];

/// The epilogue's evening at the Borscht (`story/evening.rs`), in order:
/// the afternoon, Gutalin and Dick's hint, the news, and Guta in the street.
pub const BORSCHT_EVENING: [&str; 15] = [
    "The Borscht, the afternoon after the run.",
    "Ernest pours without being asked. Red is buying today.",
    "Red: \"Wipe the bar with this stuff, Ernest, and the varnish comes off.\"",
    "Red: \"Kirill says the Zone is a hole into the future. We carry out what falls through.\"",
    "Ernest looks at him a long time, and says nothing.",
    "Evening. Dick Noonan steers Gutalin in, already drunk.",
    "Gutalin: \"The Devil's own goods! Leave them in the Zone, every last one!\"",
    "Gutalin: \"...What was I saying. Ernest! One more, for the love of God.\"",
    "Dick: \"A man at the Metropole is asking about witch's jelly. He'd pay anything.\"",
    "Red: \"Nobody carries that out. Nobody, Dick.\"",
    "Ernest: \"Noonan! Telephone!\"",
    "Dick: \"Kirill Panov died. His heart. They found him in the shower.\"",
    "Red: \"Creon. Go home to Malta. Tonight.\"",
    "Guta: \"My mother says I should see the doctor and be rid of it.\"",
    "Guta: \"What are we going to do now, Red?\"",
];

/// The cut scenes' other captions.
pub const SCENE_THE_ZONE: &str =
    "Beyond the wall, the Zone. Whoever goes in comes back changed, or not at all.";
pub const SCENE_THE_SHIMMER: &str =
    "Over the grass the air trembles, and crawls toward the road. Whatever moves in it dies.";
pub const SCENE_THE_NUT: &str = "Red: \"Wait. Nut.\"";
pub const SCENE_THE_JELLY: &str = "By the door, a pit of witch's jelly. It eats through anything it touches: boots, bone, concrete.";
pub const SCENE_THE_EMPTY: &str = "And three steps from the canisters: a full empty.";
/// Shown in the letterbox while a cut scene plays.
pub const SCENE_SKIP: &str = "Esc / Enter: skip";

/// `render::gpu_check`: the game refuses to crawl on the wrong GPU. `{chosen}` and
/// `{installed}` are filled with the adapter's and the machine's NVIDIA GPU's names.
pub const GPU_BAIL_CPU: &str = "Roadside Picnic found only a software renderer ({chosen}) and would run at about 1 frame per second.\nCheck the graphics driver (for NVIDIA: run nvidia-smi in a terminal; a \"version mismatch\" means reboot after a driver update).\nStart with --allow-slow-gpu (or ROADSIDE_ALLOW_SLOW_GPU=1) to run anyway.";
pub const GPU_BAIL_UNUSABLE_NVIDIA: &str = "Roadside Picnic would run on {chosen}, but this machine has an NVIDIA GPU ({installed}) that Vulkan cannot use, so the game would crawl at about 1 frame per second.\nTry nvidia-smi in a terminal: a \"Driver/library version mismatch\" means reboot after a driver update.\nStart with --allow-slow-gpu (or ROADSIDE_ALLOW_SLOW_GPU=1) to run anyway.";
pub const GPU_WARN_INTEGRATED: &str =
    "Running on the integrated GPU {chosen}: effects stay at the Modest tier.";
/// The title of the desktop dialog the bail-out message appears in.
pub const GPU_BAIL_TITLE: &str = "Roadside Picnic cannot start";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hint_names_every_key_without_a_prompt_of_its_own() {
        let on_foot = controls_hint(false, false, false);
        for key in [
            "WASD",
            "Shift",
            "Space",
            "Alt",
            "Ctrl",
            "Q left",
            "E right",
            "2 forward",
            "3 back",
            "G throw",
            "R take",
            "I carried",
            "U put down",
            "J throw",
            "P free camera",
            "C follow",
            "M map",
            "N mute",
            "Esc pause",
            "Arrows",
            "F5 save",
            "T time-lapse",
            "K show anomalies",
            "V / F7",
        ] {
            assert!(on_foot.contains(key), "the on-foot hint lacks {key}");
        }
    }

    #[test]
    fn the_hint_follows_the_mode() {
        let driving = controls_hint(true, true, false);
        assert!(driving.contains("W/S accelerate") && driving.contains("N unmute"));
        assert!(
            !driving.contains("G throw"),
            "no carrying keys at the wheel"
        );
        assert!(driving.contains("F5 save") && driving.contains("V / F7"));
        assert!(!controls_hint(false, false, false).contains("Arthur"));
        let walking = controls_hint(false, false, true);
        assert!(walking.contains("X Arthur down!") && walking.contains("Z Arthur wait"));
    }
}
