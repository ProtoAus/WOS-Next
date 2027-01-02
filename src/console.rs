// SPDX-License-Identifier: GPL-2.0-or-later
pub mod bindings;
pub mod board;
pub mod browser;
#[cfg(feature = "rooms")]
pub mod chat;
pub mod hud;
pub mod lab;
mod log;
pub mod pad;
pub mod picker;
mod suggestions;
pub mod watch;
pub mod window;
use crate::{pack::*, video::Event};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::Path,
};
use suggestions::Suggestions;
const COMMANDS: &str = "kill exit unbindall key_listboundkeys alias differences host_writeconfig mounts mapmenu photos keybinds hud_edit bindslot maps map spots spot stage bonus main course surflab surfline restart noclip thirdperson firstperson freecam hitboxes quit toggleconsole clear echo help find cvarlist cmdlist bind unbind bindlist exec writeconfig toggle incrementvar set seta screenshot getpos setpos setang viewpos savepos loadpos rewind save_menu sl_save sl_load sl_goto sl_next sl_prev sl_first sl_last sl_del sl_delall run_keep perf +showscores +sl_hold +forward +back +moveleft +moveright +jump +duck +speed +left +right +moveup +movedown";
/// `hitboxes` NAME, its setting, and what it shows. What a match measures with.
const BOXES: [(&str, &str, &str); 4] = [
    (
        "hit",
        "hud_hitboxes",
        "red, what knocks somebody out: swings, hit balls, the bomb",
    ),
    (
        "hurt",
        "hud_hurtboxes",
        "green, what can be hit: riders, and balls for your bat",
    ),
    (
        "collision",
        "hud_collisionboxes",
        "white, what stops at walls: riders, balls, the bomb",
    ),
    (
        "pickup",
        "hud_pickupboxes",
        "yellow, what you have to touch to pick something up",
    ),
];
const VARS: &str = "rider_shell 4806251 rider_trim 3201519 rider_model 1 rider_gear 0 rider_crash 2 rider_breakage 1 rider_crashcam 1 cam_idealdist 128 rider_probe 0 developer 0 volume 0.35 sv_cheats 1 host_timescale 1 cl_drawhud 1 hud_bg_alpha 0.9 hud_boarding 0 hud_boarding_enter 1 hud_boarding_leave 1 hud_boarding_fade 3 hud_boarding_x 0.6646 hud_boarding_y 0.5 con_radius 15 cl_idrive 1 run_prestrafe 1 cl_forwardspeed 450 cl_sidespeed 450 cl_backspeed 450 cl_yawspeed 60 sensitivity 0.5 m_yaw 0.022 m_pitch 0.022 m_rawinput 1 sv_gravity 800 sv_airaccelerate 150 sv_accelerate 5 sv_friction 4 sv_stopspeed 75 sv_maxspeed 260 sv_maxvelocity 3500 pm_noclipspeed 4 fov 95 cl_maxfps 0 cl_autoupdate 1 vid_vsync 0 r_lowlatency 1 vid_multisample 4 vid_width 1920 vid_height 1200 r_wireframe 0 r_fullbright 0 r_drawworld 1 r_drawentities 1 r_drawparticles 1 r_lockpvs 0 mat_specular 1 r_cubeparallax 1 r_waterreflect 1 r_waterrate 144 showfps 0 cl_showpos 0 r_speeds 0 r_budget 0 r_pipelinehud 0 r_frametime 0 net_graph 0 scr_conalpha 0.94 scr_conblur 0 con_width 1000 con_height 600 con_x 460 con_y 152 con_textsize 19 crosshair 1 hud_timer 1 hud_timer_x 0.5 hud_timer_y 0 hud_timer_split 4 save_line 1 run_record 1 run_send 1 tas_prompt 0 run_line 1 name Player name_asked 0 zone_draw 1 zone_draw_dist 0 zone_bonus 1 zone_alpha 0.9 zone_thickness 1.5 zonetype_start_draw 1 zonetype_stage_draw 1 zonetype_checkpoint_draw 1 zonetype_end_draw 1 hud_speed 1 hud_energy 1 hud_strafe 1 hud_board 1 hud_keys 1 hud_fps_x 0 hud_fps_y 0 hud_net_x 0 hud_net_y 1 hud_frametime_x 1 hud_frametime_y 0 hud_budget_x -1 hud_budget_y -1 hud_pipeline_x -1 hud_pipeline_y -1 hud_keys_x 0.8760 hud_keys_y 0.7831 hud_keys_size 1.5 hud_mouse 1 hud_mouse_x 0.7281 hud_mouse_y 0.7831 hud_mouse_span 360 hud_mouse_trail 1 hud_scale 1 hud_speed_x 0.5 hud_speed_y 0.6269 hud_strafe_x 0.5 hud_strafe_y 0.42 hud_board_x 0.5 hud_board_y 0.5 hud_board_fade 3 hud_strafe_minspeed 200 hud_strafe_groundhold 0.12 hud_strafe_strict 1 hud_strafe_orient 1 hud_strafe_smooth 0.2 hud_strafe_band 1 hud_strafe_sens 1 hud_strafe_curve 1 hud_strafe_width 1 hud_strafe_height 1 hud_strafe_size 0 hud_strafe_rates 0 hud_strafe_why 0 hud_strafe_best 0 hud_update -1 hud_round 1 hud_board_grade 1 hud_board_kept 1 hud_board_cost 1 hud_board_words 0 hud_seq_units 1 hud_crosshair 1 hud_speed_show 1 hud_energy_ref 0 joystick 1 joy_yaw 200 joy_pitch 120 joy_curve 1.5 joy_deadzone_look 0.12 joy_deadzone_move 0.15 joy_inverty 0 joy_turnspeed 120 joy_airstrafe 1 joy_air_side 0.3 joy_air_back 40 joy_trigger 0.35 hud_hitboxes 0 hud_hurtboxes 0 hud_collisionboxes 0 hud_pickupboxes 0";
const BINDS: &str = "w +forward s +back a +moveleft d +moveright space +jump ctrl +duck shift +speed q +left e +right mouse1 +left mouse2 +right mwheelup +jump mwheeldown +jump v noclip r restart t rewind tab +showscores k keybinds f6 surflab z save_menu 1 sl_save 2 +sl_hold 4 sl_del f9 screenshot f10 quit ` toggleconsole pad_up sl_save pad_down +sl_hold pad_left sl_prev pad_right sl_next pad_lb +left pad_rb +right pad_a +jump pad_rt +jump pad_b +duck pad_lt +duck pad_x restart pad_y rewind pad_ls +speed pad_back +showscores";
const SOURCE: &[(&str, &str)] = &[
    ("cl_maxfps", "fps_max"),
    ("vid_vsync", "mat_vsync"),
    ("vid_multisample", "mat_antialias"),
    ("pm_noclipspeed", "sv_noclipspeed"),
    ("showfps", "cl_showfps"),
    ("fov", "fov_desired"),
    ("r_wireframe", "mat_wireframe"),
    ("r_fullbright", "mat_fullbright"),
    ("r_drawentities", "r_drawstaticprops"),
    ("r_pipelinehud", "r_pipeline"),
];
fn storage(name: &str) -> &str {
    SOURCE.iter().find(|x| x.1 == name).map_or(name, |x| x.0)
}
fn source(name: &str) -> &str {
    SOURCE.iter().find(|x| x.0 == name).map_or(name, |x| x.1)
}
fn cheat(k: &str) -> bool {
    matches!(
        k,
        "r_wireframe"
            | "r_fullbright"
            | "r_lockpvs"
            | "r_drawworld"
            | "r_drawentities"
            | "host_timescale"
            | "setpos"
            | "setang"
            | "rewind"
    )
}
fn description(k: &str) -> &'static str {
    match storage(k) {
        "sv_airaccelerate" => "Air acceleration during a surf turn.",
        "sv_gravity" => "Downward acceleration in map units/s^2.",
        "sv_friction" => "Friction applied on the ground.",
        "sv_accelerate" => "Ground acceleration.",
        "sv_stopspeed" => "Minimum speed used for friction.",
        "sv_maxspeed" => "Maximum wish speed.",
        "sv_maxvelocity" => "Limit per velocity component.",
        "sv_cheats" => "Allow local diagnostic commands.",
        "host_timescale" => "Simulation time relative to real time.",
        "pm_noclipspeed" => "Flight speed as a multiple of sv_maxspeed.",
        "fov" => "Horizontal field of view at 4:3, expands on wide screens.",
        "sensitivity" => "Mouse sensitivity multiplier.",
        "cl_yawspeed" => "Turn left/right binding speed in degrees per second.",
        "m_yaw" => "Degrees per horizontal mouse count.",
        "m_pitch" => "Degrees per vertical mouse count.",
        "m_rawinput" => "Unscaled relative mouse motion on next launch.",
        "cl_idrive" => "Newest opposing movement or turn key wins. 0 lets both cancel.",
        "run_prestrafe" => "Release held forward binds after the first jump of each start.",
        "cl_maxfps" => "Frame cap; zero disables.",
        "cl_autoupdate" => {
            "Downloaded games only: 1 fetches new releases by itself, 0 never looks. From the next start."
        }
        "rider_shell" | "rider_trim" => {
            "Rider paint: #RRGGBB or decimal RGB (0..16777215). See Rider to pick a colour."
        }
        "joystick" => "Use a controller (0/1). Restart the game to change it.",
        "joy_yaw" => "Controller: degrees per second the right stick turns at most.",
        "joy_pitch" => "Controller: degrees per second the right stick looks up and down at most.",
        "joy_curve" => {
            "Controller: 1 is linear. Higher makes small pushes of the right stick finer."
        }
        "joy_deadzone_look" => "Controller: part of the right stick's way that does nothing.",
        "joy_deadzone_move" => {
            "Controller: part of the left stick's way that does nothing on the ground."
        }
        "joy_inverty" => "Controller: push the right stick up to look down (0/1).",
        "joy_turnspeed" => "Controller: degrees per second of buttons bound to +left and +right.",
        "joy_airstrafe" => {
            "Controller: in the air the left stick is a D-pad. Left and right are all or nothing, forward is off (0/1)."
        }
        "joy_air_side" => "Controller: how far to the side the stick must go to strafe in the air.",
        "joy_air_back" => {
            "Controller: degrees at the bottom middle of the stick where it brakes in the air. 0 never brakes."
        }
        "joy_trigger" => "Controller: how far to pull a trigger before it counts.",
        "hitboxes" => {
            "BattleSurf and BombSurf: show all boxes, or one kind: hit, hurt, collision or pickup. Again to hide."
        }
        "hud_hitboxes" => "Red boxes in BattleSurf and BombSurf: what knocks somebody out.",
        "hud_hurtboxes" => "Green boxes in BattleSurf and BombSurf: what can be hit.",
        "hud_collisionboxes" => "White boxes in BattleSurf and BombSurf: what stops at walls.",
        "hud_pickupboxes" => {
            "Yellow boxes in BattleSurf and BombSurf: what you touch to pick something up."
        }
        "thirdperson" => "Follow your rider. Use firstperson to return or freecam to orbit.",
        "firstperson" => "Return to the player’s eyes.",
        "freecam" => "Toggle mouse orbit without steering. freecam front faces your rider.",
        "rider_crashcam" => "Follow a wreck until the next key or button press.",
        "cam_idealdist" => "Preferred chase and orbit distance in map units.",
        "rider_model" => "Draw animated riders (1) or minimal outlines (0).",
        "rider_gear" => "Rider loadout: 0 bare, 1 pulse tool, 2 pack, 3 both. Cosmetic only.",
        "rider_crash" => "Crash effects: 0 off, 1 light, 2 full (light without Box3D).",
        "rider_breakage" => "Allow hard impacts to release mechanical mounts in Box3D.",
        "rider_probe" => {
            "Visible riders under crosshair: 0 off, 1 fast volumes, 2 exact surface. No damage."
        }
        "r_lowlatency" => {
            "1 reads the mouse as late as possible, 2 also draws one frame at a time: a bit quicker, fewer FPS."
        }
        "vid_multisample" => "MSAA samples at next launch: 1, 2, 4.",
        "vid_vsync" => "Synchronize presentation to the display.",
        "scr_conblur" => "Blur the world behind the console and menus.",
        "mapmenu" => "Open the map picker. Type to search, F2 for key bindings.",
        "photos" => "Open the 4K map checklist. photos [local | online | drafts]",
        "keybinds" => "Edit keys. Scroll up for sensitivity and turn speed. Ctrl+Enter applies.",
        "hud_edit" => "Turn HUD parts on or off, drag them, right-click to put one back.",
        "bindslot" => "Set display column for a bound key: bindslot <key> <1-3>.",
        "volume" => "Master effects level from 0 to 1. Use --no-sound for a silent launch.",
        "scr_conalpha" => "Console panel opacity.",
        "con_radius" => "Console corner radius in pixels.",
        "con_textsize" => "Text height in pixels, also Ctrl+wheel.",
        "con_width" | "con_height" | "con_x" | "con_y" => "Console geometry in pixels.",
        "developer" => "Log local diagnostic state changes.",
        "showfps" => "FPS overlay: 0 off, 1 FPS, 2 FPS and mean frame time (ms).",
        "cl_showpos" => "Show feet, view angles, speed.",
        "r_speeds" => "Visible triangles, draws and sprites.",
        "vid_width" | "vid_height" => {
            "Drawable size in physical pixels. Resize the window to change it."
        }
        "r_budget" => "Stacked frame history: 1 breakdown, 2 stage peaks, 3 draw and UI detail.",
        "r_pipelinehud" => "CPU render stages and GPU queue: 1 timings, 2 history.",
        "r_frametime" => "10 s frame peaks, average FPS, mean ms, 1% and 0.1% lows, worst frame.",
        "net_graph" => "Local ticks: IN states, OUT commands. 1 rates, 2 cadence, 3 catch-up.",
        "hud_bg_alpha" => {
            "HUD panel opacity: 0 transparent, 1 opaque. Text and readings stay visible."
        }
        "cl_drawhud" => "Draw gameplay readouts; cl_showfps is independent.",
        "r_fullbright" => "Ignore surface illumination.",
        "r_wireframe" => "Draw opaque triangles as lines.",
        "mat_specular" => "Show cubemap reflections, Phong and refractive highlights.",
        "r_cubeparallax" => "Fit cubemap reflections to the room they were taken in.",
        "r_waterreflect" => {
            "Water mirrors the real scene: 0 only what is on screen, 1 where the map asks for it, 2 all water and the 3D sky in it."
        }
        "r_waterrate" => {
            "Water reflections drawn per second; they still move with you in between. 0 is every frame."
        }
        "r_lockpvs" => "Keep the current set of visible clusters.",
        "r_drawworld" => "Draw world and brush models.",
        "r_drawentities" => "Draw imported model props.",
        "r_drawparticles" => {
            "Draw ramp and crash sparks, oil, dust, smoke, fire and baked map particles."
        }
        "noclip" => "Toggle free flight. Hold jump to bypass teleports.",
        "restart" | "kill" => "Return to spawn without reloading the level.",
        "mounts" => {
            "List Steam mounts or look up a material/model. WOS_STEAM_ROOTS overrides Steam roots."
        }
        "save_menu" => "Open or close the save window. While open, 1-8 and 0 belong to it.",
        "sl_save" | "savepos" => "Save this moment, or replace save <n>.",
        "sl_load" | "loadpos" => "Load the selected save, or save <n>. The run becomes practice.",
        "+sl_hold" => "Load the selected save and stay there while held.",
        "sl_goto" => "Select and load save <n>.",
        "surflab" => "Open SurfLab: search routes and watch or practise a line.",
        "surfline" => {
            "SurfLab: surfline menu | [find/deep/load/resume/cold/forget] main|N|bN | camera first/chase/start/free/player | pause | slow | replay | submit | off."
        }
        "sl_next" | "sl_prev" | "sl_first" | "sl_last" => "Select another save and go there.",
        "sl_del" => "Remove the selected save, or save <n>.",
        "sl_delall" => "Delete all saves of this map. Asks a second time.",
        "save_line" => {
            "Show the lines of the selected save: 0 never, 1 with the save window or after a load, 2 always."
        }
        "run_record" => {
            "Keep your input with each finished run in runs/ on this computer: mouse, bound keys, view. It stays there unless you set up a sender (run_send)."
        }
        "tas_prompt" => {
            "Open the WOS confirmation form for a new SurfLab best this map session. Never auto-post. 0 off, 1 on."
        }
        "run_send" if cfg!(windows) => "Automatic sender unavailable on Windows.",
        "run_send" => {
            "Let ./sender, if you put one there, send new best times: 1 on, 0 off. Without it nothing is sent."
        }
        "+showscores" => "Leaderboard of this map. Hold it, or tap to keep it open.",
        "name" => {
            "Your name beside your times, and in lobbies if it is up to 10 letters, digits or _."
        }
        "name_asked" => "1 after the first start asked for a name.",
        "run_line" => "Green line of a watched run: 1 while watching, 2 stays afterwards, 0 off.",
        "run_keep" => "Write the recording of the current try now, finished or not.",
        "rewind" => {
            "Go back in your run: strafe keys back and forth, Enter plays on. With seconds (up to 10): jump back so far."
        }
        "alias" => "Define a command alias: alias name \"command; command\".",
        "bind" => "Assign a command to a key.",
        "exec" => "Read a local configuration from cfg/.",
        "hud_timer" => "Show practice time, current stage and splits on courses.",
        "hud_timer_x" | "hud_timer_y" => {
            "Timer anchor (centre X, top Y), from 0 to 1. Y 0 is level with the FPS."
        }
        "hud_timer_split" => "Seconds to keep the last checkpoint or stage split. 0 hides it.",
        "zone_draw" => "Draw timing zone boundaries in the world.",
        "zone_draw_dist" => "Hide zones beyond this distance in map units. 0 is unlimited.",
        "zone_alpha" => "Opacity of zone edges, 0 to 1.",
        "zone_thickness" => "Zone line width in pixels, 0.5 to 8.",
        "zone_bonus" => "Include bonus routes in the zone overlay.",
        "zonetype_start_draw" => "Show start zones (green).",
        "zonetype_stage_draw" => "Show stage zones (blue).",
        "zonetype_checkpoint_draw" => "Show checkpoints (orange).",
        "zonetype_end_draw" => "Show finish zones (red).",
        "hud_speed" => "Display horizontal speed.",
        "hud_energy" => "Energy: 0 hidden, 1 height, 2 signed equivalent speed.",
        "hud_energy_ref" => {
            "Energy zero: 0 last start or stage floor (jump fallback), 1 last jump."
        }
        "hud_strafe" => "Show the ideal turn bar. Aim for the white centre mark.",
        "hud_strafe_x" | "hud_strafe_y" => "Strafe bar anchor (centre X, top Y).",
        "hud_strafe_width" | "hud_strafe_height" => {
            "Multiplier for the strafe bar's length or thickness."
        }
        "hud_strafe_size" => "Strafe text size in pixels; 0 follows hud_scale.",
        "hud_strafe_minspeed" => "Minimum horizontal speed for air and ramp grading.",
        "hud_strafe_groundhold" => "Seconds on ground before switching to the ground target.",
        "hud_strafe_strict" => "Leave an unresolved ramp ungraded instead of using the air target.",
        "hud_strafe_orient" => "Orient ramp normals upward; 0 uses the velocity test.",
        "hud_strafe_smooth" => "Turn window and ideal smoothing time in seconds (minimum 0.02).",
        "hud_strafe_band" => "Error band for full bar travel at sensitivity 4.",
        "hud_strafe_sens" => "Bar travel per unit of error; 4 for the original response.",
        "hud_strafe_curve" => "Bar travel exponent, 0.2 to 2; 1 is linear.",
        "hud_strafe_rates" => "Show actual and ideal degrees per second above the bar.",
        "hud_strafe_why" => "Explain unavailable strafe targets above the bar.",
        "hud_strafe_best" => "Best speed change per tick: 0 hidden, 1 short, 2 full label.",
        "hud_update" => "Strafe numbers: -1 per command, 0 every frame, positive Hz.",
        "hud_round" => "Strafe number rounding step: 0 off, 1, 2 or 5.",
        "hud_board" => "Grade contacts with surf ramps.",
        "hud_board_words" => "Label the kept percentage and touchdown cost.",
        "hud_seq_units" => "Board cost: 0 speed lost, 1 or 2 signed energy change.",
        "hud_boarding" => "Show ramp entry and exit speed / energy. Default: off.",
        "hud_boarding_enter" => "Include the Enter line when hud_boarding is on.",
        "hud_boarding_leave" => "Include the Leave line when hud_boarding is on.",
        "hud_keys" => "Show movement keys, turn bars, crouch and jump.",
        "hud_keys_size" => "Key block and mouse panel size, from 1 to 2.",
        "hud_keys_x" => "Key block anchor, 0 = automatic right alignment.",
        "hud_keys_y" => "Key block vertical position, 0 to 1.",
        "hud_mouse" => "Show mouse movement beside the key display.",
        "hud_mouse_x" | "hud_mouse_y" => "Mouse panel position; -1 attaches to keys.",
        "hud_fps_x" | "hud_fps_y" | "hud_net_x" | "hud_net_y" | "hud_frametime_x"
        | "hud_frametime_y" => {
            "Place of this card in the free space: 0 left or top edge, 1 right or bottom."
        }
        "hud_budget_x" | "hud_budget_y" | "hud_pipeline_x" | "hud_pipeline_y" => {
            "Place of this card, 0 to 1 across the free space; -1 stacks it below the FPS."
        }
        "hud_mouse_span" => "Horizontal degrees across the mouse panel.",
        "hud_mouse_trail" => "Mouse trail in seconds, 0 = dot only.",
        n if n.starts_with("hud_") => "Configure the corresponding HUD readout.",
        n if n.starts_with("cl_") => "Local movement input setting.",
        _ => "Local World of Surf command or display setting.",
    }
}
fn pairs(s: &str) -> BTreeMap<String, String> {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|x| (x[0].into(), x[1].into()))
        .collect()
}
// Keep the original spelling for queries and config files. Parse only on change.
struct Value {
    text: String,
    number: f32,
}
impl Value {
    fn new(text: String) -> Self {
        let number = text.parse().unwrap_or(0.);
        Self { text, number }
    }
}
// Binding lookup folds names (e.g. both Shift keys), but release must not.
#[derive(Clone, Eq, PartialEq)]
enum Button {
    Console,
    Key(i32),
    Named(String),
    Mouse(i32),
    Wheel,
    Pad(i32),
}
fn held_action(word: &str) -> Option<&'static str> {
    let name = word.strip_prefix(['+', '-'])?;
    COMMANDS
        .split_whitespace()
        .find(|cmd| cmd.strip_prefix('+') == Some(name))
}
#[derive(Default)]
pub struct Console {
    pub chase: crate::rider::Chase,
    pub level: String,
    vars: BTreeMap<String, Value>,
    log: Option<log::Log>,
    persist_history: bool,
    pub lines_revision: u64,
    pub hud_revision: u64,
    aliases: BTreeMap<String, String>,
    archived: BTreeSet<String>,
    // Defaults of what decides how a player moves. Asked every tick.
    standard: BTreeMap<String, f32>,
    pub selection: Option<usize>,
    selecting: bool,
    pub binds: BTreeMap<String, String>,
    bind_columns: BTreeMap<String, usize>,
    pub bindings: bindings::Bindings,
    pub board: board::Board,
    pub lab: lab::Lab,
    pub watch: watch::Bar,
    pub hud: hud::Editor,
    pub pad: pad::Pad,
    // Physical press order, including alternates. Key-up removes only its owner.
    held: Vec<(Button, &'static str)>,
    pub actions: VecDeque<String>,
    #[cfg(feature = "rooms")]
    pub room_actions: VecDeque<crate::social::Action>,
    #[cfg(feature = "rooms")]
    pub invited: bool,
    #[cfg(feature = "rooms")]
    pub can_chat: bool,
    #[cfg(feature = "rooms")]
    pub cup_ready: Option<picker::Rect>,
    #[cfg(feature = "rooms")]
    pub(crate) combat: Option<surf_rooms::arena::Mode>,
    #[cfg(feature = "rooms")]
    pub(crate) swings: crate::combat::Buttons,
    #[cfg(feature = "rooms")]
    pub room_draft: Option<chat::Draft>,
    /// What the updater has to say, and whether its key does something.
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub update_hint: Option<(String, bool)>,
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    pub update_key: bool,
    #[cfg(feature = "rooms")]
    pub(crate) spectator: Option<crate::spectator::Controls>,
    pub visible: bool,
    pub photos: Option<crate::photos::Request>,
    pub picker: picker::Picker,
    pub browser: Option<Box<browser::Browser>>,
    /// The save window. Play goes on under it; only its number keys are taken.
    pub saves: bool,
    pub lines: VecDeque<String>,
    history: Vec<String>,
    hpos: usize,
    pub input: String,
    pub cursor: usize,
    pub scroll: usize,
    pub hover: u8,
    windows: window::Windows,
    pub mouse: [f32; 2],
    pub suggestions: Suggestions,
    map_names: Option<Vec<String>>,
    pub dx: f32,
    pub dy: f32,
    pub wheel: bool,
    // Short physical presses survive release until the next practice command.
    // Keep them separate from held owners: HUD queries never consume input.
    pub(crate) taps: [bool; 3], // jump, duck, speed
    pub dirty: bool,
}
fn key(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "left ctrl" | "right ctrl" | "lctrl" | "rctrl" => "ctrl".into(),
        "left shift" | "right shift" | "lshift" | "rshift" => "shift".into(),
        "left alt" | "right alt" | "lalt" | "ralt" => "alt".into(),
        "grave" | "~" => "`".into(),
        "esc" => "escape".into(),
        "enter" => "return".into(),
        ";" => "semicolon".into(),
        "'" => "apostrophe".into(),
        "[" => "leftbracket".into(),
        "]" => "rightbracket".into(),
        "\\" => "backslash".into(),
        "keypad +" => "keypadplus".into(),
        "keypad *" => "keypadmultiply".into(),
        k if k.contains(' ') => k.replace(' ', ""),
        k => k.to_string(),
    }
}
fn valid_key(k: &str) -> bool {
    !k.is_empty()
        && k.chars()
            .all(|c| c.is_ascii_alphanumeric() || "`-_=,./".contains(c))
}
impl Console {
    /// What a key does in the game, for a recorded run. Custom text stays out.
    pub fn bound(&self, e: &Event) -> Option<&str> {
        let command = self.binds.get(&event_key(e, &key(&e.name())))?;
        let known = COMMANDS.split_whitespace().any(|c| c == command);
        Some(if known { command } else { "other" })
    }
}
fn event_key(e: &Event, name: &str) -> String {
    match e.kind {
        6 | 7 => format!(
            "mouse{}",
            match e.key {
                2 => 3,
                3 => 2,
                n => n,
            }
        ),
        8 if e.dy > 0. => "mwheelup".into(),
        8 => "mwheeldown".into(),
        12 | 13 => pad::bind_name(e.key).unwrap_or("pad").into(),
        _ => name.into(),
    }
}
fn safe_name(n: &str) -> Result<String> {
    let n = n.strip_suffix(".cfg").unwrap_or(n);
    check(
        !n.is_empty()
            && n.len() < 65
            && n.chars()
                .all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '-'),
        "exec/writeconfig accepts a plain cfg name only",
    )?;
    Ok(format!("cfg/{n}.cfg"))
}
fn split(line: &str) -> Vec<&str> {
    let mut quoted = false;
    let mut start = 0;
    let mut out = vec![];
    for (i, c) in line.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && line[i..].starts_with("//") {
            out.push(&line[start..i]);
            return out;
        } else if !quoted && c == ';' {
            out.push(&line[start..i]);
            start = i + 1;
        }
    }
    out.push(&line[start..]);
    out
}
fn clean(line: &str) -> String {
    line.chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(512)
        .collect()
}
/// Automatic saves write every default. Lines that only repeat a default that
/// has changed since: the always-on speed split and the lower timer. Do not
/// rewrite the file or override explicit autoexec, manual or new settings.
fn former_defaults(filename: &str, data: &str) -> &'static [&'static str] {
    const FORMER: [&str; 2] = ["seta hud_timer_y \"0.0405\"", "seta hud_boarding \"1\""];
    if filename != "cfg/config.cfg" || !data.starts_with("// WOS Next local settings\n") {
        &[]
    } else if data.lines().any(|l| l.starts_with("seta hud_keys_size ")) {
        &FORMER[..1]
    } else {
        &FORMER
    }
}

impl Console {
    pub fn new(level: &str, practice: bool) -> Self {
        Self::init(level, practice, None, false)
    }
    pub fn logged(level: &str, practice: bool, limit: u64, append: bool, history: bool) -> Self {
        let log = log::Log::start(limit, append)
            .inspect_err(|e| eprintln!("console logging disabled: {e}"))
            .ok();
        Self::init(level, practice, log, history)
    }
    fn init(level: &str, practice: bool, log: Option<log::Log>, persist_history: bool) -> Self {
        let mut c = Self {
            vars: pairs(VARS)
                .into_iter()
                .map(|(k, v)| (k, Value::new(v)))
                .collect(),
            standard: pairs(VARS)
                .into_iter()
                .filter(|(k, _)| k.starts_with("sv_") || k == "host_timescale")
                .map(|(k, v)| (k, v.parse().unwrap_or(0.)))
                .collect(),
            log,
            persist_history,
            binds: pairs(BINDS),
            ..Self::default()
        };
        if persist_history {
            c.history = log::read_history();
            c.hpos = c.history.len();
        }
        c.enter_level(level, practice);
        c
    }
    pub fn enter_level(&mut self, level: &str, practice: bool) {
        let c = self;
        let mission = c.browser.as_mut().and_then(|b| b.story.pending.take());
        c.release();
        #[cfg(feature = "rooms")]
        {
            c.room_draft = None;
            c.spectator = None;
            c.combat = None;
            c.can_chat = false;
            c.room_actions
                .retain(|a| !matches!(a, crate::social::Action::Say(_)));
        }
        c.visible = false;
        c.photos = None;
        c.chase.dismiss();
        c.bindings = bindings::Bindings::default();
        c.board.leave_level();
        c.lab.leave_level();
        c.watch = watch::Bar::default();
        c.hud.close();
        let preview = c.picker.preview;
        c.picker = picker::Picker::default();
        c.picker.preview = preview;
        c.actions.clear();
        if let Some((map, track)) = mission
            && practice
            && map.eq_ignore_ascii_case(level)
        {
            c.actions.push_back(browser::story::start(track));
        }
        c.scroll = 0;
        c.level = level.to_string();
        if level.is_empty() {
            c.log("WOS NEXT    /    Map picker    /    Vulkan");
            c.log("Add trusted .bsp files to maps/ and press F5 to refresh.");
            return;
        }
        c.log(&format!("WOS NEXT    /    {level}    /    Vulkan"));
        if practice {
            c.log("Practice: R retry, main, stage <n>, bonus <n>, course. V toggles noclip.");
        }
        c.log("Esc opens the map picker. Use ` for the console. Type mapmenu to browse.");
        c.log("Type any part of a name. Up/Down select, Tab completes. Try cl_showfps 1.");
    }
    pub fn startup(&mut self) {
        for name in ["config", "autoexec"] {
            if Path::new(&format!("cfg/{name}.cfg")).exists() {
                self.run(&format!("exec {name}"));
            }
        }
        self.dirty = false;
    }
    pub fn commands(&self) -> Vec<String> {
        let mut names: BTreeSet<_> = self
            .vars
            .keys()
            .chain(self.aliases.keys())
            .cloned()
            .collect();
        for &(_, s) in SOURCE {
            names.insert(s.into());
        }
        for word in COMMANDS.split_whitespace() {
            names.insert(word.into());
            if let Some(m) = word.strip_prefix('+') {
                names.insert(format!("-{m}"));
            }
        }
        names.into_iter().collect()
    }
    pub fn log(&mut self, s: &str) {
        let s = if log::sensitive(s) {
            "[redacted]".to_owned()
        } else {
            clean(s)
        };
        if let Some(log) = &mut self.log {
            log.send(&s);
        } else {
            eprintln!("{s}");
        }
        self.lines_revision = self.lines_revision.wrapping_add(1);
        self.lines.push_back(s);
        while self.lines.len() > 1024 {
            self.lines.pop_front();
        }
        self.scroll = 0;
    }
    /// The kinds of boxes that are on, the first of BOXES in the lowest bit.
    pub fn boxes(&self) -> u8 {
        let on = |(i, (_, var, _)): (usize, &(&str, &str, &str))| u8::from(self.on(var)) << i;
        BOXES.iter().enumerate().map(on).sum()
    }
    pub fn num(&self, k: &str) -> f32 {
        self.vars.get(storage(k)).map_or(0., |v| v.number)
    }
    pub fn on(&self, k: &str) -> bool {
        self.num(k) != 0.
    }
    /// The name beside a time, from the variable "name".
    pub fn player(&self) -> &str {
        self.vars.get("name").map_or("Player", |v| &v.text)
    }
    /// For a name that was already found valid elsewhere.
    #[cfg(feature = "rooms")]
    pub fn rename(&mut self, name: &str) {
        self.dirty |= self.set("name", name, true).is_ok();
    }
    /// Whether a setting of the movement is as every run has it.
    pub fn standard(&self, k: &str) -> bool {
        self.standard.get(k).is_none_or(|n| *n == self.num(k))
    }
    #[cfg(feature = "rooms")]
    pub fn set_spectating(&mut self, active: bool) {
        if active != self.spectator.is_some() {
            // No held movement, pending wheel jump or look crosses the boundary.
            self.release();
            self.chase.dismiss();
            self.spectator = active.then(Default::default);
        }
    }
    pub fn captured(&self) -> bool {
        #[cfg(feature = "rooms")]
        if self.room_draft.is_some() {
            return true;
        }
        self.windowed() || self.watch.open && !self.watch.look
    }
    /// A run is shown from now on. The keys held for playing do nothing in it.
    pub fn open_viewer(&mut self) {
        self.release();
        self.watch.show(false);
        self.watch.show(true);
    }
    /// A window with a pointer is open, not just the viewer's bar.
    pub fn windowed(&self) -> bool {
        self.visible
            || self.picker.open
            || self.bindings.open
            || self.board.pinned
            || self.hud.open
            || self.lab.open
    }
    pub fn down(&self, k: &str) -> bool {
        let opposite = match k {
            "+left" => "+right",
            "+right" => "+left",
            "+moveleft" => "+moveright",
            "+moveright" => "+moveleft",
            "+forward" => "+back",
            "+back" => "+forward",
            "+moveup" => "+movedown",
            "+movedown" => "+moveup",
            _ => return self.held.iter().any(|(_, action)| *action == k),
        };
        // HUD queries this too, often many times between commands. No
        // variable lookup unless both directions are actually held.
        let mut overridden = false;
        for &(_, action) in self.held.iter().rev() {
            if action == k {
                return !overridden || !self.on("cl_idrive");
            }
            overridden |= action == opposite;
        }
        false
    }
    /// What the turn buttons and keys do, in degrees per second. Left is
    /// positive. A controller's shoulder buttons have a speed of their own.
    pub fn turning(&self) -> f32 {
        let speed = |action: &str| {
            if !self.down(action) {
                return 0.;
            }
            let owner = self.held.iter().rev().find(|(_, a)| *a == action);
            let pad = matches!(owner, Some((Button::Pad(_), _)));
            self.num(if pad { "joy_turnspeed" } else { "cl_yawspeed" })
        };
        speed("+left") - speed("+right")
    }
    pub(crate) fn release_forward(&mut self) {
        self.held.retain(|(_, action)| *action != "+forward");
    }
    pub fn describe(&self, k: &str) -> &'static str {
        description(k)
    }
    fn print_var(&mut self, k: &str) {
        let k = storage(k);
        let defaults = pairs(VARS);
        let def = defaults.get(k).map_or("", String::as_str);
        let value = &self.vars[k].text;
        self.log(&format!(
            "\"{}\" = \"{value}\" ( def. \"{def}\" )",
            source(k)
        ));
        let flags = if cheat(k) {
            "cheat"
        } else if k.starts_with("sv_") {
            "replicated"
        } else {
            "archive"
        };
        let limits = match k {
            "fov" => " [40..150]",
            "cam_idealdist" => " [48..320]",
            "rider_crashcam" => " [0,1]",
            "cl_maxfps" => " [0..2000]",
            "showfps" | "r_pipelinehud" | "save_line" | "run_line" | "r_lowlatency" => " [0,1,2]",
            "name" => " [1..24 letters]",
            "r_budget" | "net_graph" => " [0,1,2,3]",
            "sv_cheats"
            | "cl_idrive"
            | "run_prestrafe"
            | "r_frametime"
            | "hud_board_words"
            | "hud_timer"
            | "zone_draw"
            | "run_record"
            | "run_send"
            | "tas_prompt"
            | "zone_bonus"
            | "zonetype_start_draw"
            | "zonetype_end_draw"
            | "zonetype_checkpoint_draw"
            | "zonetype_stage_draw" => " [0,1]",
            "hud_timer_x" | "hud_timer_y" | "zone_alpha" => " [0..1]",
            "hud_timer_split" => " [0..60]",
            "zone_draw_dist" => " [0..131072]",
            "zone_thickness" => " [0.5..8]",
            "con_radius" => " [0..50]",
            "host_timescale" => " [0.01..5]",
            "scr_conalpha" | "hud_bg_alpha" | "volume" => " [0..1]",
            "con_width" => " [440..8192]",
            "con_height" => " [220..8192]",
            "con_x" | "con_y" => " [0..8192]",
            "con_textsize" => " [12..38]",
            "hud_scale" => " [0.4..2.5]",
            "hud_update" => " [-1..32000]",
            "hud_strafe_best" | "hud_seq_units" => " [0,1,2]",
            "hud_round" => " [0,1,2,5]",
            "hud_boarding" | "hud_keys_x" | "hud_keys_y" | "hud_fps_x" | "hud_fps_y"
            | "hud_net_x" | "hud_net_y" | "hud_frametime_x" | "hud_frametime_y" => " [0..1]",
            "hud_keys_size" => " [1..2]",
            "hud_mouse_x" | "hud_mouse_y" | "hud_budget_x" | "hud_budget_y" | "hud_pipeline_x"
            | "hud_pipeline_y" => " [-1..1]",
            "hud_mouse_trail" => " [0..2]",
            "hud_mouse_span" => " [5..3600]",
            "sv_gravity" | "sv_maxspeed" | "sv_maxvelocity" => " [1..32000]",
            "m_pitch" | "m_yaw" => " [-1..1]",
            "vid_multisample" => " [1,2,4]",
            "vid_width" | "vid_height" => " [read only]",
            _ if defaults.contains_key(k) => " [0..32000]",
            _ => "",
        };
        self.log(&format!("  {flags}{limits}   {}", description(k)));
    }
    fn set(&mut self, k: &str, value: &str, archive: bool) -> Result<()> {
        let k = storage(k);
        check(!cheat(k) || self.on("sv_cheats"), "requires sv_cheats 1")?;
        check(
            !k.is_empty()
                && k.len() < 64
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "invalid variable name",
        )?;
        check(
            !COMMANDS.split_whitespace().any(|s| s == k),
            "reserved command",
        )?;
        if ["vid_width", "vid_height"].contains(&k) {
            check(
                self.vars[k].text == value,
                "resize the window to change the output size",
            )?;
            return Ok(());
        }
        let defaults = pairs(VARS);
        // Keep one numeric representation in both the fast cvar and config.
        let rgb;
        let value = if matches!(k, "rider_shell" | "rider_trim")
            && let Some(hex) = value.strip_prefix('#')
        {
            check(
                hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
                "expected a six-digit colour, e.g. #37B5FF",
            )?;
            rgb = u32::from_str_radix(hex, 16)?.to_string();
            rgb.as_str()
        } else {
            value
        };
        if k == "wos_profile" {
            check(
                value.is_empty()
                    || (matches!(value.len(), 8 | 12)
                        && value.bytes().all(|b| b.is_ascii_hexdigit())),
                "Enter an 8-digit public lobby mark or 12-digit WOS handle",
            )?;
            if let Some(b) = self.browser.as_mut() {
                b.story.public.set(value);
                b.story.standings = false;
                b.changed();
            }
        } else if k == "name" {
            let fits = (1..=24).contains(&value.len()) && value.trim() == value;
            let plain = value.bytes().all(|b| (32..127).contains(&b));
            check(fits && plain, "name expects 1 to 24 plain letters")?;
        } else if defaults.contains_key(k) {
            let n = value.parse::<f32>()?;
            let (lo, hi) = match k {
                "host_timescale" => (0.01, 5.),
                "rider_shell" | "rider_trim" => {
                    check(
                        value.parse::<u32>().is_ok_and(|x| x <= 0xffffff),
                        "expected a decimal RGB colour from 0 to 16777215",
                    )?;
                    (0., 16777215.)
                }
                "rider_gear" => {
                    check(n.fract() == 0., "expected gear id 0..3")?;
                    (0., 3.)
                }
                "con_radius" => (0., 50.),
                "sv_cheats" => {
                    check(matches!(value, "0" | "1"), "sv_cheats expects 0 or 1")?;
                    (0., 1.)
                }
                "con_width" => (440., 8192.),
                "con_height" => (220., 8192.),
                "con_x" | "con_y" => (0., 8192.),
                "con_textsize" => (12., 38.),
                "fov" => (40., 150.),
                "cam_idealdist" => (48., 320.),
                "hud_scale" => (0.4, 2.5),
                "hud_update" => (-1., 32000.),
                "rider_crash" | "rider_probe" | "hud_strafe_best" | "hud_seq_units" => {
                    check(matches!(n, 0. | 1. | 2.), &format!("{k} expects 0, 1 or 2"))?;
                    (0., 2.)
                }
                "hud_round" => {
                    check(
                        matches!(n, 0. | 1. | 2. | 5.),
                        "hud_round expects 0, 1, 2 or 5",
                    )?;
                    (0., 5.)
                }
                "cl_idrive"
                | "rider_model"
                | "rider_breakage"
                | "rider_crashcam"
                | "run_prestrafe"
                | "hud_board_words"
                | "hud_timer"
                | "zone_draw"
                | "run_record"
                | "run_send"
                | "tas_prompt"
                | "zone_bonus"
                | "zonetype_start_draw"
                | "zonetype_end_draw"
                | "zonetype_checkpoint_draw"
                | "zonetype_stage_draw" => {
                    check(n.fract() == 0., "expected 0 or 1")?;
                    (0., 1.)
                }
                "hud_timer_x" | "hud_timer_y" | "zone_alpha" | "hud_strafe_x" | "hud_strafe_y" => {
                    (0., 1.)
                }
                "hud_strafe_width" | "hud_strafe_height" => (0., 8.),
                "hud_strafe_curve" => (0., 2.),
                "hud_strafe_smooth" | "hud_strafe_groundhold" => (0., 10.),
                "hud_strafe_size" => (0., 28.),
                "hud_timer_split" => (0., 60.),
                "zone_draw_dist" => (0., 131072.),
                "zone_thickness" => (0.5, 8.),
                "hud_boarding" | "hud_keys_x" | "hud_keys_y" | "hud_fps_x" | "hud_fps_y"
                | "hud_net_x" | "hud_net_y" | "hud_frametime_x" | "hud_frametime_y" => (0., 1.),
                "hud_keys_size" => (1., 2.),
                "hud_mouse_x" | "hud_mouse_y" | "hud_budget_x" | "hud_budget_y"
                | "hud_pipeline_x" | "hud_pipeline_y" => (-1., 1.),
                "hud_mouse_trail" => (0., 2.),
                "hud_mouse_span" => (5., 3600.),
                "scr_conalpha" | "hud_bg_alpha" | "volume" => (0., 1.),
                "sv_gravity" | "sv_maxspeed" | "sv_maxvelocity" => (1., 32000.),
                "cl_maxfps" => (0., 2000.),
                "net_graph" | "r_budget" | "r_frametime" | "r_pipelinehud" | "save_line"
                | "run_line" | "r_lowlatency" => {
                    check(n.fract() == 0., "expected an integer mode")?;
                    (
                        0.,
                        match k {
                            "r_frametime" => 1.,
                            "r_pipelinehud" | "save_line" | "run_line" | "r_lowlatency" => 2.,
                            _ => 3.,
                        },
                    )
                }
                "showfps" => {
                    check(matches!(n, 0. | 1. | 2.), "cl_showfps expects 0, 1 or 2")?;
                    (0., 2.)
                }
                "m_pitch" | "m_yaw" => (-1., 1.),
                "joystick" | "joy_airstrafe" | "joy_inverty" => {
                    check(n.fract() == 0., "expected 0 or 1")?;
                    (0., 1.)
                }
                "joy_yaw" | "joy_pitch" | "joy_turnspeed" => (0., 1000.),
                "joy_curve" => (0.5, 4.),
                "joy_deadzone_look" | "joy_deadzone_move" => (0., 0.9),
                "joy_air_side" | "joy_trigger" => (0.05, 0.95),
                "joy_air_back" => (0., 180.),
                "vid_multisample" => {
                    check([1., 2., 4.].contains(&n), "choose 1, 2 or 4; restart app")?;
                    (1., 4.)
                }
                _ => (0., 32000.),
            };
            check((lo..=hi).contains(&n), &format!("{k} expects {lo} to {hi}"))?;
        }
        check(!value.contains(['"', '\n', '\r']), "bad value")?;
        // The tick HUD also depends on gravity for its energy readout.
        // Console editing, key edges and pointer motion aren't HUD changes.
        let next = Value::new(value.into());
        if k.starts_with("rider_") && next.number != self.num(k) {
            self.picker.revision = self.picker.revision.wrapping_add(1);
        }
        if (k.starts_with("hud_") || k == "sv_gravity") && next.number != self.num(k) {
            self.hud_revision = self.hud_revision.wrapping_add(1);
        }
        if k == "sv_cheats" && value == "0" && self.on(k) {
            self.hud_revision = self.hud_revision.wrapping_add(1);
            for (name, default) in &defaults {
                if cheat(name) {
                    self.vars.insert(name.clone(), Value::new(default.clone()));
                }
            }
        }
        self.vars.insert(k.into(), next);
        if archive {
            self.archived.insert(k.into());
        }
        self.dirty |= archive;
        if k == "showfps" && self.visible {
            self.log(&format!("cl_showfps = {value}"));
        }
        if self.on("developer") {
            self.log(&format!("{} <- {value}", source(k)));
        }
        if matches!(k, "vid_multisample" | "m_rawinput") && value != defaults[k] {
            self.log("Applied next launch (writeconfig to keep)");
        }
        Ok(())
    }
    pub fn save(&self, name: &str) -> Result<()> {
        let path = safe_name(name)?;
        check(
            !path.eq_ignore_ascii_case("cfg/autoexec.cfg"),
            "autoexec belongs to the player",
        )?;
        fs::create_dir_all("cfg")?;
        let mut data = String::from("// WOS Next local settings\n");
        let defaults = pairs(VARS);
        for (k, v) in &self.vars {
            if !cheat(k)
                && !k.starts_with("sv_")
                && !matches!(k.as_str(), "vid_width" | "vid_height")
                && (defaults.contains_key(k) || self.archived.contains(k))
            {
                data.push_str(&format!("seta {} \"{}\"\n", source(k), v.text));
            }
        }
        for k in pairs(BINDS).keys().filter(|k| !self.binds.contains_key(*k)) {
            data.push_str(&format!("unbind {k}\n"));
        }
        for (k, v) in &self.binds {
            data.push_str(&format!("bind {k} \"{v}\"\n"));
        }
        self.write_slot_overrides(&mut data);
        let tmp = format!("{path}.{}.tmp", std::process::id());
        fs::write(&tmp, data)?;
        fs::rename(tmp, path)?;
        Ok(())
    }
    pub fn run(&mut self, line: &str) {
        self.run_from(line, &Button::Console);
    }
    fn run_from(&mut self, line: &str, button: &Button) {
        if let Err(e) = self.execute(line, 0, &mut 2048, button) {
            self.log(&format!("error: {e}"))
        }
    }
    fn execute(&mut self, line: &str, depth: u8, left: &mut u32, button: &Button) -> Result<()> {
        check(depth < 8, "exec depth")?;
        for command in split(line) {
            let cmd = command.trim();
            if cmd.is_empty() || cmd.starts_with("//") {
                continue;
            }
            check(*left > 0, "command limit")?;
            *left -= 1;
            let (word, tail) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
            let word = word.to_ascii_lowercase();
            if source(&word) != word {
                self.log(&format!("{word} is now {}", source(&word)));
            }
            let word = storage(&word).to_string();
            // Going back in a run is like a save. Only the jump back is not.
            let view = word == "rewind" && tail.trim().is_empty();
            check(
                !cheat(&word)
                    || view
                    || self.on("sv_cheats")
                    || self.vars.contains_key(&word) && tail.is_empty(),
                "requires sv_cheats 1",
            )?;
            let tail = tail.trim();
            let (k, v) = tail.split_once(char::is_whitespace).unwrap_or((tail, ""));
            let token = k.trim_matches('"').to_ascii_lowercase();
            let k = storage(&token);
            let v = v.trim().trim_matches('"');
            let arg = tail.trim_matches('"');
            match word.as_str() {
                "unbindall" => {
                    self.binds.clear();
                    self.bind_columns.clear();
                    self.release();
                    self.dirty = true;
                }
                "key_listboundkeys" => self.execute("bindlist", depth + 1, left, button)?,
                "alias" => {
                    if k.is_empty() {
                        for (name, body) in self.aliases.clone() {
                            self.log(&format!("{name} : {body}"));
                        }
                    } else if v.is_empty() {
                        self.log(
                            &self
                                .aliases
                                .get(k)
                                .cloned()
                                .unwrap_or_else(|| "Unknown alias".into()),
                        );
                    } else {
                        check(
                            !self.vars.contains_key(k)
                                && !COMMANDS.split_whitespace().any(|x| x == k),
                            "reserved alias",
                        )?;
                        self.aliases.insert(k.into(), v.into());
                    }
                }
                "differences" => {
                    for (k, v) in pairs(VARS) {
                        if self.vars[&k].text != v {
                            self.print_var(&k);
                        }
                    }
                }
                "kill" => self.actions.push_back("restart".into()),
                "exit" => self.actions.push_back("quit".into()),
                "echo" => self.log(arg),
                "clear" => {
                    self.lines.clear();
                    self.scroll = 0
                }
                "help" if arg.is_empty() => {
                    self.log("maps [filter] | map <name> | restart | noclip | quit | getpos | setpos x y z | setang pitch yaw");
                    self.log("thirdperson | firstperson | freecam [front] | cam_idealdist 128 | rider_crashcam 1");
                    self.log("photos [local | online | drafts]  Open the 4K map checklist");
                    self.log("Practice: course | main | stage <n> | bonus <n> | !r | !m | !s <n> | !b <n>");
                    self.log("SurfLab: surflab or surfline menu. Pick a route and press Enter to find a line. Tab opens the leaderboard.");
                    self.log("Public WOS TAS: Tab > TAS. Use surfline submit after a finish, or tas_prompt 1 for new bests. Confirm on WOS.");
                    self.log("Saves: save_menu | sl_save | sl_load | sl_next | sl_prev | sl_del | rewind");
                    self.log(
                        "hud_edit | find hud | bind v noclip | exec name | writeconfig | toggle r_wireframe",
                    );
                    self.log("cl_showfps 1 (FPS) or 2 (+ ms) | fps_max 0 (uncapped) | perf");
                    self.log("r_budget 1-3 | r_pipeline 1-2 | r_frametime 1 | net_graph 1-3 (local ticks); 0 hides");
                    self.log("Search by substring. Tab/Shift+Tab cycle, arrows select or recall history, Ctrl+wheel resizes type. Esc closes.")
                }
                "help" if self.vars.contains_key(k) => self.print_var(k),
                "help" if !k.is_empty() => self.log(description(k)),
                "find" | "cvarlist" | "cmdlist" => {
                    let needle = arg.to_lowercase();
                    for name in self.commands().into_iter().filter(|k| k.contains(&needle)) {
                        if let Some(value) = self.vars.get(storage(&name)) {
                            if word != "cmdlist" {
                                self.log(&format!("{name} = {}", value.text));
                            }
                        } else if word != "cvarlist" {
                            self.log(&name);
                        }
                    }
                }
                "bindlist" | "bind" if k.is_empty() => {
                    for (k, v) in self.binds.clone() {
                        self.log(&format!("{k} : {v}"));
                    }
                }
                "bind" => {
                    let key = key(k);
                    if v.is_empty() {
                        self.log(&format!(
                            "{key} : {}",
                            self.binds.get(&key).map_or("unbound", String::as_str)
                        ));
                    } else {
                        check(!v.contains('"') && valid_key(&key), "bad bind")?;
                        self.bind_columns.remove(&key);
                        self.binds.insert(key, v.into());
                        self.dirty = true;
                    }
                }
                "bindslot" => {
                    let key = key(k);
                    let col = v.parse::<usize>()?;
                    check(
                        (1..=3).contains(&col) && self.binds.contains_key(&key),
                        "bindslot <bound key> <1-3>",
                    )?;
                    self.bind_columns.insert(key, col - 1);
                    self.dirty = true;
                }
                "unbind" => {
                    self.bind_columns.remove(&key(k));
                    self.binds.remove(&key(k));
                    self.dirty = true;
                }
                "set" | "seta" => self.set(k, v, word == "seta")?,
                "toggle" => {
                    check(self.vars.contains_key(k), "unknown variable")?;
                    let vals = v.split_whitespace().collect::<Vec<_>>();
                    let next = if vals.is_empty() {
                        if self.on(k) { "0" } else { "1" }
                    } else {
                        vals[vals
                            .iter()
                            .position(|s| *s == self.vars[k].text)
                            .map_or(0, |i| (i + 1) % vals.len())]
                    };
                    self.set(k, next, true)?;
                }
                "incrementvar" => {
                    let vs = v
                        .split_whitespace()
                        .map(str::parse::<f32>)
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    check(
                        vs.len() == 3 && vs[0] <= vs[1] && self.vars.contains_key(k),
                        "incrementvar name min max delta",
                    )?;
                    let x = self.num(k) + vs[2];
                    self.set(
                        k,
                        &(if x > vs[1] {
                            vs[0]
                        } else if x < vs[0] {
                            vs[1]
                        } else {
                            x
                        })
                        .to_string(),
                        true,
                    )?;
                }
                "exec" => {
                    let filename = safe_name(arg)?;
                    let metadata = fs::symlink_metadata(&filename)?;
                    check(
                        metadata.is_file() && metadata.len() < 128 * 1024,
                        "config must be a small regular file",
                    )?;
                    let data = fs::read_to_string(&filename)?;
                    let former = former_defaults(&filename, &data);
                    for line in data.lines().filter(|line| !former.contains(line)) {
                        self.execute(line, depth + 1, left, button)?;
                    }
                }
                "writeconfig" | "host_writeconfig" => {
                    self.save(if arg.is_empty() { "config" } else { arg })?;
                    self.log("Wrote local config.");
                }
                "firstperson" | "thirdperson" | "freecam" => {
                    let status = self.chase.command(&word, arg)?;
                    self.hud_revision = self.hud_revision.wrapping_add(1);
                    self.log(status);
                }
                "hitboxes" => {
                    let now = self.boxes();
                    let kind = BOXES.iter().position(|(name, ..)| *name == arg);
                    let next = match (arg, kind) {
                        ("", _) if now != 0 => 0,
                        ("", _) | ("1" | "all", _) => 15,
                        ("0" | "off", _) => 0,
                        (_, Some(i)) => now ^ 1 << i,
                        _ => {
                            return Err(
                                "Use hitboxes, or hitboxes hit|hurt|collision|pickup|all|off"
                                    .into(),
                            );
                        }
                    };
                    for (i, (name, var, what)) in BOXES.iter().enumerate() {
                        let on = next >> i & 1 == 1;
                        self.put(var, if on { "1" } else { "0" });
                        let on = if on { "on " } else { "off" };
                        self.log(&format!("{on}  {name}: {what}"));
                    }
                }
                "toggleconsole" => self.toggle(),
                "mapmenu" => self.toggle_picker(),
                "photos" => self.photos = Some(crate::photos::Request::parse(arg)?),
                "keybinds" => self.open_bindings(),
                "hud_edit" => self.toggle_hud(),
                "save_menu" => self.saves = !self.saves && !self.level.is_empty(),
                "mounts" => {
                    for line in crate::mounts::report(arg)?.lines() {
                        self.log(line);
                    }
                }
                "maps" => {
                    let mut n = 0;
                    for (name, _) in crate::maps::catalog()? {
                        if name
                            .to_ascii_lowercase()
                            .contains(&arg.to_ascii_lowercase())
                        {
                            self.log(&name);
                            n += 1;
                        }
                    }
                    self.log(&format!("{n} maps; map <name> to open"));
                }
                "map" if arg.is_empty() => self.log(&format!("Current map: {}", self.level)),
                "!r" => self.actions.push_back("restart".into()),
                "!m" => self.actions.push_back("main".into()),
                "!s" => self.actions.push_back(format!("stage {arg}")),
                "!b" => self.actions.push_back(format!("bonus {arg}")),
                "surflab" => self.actions.push_back("surfline menu".into()),
                "surfline" => self.actions.push_back(format!("surfline {arg}")),
                "main" | "course" | "stage" | "bonus" | "map" | "spots" | "spot" | "restart"
                | "quit" | "noclip" | "screenshot" | "getpos" | "viewpos" | "setpos" | "setang"
                | "savepos" | "loadpos" | "rewind" | "sl_save" | "sl_load" | "sl_goto"
                | "sl_next" | "sl_prev" | "sl_first" | "sl_last" | "sl_del" | "sl_delall"
                | "run_keep" | "perf" => self.actions.push_back(format!("{word} {arg}")),
                k if self.aliases.contains_key(k) => {
                    self.execute(&self.aliases[k].clone(), depth + 1, left, button)?
                }
                k if self.vars.contains_key(k) => {
                    if arg.is_empty() {
                        self.print_var(k);
                    } else {
                        self.set(k, arg, true)?;
                    }
                }
                k if let Some(action) = held_action(k) => {
                    let pressed = k.starts_with('+');
                    let scores = action == "+showscores";
                    let captured = self.captured();
                    if *button != Button::Console && captured && !(scores && self.watch.open) {
                        continue;
                    }
                    #[cfg(feature = "rooms")]
                    if action == "+jump"
                        && let Some(controls) = &mut self.spectator
                    {
                        if pressed && !captured {
                            controls.jump();
                        }
                        continue;
                    }
                    if scores && *button == Button::Console {
                        self.show_scores(pressed, true);
                        continue;
                    }
                    if *button == Button::Wheel {
                        if action == "+jump" {
                            self.wheel = pressed;
                        }
                    } else if pressed {
                        let entry = (button.clone(), action);
                        if !self.held.contains(&entry) {
                            // A tap between two ticks still counts.
                            if (wosnext::SURF_TRIAL || matches!(button, Button::Pad(_)))
                                && *button != Button::Console
                                && let Some(i) = ["+jump", "+duck", "+speed"]
                                    .iter()
                                    .position(|&key| key == action)
                                && !self.down(action)
                            {
                                self.taps[i] = true;
                            }
                            self.held.push(entry);
                            if action == "+sl_hold" {
                                self.actions.push_back("sl_load".into());
                            } else if scores {
                                self.show_scores(true, false);
                            }
                        }
                    } else {
                        self.held.retain(|(b, a)| b != button || *a != action);
                    }
                }
                _ => self.log(&format!("Unknown command: {word}")),
            }
        }
        Ok(())
    }
    pub(crate) fn release(&mut self) {
        #[cfg(feature = "rooms")]
        self.swings.clear();
        #[cfg(feature = "rooms")]
        if let Some(controls) = &mut self.spectator {
            controls.release();
        }
        self.held.clear();
        self.taps = [false; 3];
        self.wheel = false;
        self.dx = 0.;
        self.dy = 0.;
        self.cancel_drag();
        self.selecting = false;
        self.picker.release_pointer();
        self.bindings.release();
        self.board.release();
        self.watch.release();
        if self.board.open && !self.board.pinned {
            self.board.close();
        }
        self.hud.release();
        if self.hover != 0 {
            self.hover = 0;
            crate::video::cursor(0);
        }
    }
    pub fn load_failed(&mut self, message: &str) {
        if let Some(b) = self.browser.as_mut() {
            b.story.pending = None;
        }
        self.actions.clear();
        if self.picker.launch || self.browser.is_some() {
            self.visible = false;
            self.picker.open = true;
            self.picker.error = Some(message.to_string());
            self.picker.revision = self.picker.revision.wrapping_add(1);
            self.log(message);
            return;
        }
        self.visible = false;
        self.toggle();
        self.log(message);
    }
    pub fn toggle(&mut self) {
        self.lab.open = false;
        self.board.close();
        self.hud.close();
        self.bindings.open = false;
        self.picker.open = false;
        self.visible = !self.visible;
        if !self.visible && self.picker.launch {
            self.picker.open = true;
        }
        self.release();
        self.suggestions = Suggestions::default();
        if self.visible {
            self.input.clear();
            self.cursor = 0;
            self.selection = None;
            self.hpos = self.history.len();
        }
    }
    // The renderer and pointer must scroll the same substring at every zoom.
    pub fn input_layout(&self) -> (f32, std::ops::Range<usize>) {
        let size = self.num("con_textsize").round();
        let left = window::INSET + window::TEXT;
        let start = left + crate::ui::text::prompt_width(size);
        let room = self.rect()[2] - start - left;
        (
            start,
            crate::ui::text::input_range(&self.input, self.cursor, size, room),
        )
    }
    fn input_column(&self, x: f32) -> usize {
        let (start, range) = self.input_layout();
        range.start
            + crate::ui::text::caret(&self.input[range], self.num("con_textsize"), x - start)
    }
    fn pointer(&mut self, e: &Event) {
        let [x, y, w, h] = self.rect();
        let (a, b) = (e.x, e.y);
        self.mouse = [a, b];
        if !self.selecting
            && let Some(i) = self.menu().and_then(|m| m.hit(self.mouse))
        {
            if self.hover != 0 {
                self.hover = 0;
                crate::video::cursor(0);
            }
            if e.kind == 6 && e.key == 1 {
                self.accept(i, false);
            }
            return;
        }
        let (u, v) = (a - x, b - y);
        if e.kind == 6 && e.key == 1 && (0. ..w).contains(&u) && (h - 52. ..h).contains(&v) {
            self.cursor = self.input_column(u);
            self.selection = Some(self.cursor);
            self.selecting = true;
        }
        if self.selecting {
            self.cursor = self.input_column(u);
            if e.kind == 7 && e.key == 1 {
                self.selecting = false;
                self.suggest(false);
            }
        }
    }
    pub fn selected(&self) -> std::ops::Range<usize> {
        let n = self.selection.unwrap_or(self.cursor).min(self.input.len());
        n.min(self.cursor)..n.max(self.cursor)
    }
    fn erase(&mut self) -> bool {
        let r = self.selected();
        self.selection = None;
        if r.is_empty() {
            return false;
        }
        self.cursor = r.start;
        self.input.replace_range(r, "");
        true
    }
    fn insert(&mut self, text: &str) {
        let text = clean(text).replace(['`', '~'], "");
        if text.is_empty() {
            return;
        }
        self.erase();
        if self.input.len() + text.len() <= 512 {
            self.input.insert_str(self.cursor, &text);
            self.cursor += text.len();
        }
        self.suggest(false);
    }
    fn typing(&mut self, name: &str, mods: i32) {
        if self.suggestion_key(name, mods) {
            return;
        }
        if mods & 1 != 0 {
            match name {
                "a" => {
                    self.selection = Some(0);
                    self.cursor = self.input.len();
                    return;
                }
                "c" | "x" => {
                    let r = self.selected();
                    if !r.is_empty() {
                        crate::video::copy(&self.input[r]);
                        if name == "x" {
                            self.erase();
                            self.suggest(false);
                        }
                    }
                    return;
                }
                "v" => {
                    self.insert(&crate::video::paste().replace(['\n', '\r'], " "));
                    return;
                }
                "l" => {
                    self.lines.clear();
                    self.scroll = 0;
                    return;
                }
                _ => {}
            }
        }
        if matches!(name, "backspace" | "delete") && self.erase() {
            self.suggest(false);
            return;
        }
        if mods & 2 != 0 && matches!(name, "left" | "right" | "home" | "end") {
            self.selection.get_or_insert(self.cursor);
        } else if !matches!(name, "shift" | "ctrl") {
            self.selection = None;
        }
        self.type_key(name);
    }
    pub fn finish_history(&self) {
        if self.persist_history
            && !self.history.is_empty()
            && let Err(e) = log::save_history(&self.history)
        {
            eprintln!("console history not saved: {e}");
        }
    }
    fn type_key(&mut self, name: &str) {
        match name {
            "return" | "enter" => {
                let line = std::mem::take(&mut self.input);
                self.cursor = 0;
                #[cfg(feature = "rooms")]
                if self.invited
                    && let Some(action) = crate::social::Action::typed(&line)
                {
                    // Never delay a request to go offline behind queued chat.
                    if matches!(action, crate::social::Action::Leave) {
                        self.room_actions.clear();
                    }
                    if self.room_actions.len() < 8 {
                        self.room_actions.push_back(action);
                    }
                    self.hpos = self.history.len();
                    self.suggestions = Suggestions::default();
                    return;
                }
                if !line.trim().is_empty() {
                    self.log(&format!("> {line}"));
                    if !log::sensitive(&line) {
                        if self.history.len() == 200 {
                            self.history.remove(0);
                        }
                        self.history.push(line.clone());
                    }
                    self.run(&line);
                }
                self.hpos = self.history.len();
            }
            "backspace" if self.cursor > 0 => {
                self.cursor -= 1;
                self.input.remove(self.cursor);
            }
            "delete" if self.cursor < self.input.len() => {
                self.input.remove(self.cursor);
            }
            "home" => self.cursor = 0,
            "end" => self.cursor = self.input.len(),
            "left" => self.cursor = self.cursor.saturating_sub(1),
            "right" => self.cursor = (self.cursor + 1).min(self.input.len()),
            "up" | "down" => {
                self.hpos = if name == "up" {
                    self.hpos.saturating_sub(1)
                } else {
                    (self.hpos + 1).min(self.history.len())
                };
                self.input = self.history.get(self.hpos).cloned().unwrap_or_default();
                self.cursor = self.input.len();
            }
            "pageup" => self.scroll = (self.scroll + 8).min(self.lines.len().saturating_sub(1)),
            "pagedown" => self.scroll = self.scroll.saturating_sub(8),
            _ => return,
        }
        if matches!(name, "up" | "down" | "return" | "enter") {
            self.suggestions = Suggestions::default();
        } else if !matches!(name, "pageup" | "pagedown") {
            self.suggest(false);
        }
    }
    /// The save window's own keys, whatever they are bound to outside it.
    fn save_key(&mut self, e: &Event, name: &str) -> bool {
        // Every key that takes you somewhere also holds you there.
        let (action, holds) = match name {
            "1" => ("sl_save", false),
            "2" => ("sl_load", true),
            "3" => ("sl_next", true),
            "4" => ("sl_prev", true),
            "5" => ("sl_first", true),
            "6" => ("sl_last", true),
            "7" => ("sl_del", false),
            "8" => ("sl_delall", false),
            "0" => ("", false),
            _ => return false,
        };
        if e.clicks != 0 {
            // A key repeat is not another press.
        } else if action.is_empty() {
            self.saves = false;
        } else {
            if holds {
                self.held.push((Button::Key(e.key), "+sl_hold"));
            }
            self.actions.push_back(action.into());
        }
        true
    }
    // Deliberately not a console command, alias, bind expansion or history
    // entry. Y opens literal chat only if the player hasn't bound it.
    #[cfg(feature = "rooms")]
    fn chat_event(&mut self, e: &Event, name: &str) -> bool {
        if e.kind == 1 {
            return false;
        }
        let screen = self.screen();
        if self.room_draft.is_some()
            && !self.windowed()
            && e.kind == 6
            && e.key == 1
            && let Some([x, y, w, h]) = self.cup_ready
            && (x..x + w).contains(&e.x)
            && (y..y + h).contains(&e.y)
        {
            if crate::tournament::ready(self) {
                self.room_draft = None;
            }
            return true;
        }
        if let Some(s) = self.room_draft.as_mut() {
            match s.input(e, name, screen) {
                chat::Action::Close => self.room_draft = None,
                chat::Action::Send => {
                    let text = self.room_draft.take().unwrap().text;
                    if text.trim().eq_ignore_ascii_case("!ready") && crate::tournament::ready(self)
                    {
                        return true;
                    }
                    if self.can_chat && surf_rooms::valid_chat(&text) {
                        self.room_actions
                            .push_back(crate::social::Action::message(text));
                    }
                }
                chat::Action::Edit => (),
            }
            return true;
        }
        if name == "f4"
            && e.kind == 2
            && e.clicks == 0
            && e.ctrl == 0
            && !self.binds.contains_key(name)
            && self.cup_warmup()
        {
            return crate::tournament::ready(self);
        }
        if self.can_chat
            && e.kind == 2
            && e.clicks == 0
            && e.ctrl == 0
            && ((name == "y" && !self.captured())
                || (name == "f7"
                    && !self.visible
                    && !self.bindings.open
                    && !self.hud.open
                    && !self.front_browser().is_some_and(|b| b.account.open)))
            && !self.binds.contains_key(&name.to_ascii_lowercase())
        {
            self.release();
            self.room_draft = Some(chat::Draft::default());
            return true;
        }
        false
    }
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    fn update_event(&mut self, e: &Event, name: &str) -> bool {
        let wanted = name == "f8"
            && e.kind == 2
            && e.clicks == 0
            && e.ctrl == 0
            && self.update_ready()
            && !self.binds.contains_key(name);
        self.update_key |= wanted;
        wanted
    }
    #[cfg(all(feature = "rooms", feature = "menu-web"))]
    fn update_ready(&self) -> bool {
        self.update_hint.as_ref().is_some_and(|(_, ready)| *ready)
            && !self.bindings.open
            // There it stops the download of a map.
            && !self.browser.as_ref().is_some_and(|b| b.downloading())
    }
    pub fn event(&mut self, e: &Event) {
        if (12..=15).contains(&e.kind) {
            return self.pad_event(e);
        }
        self.pad_other(e);
        self.dispatch(e);
    }
    fn dispatch(&mut self, e: &Event) {
        let name = key(&e.name());
        #[cfg(all(feature = "rooms", feature = "menu-web"))]
        if self.update_event(e, &name) {
            return;
        }
        #[cfg(feature = "rooms")]
        if self.chat_event(e, &name) {
            return;
        }
        let under = !self.visible
            && !self.picker.open
            && (self.board.pinned || self.watch.open || self.lab.open);
        match e.kind {
            1 => self.actions.push_back("quit".into()),
            9 => self.release(),
            _ if self.hud.open => self.hud_event(e, &name),
            5..=7 if self.picker.open && self.browser.is_some() && !self.bindings.open => {
                self.browser_event(e, &name)
            }
            5..=7 if self.windowed() && self.window_pointer(e) => (),
            _ if self.bindings.open => self.bindings_event(
                e,
                if e.kind == 2 && e.key == 53 {
                    "`"
                } else {
                    &name
                },
            ),
            2 if name == "escape"
                && self.picker.open
                && self.browser.is_some()
                && e.clicks == 0 =>
            {
                self.browser_event(e, &name)
            }
            2 if e.key == 53 || name == "escape" && !under => {
                if e.clicks == 0 {
                    if name == "escape" && !self.visible {
                        self.toggle_picker();
                    } else {
                        self.toggle();
                    }
                }
            }
            _ if self.picker.open && self.browser.is_some() => self.browser_event(e, &name),
            _ if self.picker.open => self.picker_event(e, &name),
            2 if self.visible => self.typing(&name, e.ctrl),
            4 if self.visible => self.insert(&e.name()),
            5..=7 if self.visible => self.pointer(e),
            8 if self.visible => {
                if e.ctrl & 1 != 0 {
                    let sz = (self.num("con_textsize") + e.dy.signum()).clamp(12., 38.);
                    let _ = self.set("con_textsize", &sz.to_string(), true);
                } else if self.menu().and_then(|m| m.hit(self.mouse)).is_some() {
                    self.advance(e.dy > 0.);
                } else {
                    self.scroll = (self.scroll as i32 + (e.dy * 3.) as i32)
                        .clamp(0, self.lines.len().saturating_sub(1) as i32)
                        as usize;
                }
            }
            // Held for a look only: now with the pointer.
            6 if self.board.open && !self.board.pinned && e.key == 3 => self.pin_board(),
            _ if self.lab.open => self.lab_event(e, &name),
            _ if self.board.pinned => self.board_event(e, &name),
            _ if self.watch.open => self.watch_event(e, &name),
            // SDL buttons 1 and 3 are mouse1 and mouse2. Menus above own their clicks.
            #[cfg(feature = "rooms")]
            6 if matches!(e.key, 1 | 3)
                && let Some(controls) = &mut self.spectator =>
            {
                controls.switch(e.key == 1);
            }
            2 | 3 | 6..=8 if !self.visible => {
                let button = match e.kind {
                    6 | 7 => Button::Mouse(e.key),
                    8 => Button::Wheel,
                    _ if e.key == 0 => Button::Named(e.name().to_ascii_lowercase()),
                    _ => Button::Key(e.key),
                };
                if matches!(e.kind, 3 | 7) {
                    let shown = self.down("+showscores");
                    self.held.retain(|(owner, _)| *owner != button);
                    if shown && !self.down("+showscores") {
                        self.show_scores(false, false);
                    }
                } else if self.saves && e.kind == 2 && self.save_key(e, &name) {
                } else if !(e.kind == 2 && e.clicks != 0)
                    && let Some(cmd) = self.binds.get(&event_key(e, &name)).cloned()
                {
                    self.run_from(&cmd, &button);
                }
            }
            _ => {}
        }
    }
}
