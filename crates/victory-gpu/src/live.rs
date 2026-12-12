//! Switches that can change while the title runs: each starts from its
//! `VICTORY_*` variable (read on first use, as before) and is then an
//! atomic the code reads where it acts, which the overlay's menu sets
//! ([`entries`]; each change logs "menu: NAME = VALUE"). The other switches
//! are read once at the start and the menu only shows them.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

/// An on/off switch.
pub(crate) struct LiveBool {
    pub(crate) name: &'static str,
    init: fn() -> bool,
    /// 0: not read yet; 1: off; 2: on.
    state: AtomicU8,
    /// 0: not read yet; 1: off; 2: on.
    start: AtomicU8,
}

impl LiveBool {
    pub(crate) const fn new(name: &'static str, init: fn() -> bool) -> LiveBool {
        LiveBool { name, init, state: AtomicU8::new(0), start: AtomicU8::new(0) }
    }

    fn begin(&self) -> u8 {
        let at_start = 1 + u8::from((self.init)());
        let _ = self.start.compare_exchange(0, at_start, Relaxed, Relaxed);
        let _ = self.state.compare_exchange(0, at_start, Relaxed, Relaxed);
        self.state.load(Relaxed)
    }

    #[inline]
    pub(crate) fn get(&self) -> bool {
        match self.state.load(Relaxed) {
            0 => self.begin() == 2,
            s => s == 2,
        }
    }

    /// What the run started with.
    pub(crate) fn start(&self) -> bool {
        self.get();
        self.start.load(Relaxed) == 2
    }

    /// Sets it without a line (a hotkey that says its own).
    pub(crate) fn store(&self, on: bool) {
        self.get();
        self.state.store(1 + u8::from(on), Relaxed);
    }

    /// Sets it from the menu.
    pub(crate) fn set(&self, on: bool) {
        if self.get() != on {
            self.store(on);
            tracing::info!("menu: {} = {}", self.name, u8::from(on));
        }
    }
}

/// A number.
pub(crate) struct LiveF32 {
    pub(crate) name: &'static str,
    init: fn() -> f32,
    /// The f32's bits; above `u32::MAX`: not read yet.
    bits: AtomicU64,
    start: AtomicU64,
}

const UNREAD: u64 = u64::MAX;

impl LiveF32 {
    pub(crate) const fn new(name: &'static str, init: fn() -> f32) -> LiveF32 {
        LiveF32 { name, init, bits: AtomicU64::new(UNREAD), start: AtomicU64::new(UNREAD) }
    }

    fn begin(&self) -> u64 {
        let at_start = u64::from((self.init)().to_bits());
        let _ = self.start.compare_exchange(UNREAD, at_start, Relaxed, Relaxed);
        let _ = self.bits.compare_exchange(UNREAD, at_start, Relaxed, Relaxed);
        self.bits.load(Relaxed)
    }

    #[inline]
    pub(crate) fn get(&self) -> f32 {
        let bits = match self.bits.load(Relaxed) {
            UNREAD => self.begin(),
            bits => bits,
        };
        f32::from_bits(bits as u32)
    }

    pub(crate) fn start(&self) -> f32 {
        self.get();
        f32::from_bits(self.start.load(Relaxed) as u32)
    }

    pub(crate) fn store(&self, v: f32) {
        self.get();
        self.bits.store(u64::from(v.to_bits()), Relaxed);
    }

    pub(crate) fn set(&self, v: f32) {
        if self.get() != v {
            self.store(v);
            tracing::info!("menu: {} = {}", self.name, v);
        }
    }
}

fn env_f32(name: &str) -> Option<f32> {
    std::env::var(name).ok()?.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Hardware DXR 1.1 ray tracing (`VICTORY_HW_RT=1`, or `standby` to start
/// paused with live toggling armed). Toggles live in-game between DXR 1.1
/// ray tracing and the ambient/reflection stand-in (`crate::hwrt::apply_live`).
pub(crate) static HW_RT: LiveBool = LiveBool::new("VICTORY_HW_RT", hw_rt_at_start);

#[cfg(windows)]
fn hw_rt_at_start() -> bool {
    crate::hwrt::live_at_start()
}

#[cfg(not(windows))]
fn hw_rt_at_start() -> bool {
    false
}

fn hw_rt_changed() {
    #[cfg(windows)]
    crate::hwrt::apply_live();
}

/// The stand-in's level for the indirect light (`crate::ambient`): the
/// estimate's share or the constant, whichever `VICTORY_AMBIENT` set.
pub(crate) static AMBIENT_LEVEL: LiveF32 = LiveF32::new("VICTORY_AMBIENT", ambient_at_start);

#[cfg(windows)]
fn ambient_at_start() -> f32 {
    crate::ambient::level_at_start()
}

#[cfg(not(windows))]
fn ambient_at_start() -> f32 {
    0.0
}

/// The stand-in reads the camera's near plane and vertical field of view from
/// each view's constants (`crate::ambient`, `VICTORY_AMBIENT_CAMERA`; on, `0`
/// or `off`: the fixed 0.1 m and 0.45 as before).
pub(crate) static AMBIENT_CAMERA: LiveBool = LiveBool::new("VICTORY_AMBIENT_CAMERA", || {
    std::env::var("VICTORY_AMBIENT_CAMERA").map_or(true, |v| !matches!(v.trim(), "0" | "off"))
});

/// The creases' shade is on.
pub(crate) static AMBIENT_SHADED: LiveBool = LiveBool::new("VICTORY_AMBIENT_SHADE on", || true);
/// The creases' shade: strength and radius in metres (`VICTORY_AMBIENT_SHADE`).
pub(crate) static AMBIENT_STRENGTH: LiveF32 = LiveF32::new("VICTORY_AMBIENT_SHADE strength", || shade_set()[0]);
pub(crate) static AMBIENT_RADIUS: LiveF32 = LiveF32::new("VICTORY_AMBIENT_SHADE radius", || shade_set()[1]);
/// The most the air scatters indoors, as a multiple of the light around
/// (`VICTORY_AMBIENT_AIR`, default 2.5 indoors; `0` or `off`: what the title has).
pub(crate) static AMBIENT_AIR: LiveF32 = LiveF32::new("VICTORY_AMBIENT_AIR", air_at_start);

#[cfg(windows)]
fn air_at_start() -> f32 {
    crate::ambient::air_at_start()
}

#[cfg(not(windows))]
fn air_at_start() -> f32 {
    0.0
}
/// The most the alpha light froxels hold indoors (glass, smoke, particles and
/// haze), as a multiple of the light around (`VICTORY_AMBIENT_ALPHA`, default 2;
/// `0` or `off`: what the title has).
pub(crate) static AMBIENT_ALPHA: LiveF32 = LiveF32::new("VICTORY_AMBIENT_ALPHA", alpha_at_start);

#[cfg(windows)]
fn alpha_at_start() -> f32 {
    crate::ambient::alpha_at_start()
}

#[cfg(not(windows))]
fn alpha_at_start() -> f32 {
    0.0
}
/// How fast the slow mean of the light around follows (time constant in ms;
/// 0: 0.04 of the way a frame) and the factor of a change taken at once
/// (`VICTORY_AMBIENT_SETTLE=<ms>,<jump>`).
pub(crate) static AMBIENT_SETTLE_MS: LiveF32 = LiveF32::new("VICTORY_AMBIENT_SETTLE ms", || settle_set()[0]);
pub(crate) static AMBIENT_JUMP: LiveF32 = LiveF32::new("VICTORY_AMBIENT_SETTLE jump", || settle_set()[1]);

/// The reflections' stand-in (`crate::ambient`, `VICTORY_REFLECT_STANDIN`):
/// the estimate's share (0: the title's reflections), the most a pixel
/// reflects as a multiple of it (`VICTORY_REFLECT_STANDIN_MOST`, 2) and the
/// least (`VICTORY_REFLECT_STANDIN_LEAST`, 0).
pub(crate) static REFLECT_LEVEL: LiveF32 = LiveF32::new("VICTORY_REFLECT_STANDIN", reflect_at_start);
/// The glass reflections' stand-in (`crate::ambient`, `VICTORY_REFLECT_GLASS`,
/// on by default at 1; `0` or `off`: off; shares limit/floor/sky-lit test with
/// opaque).
pub(crate) static REFLECT_GLASS: LiveF32 = LiveF32::new("VICTORY_REFLECT_GLASS", glass_reflect_at_start);
/// The water reflections' stand-in (`crate::ambient`, `VICTORY_REFLECT_WATER`,
/// on by default at 1; `0` or `off`: off; shares limit/floor/sky-lit test with
/// opaque).
pub(crate) static REFLECT_WATER: LiveF32 = LiveF32::new("VICTORY_REFLECT_WATER", water_reflect_at_start);
/// Post-`CS_RayMiss` reflection bound (`crate::ambient`, `VICTORY_REFLECT_RAYMISS`,
/// on by default at 1; `0` or `off`: off; bounds missed rays at half-res before
/// spatial/temporal denoising using the ray's own packed direction).
pub(crate) static REFLECT_RAYMISS: LiveF32 = LiveF32::new("VICTORY_REFLECT_RAYMISS", raymiss_reflect_at_start);
/// Secondary views' ambient stand-in (`crate::ambient`, `VICTORY_AMBIENT_SECONDARY`,
/// on by default at 1; `0` or `off`: off; pause menu, wardrobe, and mirrors via
/// `CS_ApplyProbeIrradiance`).
pub(crate) static AMBIENT_SECONDARY: LiveF32 = LiveF32::new("VICTORY_AMBIENT_SECONDARY", secondary_at_start);
/// Off-screen local light gathering (`crate::ambient`, `VICTORY_AMBIENT_LIGHTS`,
/// on by default at 1; `0` or `off`: off; injects nearby behind-camera lamps and
/// signs from the title's uploaded light list into the ambient estimate).
pub(crate) static AMBIENT_LIGHTS: LiveF32 = LiveF32::new("VICTORY_AMBIENT_LIGHTS", lights_at_start);
/// Depth-buffer ray march for laser sights (`crate::ambient`, `VICTORY_LASER_DEPTH`,
/// on by default; `0` or `off`: off).
pub(crate) static LASER_DEPTH: LiveBool = LiveBool::new("VICTORY_LASER_DEPTH", || {
    std::env::var("VICTORY_LASER_DEPTH").map_or(true, |v| !matches!(v.trim(), "0" | "off"))
});
/// Depth-buffer collision stand-in for GPU particles (`crate::ambient`,
/// `VICTORY_PARTICLE_DEPTH`, on by default; `0` or `off`: off).
pub(crate) static PARTICLE_DEPTH: LiveBool = LiveBool::new("VICTORY_PARTICLE_DEPTH", || {
    std::env::var("VICTORY_PARTICLE_DEPTH").map_or(true, |v| !matches!(v.trim(), "0" | "off"))
});
pub(crate) static REFLECT_MOST: LiveF32 = LiveF32::new("VICTORY_REFLECT_STANDIN_MOST", || {
    env_f32("VICTORY_REFLECT_STANDIN_MOST").filter(|v| *v >= 0.0).unwrap_or(2.0)
});
pub(crate) static REFLECT_LEAST: LiveF32 = LiveF32::new("VICTORY_REFLECT_STANDIN_LEAST", || {
    env_f32("VICTORY_REFLECT_STANDIN_LEAST").filter(|v| *v >= 0.0).unwrap_or(0.0)
});
/// The reflections' stand-in counts a view as out of doors (where the
/// title's reflections stay) only where the title's own diffuse light is
/// the sky's, a fair part of what its sky probe gives (`crate::ambient`,
/// `VICTORY_REFLECT_SKYLIT`; on, `0` or `off`: by sky in the view or the
/// title's light against the screen's alone, as before).
pub(crate) static REFLECT_SKYLIT: LiveBool = LiveBool::new("VICTORY_REFLECT_SKYLIT", || {
    std::env::var("VICTORY_REFLECT_SKYLIT").map_or(true, |v| !matches!(v.trim(), "0" | "off"))
});
/// Indoor air and glass froxels over windows and open doors seen from inside
/// (`crate::ambient`, `VICTORY_AMBIENT_WINDOW_AIR`; on by default, `0` or `off`
/// disables). With the camera indoors, the room's air in front of a window kept
/// the window's unshadowed light: a blinding white haze over windows seen from
/// inside.
pub(crate) static AMBIENT_WINDOW_AIR: LiveBool = LiveBool::new("VICTORY_AMBIENT_WINDOW_AIR", || {
    std::env::var("VICTORY_AMBIENT_WINDOW_AIR").map_or(true, |v| !matches!(v.trim(), "0" | "off"))
});

/// Reflections and alpha froxels evaluate the outdoors/sky-lit gate per place
/// from the smoothed local title diffuse light (`crate::ambient`,
/// `VICTORY_AMBIENT_LOCAL_GATE`; on, `0` or `off`: whole-view median as before).
pub(crate) static AMBIENT_LOCAL_GATE: LiveBool = LiveBool::new("VICTORY_AMBIENT_LOCAL_GATE", || {
    std::env::var("VICTORY_AMBIENT_LOCAL_GATE").map_or(true, |v| !matches!(v.trim(), "0" | "off"))
});

#[cfg(windows)]
fn reflect_at_start() -> f32 {
    crate::ambient::reflect_at_start()
}

#[cfg(not(windows))]
fn reflect_at_start() -> f32 {
    0.0
}

#[cfg(windows)]
fn glass_reflect_at_start() -> f32 {
    crate::ambient::glass_reflect_at_start()
}

#[cfg(not(windows))]
fn glass_reflect_at_start() -> f32 {
    0.0
}

#[cfg(windows)]
fn water_reflect_at_start() -> f32 {
    crate::ambient::water_reflect_at_start()
}

#[cfg(not(windows))]
fn water_reflect_at_start() -> f32 {
    0.0
}

#[cfg(windows)]
fn raymiss_reflect_at_start() -> f32 {
    crate::ambient::raymiss_reflect_at_start()
}

#[cfg(not(windows))]
fn raymiss_reflect_at_start() -> f32 {
    0.0
}

#[cfg(windows)]
fn secondary_at_start() -> f32 {
    crate::ambient::secondary_at_start()
}

#[cfg(not(windows))]
fn secondary_at_start() -> f32 {
    0.0
}

#[cfg(windows)]
fn lights_at_start() -> f32 {
    crate::ambient::lights_at_start()
}

#[cfg(not(windows))]
fn lights_at_start() -> f32 {
    0.0
}

fn shade_set() -> [f32; 2] {
    // With real camera distances (near 0.05 m in play instead of the old fixed
    // 0.1 m), 0.3 m in real metres matches the reach 0.6 m had before.
    let default_radius = if AMBIENT_CAMERA.start() { 0.3 } else { 0.6 };
    let mut shade = [1.0, default_radius];
    let set = std::env::var("VICTORY_AMBIENT_SHADE").unwrap_or_default();
    for (to, v) in shade.iter_mut().zip(set.split(',')) {
        if let Ok(v) = v.trim().parse() {
            *to = v;
        }
    }
    shade
}

fn settle_set() -> [f32; 2] {
    let set = std::env::var("VICTORY_AMBIENT_SETTLE").unwrap_or_else(|_| "250,3".to_owned());
    let mut parts = set.split(',').map(|p| p.trim().parse::<f32>().ok());
    let ms = parts.next().flatten().filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0);
    let jump = parts.next().flatten().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(3.0);
    [ms, jump]
}

/// Our frame clock's interval in place of the title's (`crate::frame`,
/// `VICTORY_FRAME_INTERVAL_MS`): whether it is used, and the milliseconds.
pub(crate) static FRAME_INTERVAL_SET: LiveBool =
    LiveBool::new("VICTORY_FRAME_INTERVAL_MS set", || crate::frame::asked().is_some());
pub(crate) static FRAME_INTERVAL_MS: LiveF32 = LiveF32::new("VICTORY_FRAME_INTERVAL_MS", || {
    crate::frame::asked().map_or(33.333, |d| d.as_secs_f32() * 1000.0)
});
/// The waiting for host pipelines allowed per title frame
/// (`crate::pipeline` make, `VICTORY_PIPELINE_WAIT_MS`).
/// Defaults to 4 ms so cached PSO library loads (0.2-2 ms) still land on the
/// first frame while cold compiles during streaming/cruise never hitch a frame
/// for 50-500 ms (screen passes and `Lasting` pipelines use their own budgets).
pub(crate) static PIPELINE_WAIT_MS: LiveF32 = LiveF32::new("VICTORY_PIPELINE_WAIT_MS", || {
    let millis = std::env::var("VICTORY_PIPELINE_WAIT_MS").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(4);
    tracing::info!(millis, "host pipeline wait budget per frame");
    millis as f32
});
/// A view of the title's CPU occlusion image that would be null while its
/// texture waits shows a far depth instead (`crate::descriptor::host`
/// `neutral_for`; `VICTORY_OCCLUSION_FAR`, on unless 0; from VIda: most of the
/// scene gone for a frame).
pub(crate) static OCCLUSION_FAR: LiveBool =
    LiveBool::new("VICTORY_OCCLUSION_FAR", || std::env::var_os("VICTORY_OCCLUSION_FAR").is_none_or(|v| v != "0"));
/// Tables with unordered access views are copied when the draw or dispatch
/// is recorded, not read from the title's slots when the card runs it
/// (`crate::draw` `State::tables`; `VICTORY_SNAPSHOT_UAV_TABLES`, on unless 0;
/// from VIda: trees vanishing for a frame).
pub(crate) static SNAPSHOT_UAV_TABLES: LiveBool =
    LiveBool::new("VICTORY_SNAPSHOT_UAV_TABLES", || std::env::var_os("VICTORY_SNAPSHOT_UAV_TABLES").is_none_or(|v| v != "0"));
/// A big list translated by several threads (`crate::list::thin`
/// `Recording::split`; `VICTORY_THIN_SPLIT=1`; off by default): with
/// [`crate::list::thin`]'s `SPLIT_MIN` or more pieces of a closed direct list
/// (without `EXTERNAL`/HWRT ops) queued behind its translating thread, another
/// thread takes the later ones into a list of ours of its own, begun with what
/// the title set where they begin (followed from the words,
/// `crate::draw::checkpoint`). Its host lists run right after the first part's,
/// in recording order.
pub(crate) static THIN_SPLIT: LiveBool =
    LiveBool::new("VICTORY_THIN_SPLIT", || std::env::var_os("VICTORY_THIN_SPLIT").is_some_and(|v| v == "1"));
/// What the title set, followed from a list's words, compared with the
/// translating thread's state where each piece begins: the evidence that
/// [`THIN_SPLIT`] begins its parts right (`VICTORY_THIN_SPLIT_CHECK=1`; off
/// by default; nothing is split by it).
pub(crate) static THIN_SPLIT_CHECK: LiveBool =
    LiveBool::new("VICTORY_THIN_SPLIT_CHECK", || std::env::var_os("VICTORY_THIN_SPLIT_CHECK").is_some_and(|v| v == "1"));
/// Texture refreshes (`crate::texture`): not waiting for the runtime's
/// remapping, and hot textures.
pub(crate) static TEXTURE_NO_WAIT: LiveBool =
    LiveBool::new("VICTORY_TEXTURE_NO_WAIT", || std::env::var_os("VICTORY_TEXTURE_NO_WAIT").is_some_and(|v| v == "1"));
pub(crate) static TEXTURE_HOT: LiveBool =
    LiveBool::new("VICTORY_TEXTURE_HOT", || std::env::var_os("VICTORY_TEXTURE_HOT").is_none_or(|v| v != "0"));
/// The overlay's size (`VICTORY_OVERLAY_SCALE` if set; else saved `overlay_scale`; default 1.0).
pub(crate) static OVERLAY_SCALE: LiveF32 = LiveF32::new("VICTORY_OVERLAY_SCALE", || {
    env_f32("VICTORY_OVERLAY_SCALE")
        .or_else(|| crate::overlay::saved("overlay_scale")?.parse::<f32>().ok().filter(|v| v.is_finite()))
        .filter(|v| (0.5..=3.0).contains(v))
        .unwrap_or(1.0)
});

pub(crate) fn overlay_scale_changed() {
    crate::overlay::save("overlay_scale", &format!("{:.2}", OVERLAY_SCALE.get()));
}

/// F3 HUD background/scrim opacity (`VICTORY_HUD_OPACITY` or saved `hud_opacity`, default 0.85).
pub(crate) static HUD_OPACITY: LiveF32 = LiveF32::new("VICTORY_HUD_OPACITY", || {
    env_f32("VICTORY_HUD_OPACITY")
        .or_else(|| crate::overlay::saved("hud_opacity")?.parse::<f32>().ok().filter(|v| v.is_finite()))
        .filter(|v| (0.35..=1.0).contains(v))
        .unwrap_or(0.85)
});

pub(crate) fn hud_opacity_changed() {
    crate::overlay::save("hud_opacity", &format!("{:.2}", HUD_OPACITY.get()));
}

/// F3 HUD: show live frame-time sparkline graph (default on).
pub(crate) static HUD_SHOW_GRAPH: LiveBool =
    LiveBool::new("VICTORY_HUD_GRAPH", || postfx_env_or_saved("VICTORY_HUD_GRAPH", "hud_graph"));

fn hud_graph_changed() {
    crate::overlay::save("hud_graph", if HUD_SHOW_GRAPH.get() { "1" } else { "0" });
}

/// F3 HUD: show CPU load and system RAM usage (default on).
pub(crate) static HUD_SHOW_CPU_RAM: LiveBool =
    LiveBool::new("VICTORY_HUD_CPU_RAM", || postfx_env_or_saved("VICTORY_HUD_CPU_RAM", "hud_cpu_ram"));

fn hud_cpu_ram_changed() {
    crate::overlay::save("hud_cpu_ram", if HUD_SHOW_CPU_RAM.get() { "1" } else { "0" });
}

/// F3 HUD: show translator developer metrics (Submit ms and Late lists; default off).
pub(crate) static HUD_SHOW_DEV: LiveBool = LiveBool::new("VICTORY_HUD_DEV", || match std::env::var_os("VICTORY_HUD_DEV") {
    Some(v) => v != "0",
    None => crate::overlay::saved("hud_dev").is_some_and(|v| v == "1"),
});

fn hud_dev_changed() {
    crate::overlay::save("hud_dev", if HUD_SHOW_DEV.get() { "1" } else { "0" });
}

/// The menu's opt-in Developer Mode tab (`VICTORY_DEV_MODE` if set; else saved
/// `dev_mode`; off by default). Keeps deep translator, pipeline, lighting
/// stand-in internals, and diagnostic tools out of the player menu unless needed.
pub(crate) static DEV_MODE: LiveBool = LiveBool::new("VICTORY_DEV_MODE", || match std::env::var_os("VICTORY_DEV_MODE") {
    Some(v) => v != "0",
    None => crate::overlay::saved("dev_mode").is_some_and(|v| v == "1"),
});

fn dev_mode_changed() {
    crate::overlay::save("dev_mode", if DEV_MODE.get() { "1" } else { "0" });
}

/// F3 HUD layout style (saved in `overlay.txt` as `hud_style`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum HudStyle {
    /// Default: frameless shadow-backed floating text with thin colored accent ticks.
    Frameless = 0,
    /// Single-row horizontal glass bar along the top or bottom edge.
    Ticker = 1,
    /// Compact frosted Vice Glass vertical card with mini utilization bars.
    Card = 2,
    /// Ultra-compact single-line floating FPS & VRAM pill.
    Pill = 3,
}

impl HudStyle {
    pub(crate) const ALL: [HudStyle; 4] = [HudStyle::Frameless, HudStyle::Ticker, HudStyle::Card, HudStyle::Pill];

    pub(crate) fn key(self) -> &'static str {
        match self {
            HudStyle::Frameless => "frameless",
            HudStyle::Ticker => "ticker",
            HudStyle::Card => "card",
            HudStyle::Pill => "pill",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            HudStyle::Frameless => "无边框",
            HudStyle::Ticker => "紧凑条",
            HudStyle::Card => "遥测卡片",
            HudStyle::Pill => "紧凑徽章",
        }
    }

    fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "frameless" => Some(HudStyle::Frameless),
            "ticker" | "bar" => Some(HudStyle::Ticker),
            "card" => Some(HudStyle::Card),
            "pill" | "minimal" => Some(HudStyle::Pill),
            _ => None,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => HudStyle::Ticker,
            2 => HudStyle::Card,
            3 => HudStyle::Pill,
            _ => HudStyle::Frameless,
        }
    }
}

/// F3 HUD anchor corner (saved in `overlay.txt` as `hud_corner`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum HudCorner {
    TopLeft = 0,
    TopRight = 1,
    BottomLeft = 2,
    BottomRight = 3,
}

impl HudCorner {
    pub(crate) const ALL: [HudCorner; 4] =
        [HudCorner::TopLeft, HudCorner::TopRight, HudCorner::BottomLeft, HudCorner::BottomRight];

    pub(crate) fn key(self) -> &'static str {
        match self {
            HudCorner::TopLeft => "tl",
            HudCorner::TopRight => "tr",
            HudCorner::BottomLeft => "bl",
            HudCorner::BottomRight => "br",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            HudCorner::TopLeft => "左上",
            HudCorner::TopRight => "右上",
            HudCorner::BottomLeft => "左下",
            HudCorner::BottomRight => "右下",
        }
    }

    fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tl" | "top-left" | "topleft" => Some(HudCorner::TopLeft),
            "tr" | "top-right" | "topright" => Some(HudCorner::TopRight),
            "bl" | "bottom-left" | "bottomleft" => Some(HudCorner::BottomLeft),
            "br" | "bottom-right" | "bottomright" => Some(HudCorner::BottomRight),
            _ => None,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => HudCorner::TopRight,
            2 => HudCorner::BottomLeft,
            3 => HudCorner::BottomRight,
            _ => HudCorner::TopLeft,
        }
    }
}

const HUD_UNINIT: u8 = u8::MAX;
static HUD_STYLE_STATE: AtomicU8 = AtomicU8::new(HUD_UNINIT);
static HUD_CORNER_STATE: AtomicU8 = AtomicU8::new(HUD_UNINIT);
/// What each started with, for the menu's "put this page back" (F1 > Reset page).
static HUD_STYLE_START: AtomicU8 = AtomicU8::new(HUD_UNINIT);
static HUD_CORNER_START: AtomicU8 = AtomicU8::new(HUD_UNINIT);

pub(crate) fn hud_style() -> HudStyle {
    let cur = HUD_STYLE_STATE.load(Relaxed);
    if cur != HUD_UNINIT {
        return HudStyle::from_u8(cur);
    }
    let init = std::env::var("VICTORY_HUD_STYLE")
        .ok()
        .and_then(|v| HudStyle::from_key(&v))
        .or_else(|| crate::overlay::saved("hud_style").and_then(|v| HudStyle::from_key(&v)))
        .unwrap_or(HudStyle::Frameless);
    let _ = HUD_STYLE_START.compare_exchange(HUD_UNINIT, init as u8, Relaxed, Relaxed);
    let _ = HUD_STYLE_STATE.compare_exchange(HUD_UNINIT, init as u8, Relaxed, Relaxed);
    HudStyle::from_u8(HUD_STYLE_STATE.load(Relaxed))
}

/// The F3 HUD layout the run started with (`VICTORY_HUD_STYLE` or saved `hud_style`).
pub(crate) fn hud_style_start() -> HudStyle {
    hud_style();
    HudStyle::from_u8(HUD_STYLE_START.load(Relaxed))
}

pub(crate) fn set_hud_style(style: HudStyle) {
    if hud_style() != style {
        HUD_STYLE_STATE.store(style as u8, Relaxed);
        crate::overlay::save("hud_style", style.key());
        tracing::info!("menu: hud_style = {}", style.key());
    }
}

pub(crate) fn hud_corner() -> HudCorner {
    let cur = HUD_CORNER_STATE.load(Relaxed);
    if cur != HUD_UNINIT {
        return HudCorner::from_u8(cur);
    }
    let init = std::env::var("VICTORY_HUD_CORNER")
        .ok()
        .and_then(|v| HudCorner::from_key(&v))
        .or_else(|| crate::overlay::saved("hud_corner").and_then(|v| HudCorner::from_key(&v)))
        .unwrap_or(HudCorner::TopLeft);
    let _ = HUD_CORNER_START.compare_exchange(HUD_UNINIT, init as u8, Relaxed, Relaxed);
    let _ = HUD_CORNER_STATE.compare_exchange(HUD_UNINIT, init as u8, Relaxed, Relaxed);
    HudCorner::from_u8(HUD_CORNER_STATE.load(Relaxed))
}

/// The F3 HUD corner the run started with (`VICTORY_HUD_CORNER` or saved `hud_corner`).
pub(crate) fn hud_corner_start() -> HudCorner {
    hud_corner();
    HudCorner::from_u8(HUD_CORNER_START.load(Relaxed))
}

pub(crate) fn set_hud_corner(corner: HudCorner) {
    if hud_corner() != corner {
        HUD_CORNER_STATE.store(corner as u8, Relaxed);
        crate::overlay::save("hud_corner", corner.key());
        tracing::info!("menu: hud_corner = {}", corner.key());
    }
}

/// The cursor is hidden inside the window, except while the menu has the
/// mouse (`VICTORY_HIDE_CURSOR` if set; else what the menu saved last; off
/// by default). Saved when changed in the menu.
pub(crate) static HIDE_CURSOR: LiveBool = LiveBool::new("VICTORY_HIDE_CURSOR", || {
    match std::env::var_os("VICTORY_HIDE_CURSOR") {
        Some(v) => v != "0",
        None => crate::overlay::saved("hide_cursor").is_some_and(|v| v == "1"),
    }
});

fn hide_cursor_changed() {
    crate::overlay::save("hide_cursor", if HIDE_CURSOR.get() { "1" } else { "0" });
}

/// FSR frame generation (`crate::framegen`): `VICTORY_FSR_FRAMEGEN` if set;
/// else what the menu saved last; off by default. It switches live once the
/// swap chain is FFX's (made at the start when asked for and the DLL is
/// there); otherwise a change applies at the next start. Saved when changed
/// in the menu.
pub(crate) static FRAMEGEN: LiveBool = LiveBool::new("VICTORY_FSR_FRAMEGEN", crate::framegen::asked);

/// FSR frame generation's interpolation on FFX's async compute queue
/// (`allowAsyncWorkloads`) instead of in line with the drawing queue:
/// on by default, `VICTORY_FSR_FRAMEGEN_ASYNC=0` keeps it in line. Measured
/// in line (4K, RX 6800): the card stood idle about 2.6 ms once a frame
/// waiting for the interpolation, and that gap left when generation was
/// switched off. On an RX 9070 XT with the FSR 4 generator, flipped every
/// 5 s in one session: 0.5-1 ms a frame faster standing still, stable. Live:
/// the configuration is given at every present. Not saved.
pub(crate) static FRAMEGEN_ASYNC: LiveBool =
    LiveBool::new("VICTORY_FSR_FRAMEGEN_ASYNC", || std::env::var_os("VICTORY_FSR_FRAMEGEN_ASYNC").is_none_or(|v| v != "0"));

/// AMD Radeon Anti-Lag 2 (`crate::antilag`): `VICTORY_ANTILAG2` if set
/// (`1` on, `0` off); else what the menu saved last; off by default. Live:
/// the driver hears a change at the next game tick. Saved when changed in
/// the menu.
pub(crate) static ANTILAG2: LiveBool = LiveBool::new("VICTORY_ANTILAG2", || {
    match std::env::var("VICTORY_ANTILAG2") {
        Ok(v) if !v.trim().is_empty() => v.trim() != "0",
        _ => crate::overlay::saved("antilag2").is_some_and(|v| v.trim() == "1"),
    }
});

fn antilag2_changed() {
    crate::overlay::save("antilag2", if ANTILAG2.get() { "1" } else { "0" });
}

fn framegen_changed() {
    crate::overlay::save("fsr_framegen", if FRAMEGEN.get() { "1" } else { "0" });
}

/// NVIDIA DLSS Frame Generation multiplier (`VICTORY_DLSS_FG_MULT`: 2, 3, 4, 5
/// or 6; default 2) as the run started with it, changed live in the menu. The
/// driver-reported maximum is applied by [`crate::dlss::clamp_fg_multiplier`]
/// where generation is set up (2x on RTX 40, up to 6x Multi Frame Gen on RTX 50).
#[cfg(windows)]
pub(crate) static DLSS_FG_MULT: LiveF32 =
    LiveF32::new("VICTORY_DLSS_FG_MULT", || crate::dlss::fg_multiplier_at_start() as f32);
#[cfg(not(windows))]
pub(crate) static DLSS_FG_MULT: LiveF32 = LiveF32::new("VICTORY_DLSS_FG_MULT", || 2.0);

/// Snaps the menu's slider to a whole multiplier: it is continuous, while
/// Streamline takes `1..=5` frames to generate.
fn fg_multiplier_changed() {
    DLSS_FG_MULT.store(DLSS_FG_MULT.get().round().clamp(2.0, 6.0));
}

/// The menu's Cheats tab (`VICTORY_CHEATS` if set; else what the menu saved
/// last; off by default). Saved when changed in the menu.
pub(crate) static CHEATS: LiveBool = LiveBool::new("VICTORY_CHEATS", || match std::env::var_os("VICTORY_CHEATS") {
    Some(v) => v != "0",
    None => crate::overlay::saved("cheats").is_some_and(|v| v == "1"),
});

fn cheats_changed() {
    crate::overlay::save("cheats", if CHEATS.get() { "1" } else { "0" });
}

/// Allow in-game movement/input while the F1 overlay menu is open
/// (`VICTORY_MENU_PASSTHROUGH` if set; else saved `menu_passthrough`; off by default).
pub(crate) static MENU_PASSTHROUGH: LiveBool =
    LiveBool::new("VICTORY_MENU_PASSTHROUGH", || match std::env::var_os("VICTORY_MENU_PASSTHROUGH") {
        Some(v) => v != "0" && v != "off",
        None => crate::overlay::saved("menu_passthrough").is_some_and(|v| v == "1"),
    });

pub(crate) fn menu_passthrough_changed() {
    crate::overlay::save("menu_passthrough", if MENU_PASSTHROUGH.get() { "1" } else { "0" });
}

/// F1 Menu layout mode (saved in `overlay.txt` as `menu_layout`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum MenuLayout {
    /// Full-height docked side drawer on the left edge (default).
    Left = 0,
    /// Full-height docked side drawer on the right edge.
    Right = 1,
    /// Freely movable and resizable floating window.
    Floating = 2,
}

impl MenuLayout {
    pub(crate) const ALL: [MenuLayout; 3] = [MenuLayout::Left, MenuLayout::Right, MenuLayout::Floating];

    pub(crate) fn key(self) -> &'static str {
        match self {
            MenuLayout::Left => "left",
            MenuLayout::Right => "right",
            MenuLayout::Floating => "floating",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            MenuLayout::Left => "左侧抽屉",
            MenuLayout::Right => "右侧抽屉",
            MenuLayout::Floating => "浮动窗口",
        }
    }

    pub(crate) fn short_label(self) -> &'static str {
        match self {
            MenuLayout::Left => "停靠：左",
            MenuLayout::Right => "停靠：右",
            MenuLayout::Floating => "浮动",
        }
    }

    pub(crate) fn next(self) -> Self {
        match self {
            MenuLayout::Left => MenuLayout::Right,
            MenuLayout::Right => MenuLayout::Floating,
            MenuLayout::Floating => MenuLayout::Left,
        }
    }

    fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "left" | "drawer-left" => Some(MenuLayout::Left),
            "right" | "drawer-right" => Some(MenuLayout::Right),
            "floating" | "float" | "window" => Some(MenuLayout::Floating),
            _ => None,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => MenuLayout::Right,
            2 => MenuLayout::Floating,
            _ => MenuLayout::Left,
        }
    }
}

static MENU_LAYOUT_STATE: AtomicU8 = AtomicU8::new(HUD_UNINIT);
/// What the layout started with, for the menu's "put this page back" (F1 > Reset page).
static MENU_LAYOUT_START: AtomicU8 = AtomicU8::new(HUD_UNINIT);

pub(crate) fn menu_layout() -> MenuLayout {
    let cur = MENU_LAYOUT_STATE.load(Relaxed);
    if cur != HUD_UNINIT {
        return MenuLayout::from_u8(cur);
    }
    let init = std::env::var("VICTORY_MENU_LAYOUT")
        .ok()
        .and_then(|v| MenuLayout::from_key(&v))
        .or_else(|| crate::overlay::saved("menu_layout").and_then(|v| MenuLayout::from_key(&v)))
        .unwrap_or(MenuLayout::Left);
    let _ = MENU_LAYOUT_START.compare_exchange(HUD_UNINIT, init as u8, Relaxed, Relaxed);
    let _ = MENU_LAYOUT_STATE.compare_exchange(HUD_UNINIT, init as u8, Relaxed, Relaxed);
    MenuLayout::from_u8(MENU_LAYOUT_STATE.load(Relaxed))
}

/// The F1 menu layout the run started with (`VICTORY_MENU_LAYOUT` or saved `menu_layout`).
pub(crate) fn menu_layout_start() -> MenuLayout {
    menu_layout();
    MenuLayout::from_u8(MENU_LAYOUT_START.load(Relaxed))
}

pub(crate) fn set_menu_layout(layout: MenuLayout) {
    if menu_layout() != layout {
        MENU_LAYOUT_STATE.store(layout as u8, Relaxed);
        crate::overlay::save("menu_layout", layout.key());
        tracing::info!("menu: menu_layout = {}", layout.key());
    }
}

/// F1 Menu background opacity (`VICTORY_MENU_OPACITY` or saved `menu_opacity`, default 0.96).
pub(crate) static MENU_OPACITY: LiveF32 = LiveF32::new("VICTORY_MENU_OPACITY", || {
    env_f32("VICTORY_MENU_OPACITY")
        .or_else(|| crate::overlay::saved("menu_opacity")?.parse::<f32>().ok().filter(|v| v.is_finite()))
        .filter(|v| (0.50..=1.0).contains(v))
        .unwrap_or(0.96)
});

pub(crate) fn menu_opacity_changed() {
    crate::overlay::save("menu_opacity", &format!("{:.2}", MENU_OPACITY.get()));
}

/// F1 Menu logical width in points (`VICTORY_MENU_WIDTH` or saved `menu_width`, default 780).
pub(crate) static MENU_WIDTH: LiveF32 = LiveF32::new("VICTORY_MENU_WIDTH", || {
    env_f32("VICTORY_MENU_WIDTH")
        .or_else(|| crate::overlay::saved("menu_width")?.parse::<f32>().ok().filter(|v| v.is_finite()))
        .filter(|v| (460.0..=1120.0).contains(v))
        .unwrap_or(780.0)
});

pub(crate) fn menu_width_changed() {
    crate::overlay::save("menu_width", &format!("{:.0}", MENU_WIDTH.get()));
}

/// F1 Floating Window logical height in points (`VICTORY_MENU_HEIGHT` or saved `menu_height`, default 680).
pub(crate) static MENU_HEIGHT: LiveF32 = LiveF32::new("VICTORY_MENU_HEIGHT", || {
    env_f32("VICTORY_MENU_HEIGHT")
        .or_else(|| crate::overlay::saved("menu_height")?.parse::<f32>().ok().filter(|v| v.is_finite()))
        .filter(|v| (380.0..=1040.0).contains(v))
        .unwrap_or(680.0)
});

pub(crate) fn menu_height_changed() {
    crate::overlay::save("menu_height", &format!("{:.0}", MENU_HEIGHT.get()));
}

/// Floating F1 window normalized position (`0.0..=1.0` across available screen travel; default centered `0.5, 0.5`).
pub(crate) static MENU_POS_X: LiveF32 = LiveF32::new("VICTORY_MENU_POS_X", || {
    crate::overlay::saved("menu_pos_x")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .unwrap_or(0.5)
});

pub(crate) static MENU_POS_Y: LiveF32 = LiveF32::new("VICTORY_MENU_POS_Y", || {
    crate::overlay::saved("menu_pos_y")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        .unwrap_or(0.5)
});

pub(crate) fn save_menu_pos(nx: f32, ny: f32) {
    let nx = nx.clamp(0.0, 1.0);
    let ny = ny.clamp(0.0, 1.0);
    MENU_POS_X.store(nx);
    MENU_POS_Y.store(ny);
    crate::overlay::save("menu_pos_x", &format!("{nx:.4}"));
    crate::overlay::save("menu_pos_y", &format!("{ny:.4}"));
}

pub(crate) fn reset_menu_window() {
    MENU_WIDTH.set(780.0);
    menu_width_changed();
    MENU_HEIGHT.set(680.0);
    menu_height_changed();
    MENU_OPACITY.set(0.96);
    menu_opacity_changed();
    save_menu_pos(0.5, 0.5);
}

fn postfx_env_or_saved(env_name: &str, saved_key: &str) -> bool {
    match std::env::var(env_name) {
        Ok(v) => !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"),
        Err(_) => crate::overlay::saved(saved_key).is_none_or(|v| v != "0"),
    }
}

/// Screen-edge vignette (`VICTORY_VIGNETTE` if set; else what the menu saved
/// last; on by default). Switched live via `victory_loader::postfx`.
pub(crate) static VIGNETTE: LiveBool =
    LiveBool::new("VICTORY_VIGNETTE", || postfx_env_or_saved("VICTORY_VIGNETTE", "vignette"));

/// Depth of field (`VICTORY_DOF` if set; else what the menu saved last; on by
/// default). Switched live via `victory_loader::postfx`.
pub(crate) static DOF: LiveBool = LiveBool::new("VICTORY_DOF", || postfx_env_or_saved("VICTORY_DOF", "dof"));

fn vignette_changed() {
    let on = VIGNETTE.get();
    crate::overlay::save("vignette", if on { "1" } else { "0" });
    crate::overlay::feed::notify_postfx(on, DOF.get());
}

fn dof_changed() {
    let on = DOF.get();
    crate::overlay::save("dof", if on { "1" } else { "0" });
    crate::overlay::feed::notify_postfx(VIGNETTE.get(), on);
}

/// Wireframe rendering for 3D depth-tested geometry (`VICTORY_WIREFRAME=1`;
/// off by default, session-only — not persisted across runs). Switched live
/// via [`crate::pipeline::host_pipeline`] by cloning depth-tested graphics
/// PSOs with `D3D12_FILL_MODE_WIREFRAME` while keeping 2D HUD, sky, deferred
/// lighting, post-FX, and this overlay solid.
pub(crate) static WIREFRAME: LiveBool = LiveBool::new("VICTORY_WIREFRAME", || {
    std::env::var("VICTORY_WIREFRAME")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
});

/// Live exposure offset in EV (`VICTORY_EXPOSURE` if set; else what the menu
/// saved last; 0.0 = off). Read where the picture is presented
/// ([`crate::compose`]), so it takes effect on the next frame, in SDR and in
/// HDR10.
// Ported from gamingwithhomie/larp `dfb445b` (`crates/larp-gpu/src/planes.rs`)
// (GPL-3.0-or-later).
pub(crate) static EXPOSURE: LiveF32 = LiveF32::new("VICTORY_EXPOSURE", exposure_at_start);

/// A `VICTORY_EXPOSURE` value: a number of EV clamped to `-2.0..=2.0`, or
/// `off` for 0.0. Anything else is not a value. Pure, for the test.
fn parse_exposure(text: &str) -> Option<f32> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("off") {
        return Some(0.0);
    }
    text.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map(|ev| ev.clamp(-2.0, 2.0))
}

fn exposure_at_start() -> f32 {
    std::env::var("VICTORY_EXPOSURE")
        .ok()
        .and_then(|v| parse_exposure(&v))
        .or_else(|| crate::overlay::saved("exposure").and_then(|v| parse_exposure(&v)))
        .unwrap_or(0.0)
}

fn exposure_changed() {
    crate::overlay::save("exposure", &format!("{:.2}", EXPOSURE.get()));
}

/// HDR10 paper white in nits (`VICTORY_HDR_PAPER_WHITE` if set; else what the
/// menu saved last; else [`crate::hdr::DEFAULT_PAPER_WHITE`]): where SDR
/// white goes on an HDR10 output, read each frame by the overlay, the
/// Series S interface plane and the SDR tone mapping of an HDR picture.
pub(crate) static HDR_PAPER_WHITE: LiveF32 = LiveF32::new("VICTORY_HDR_PAPER_WHITE", hdr_paper_white_at_start);

#[cfg(windows)]
fn hdr_paper_white_at_start() -> f32 {
    std::env::var("VICTORY_HDR_PAPER_WHITE")
        .ok()
        .and_then(|v| crate::hdr::parse_paper_white(&v))
        .or_else(|| crate::overlay::saved("hdr_paper_white").and_then(|v| crate::hdr::parse_paper_white(&v)))
        .unwrap_or(crate::hdr::DEFAULT_PAPER_WHITE)
}

#[cfg(not(windows))]
fn hdr_paper_white_at_start() -> f32 {
    203.0
}

fn hdr_paper_white_changed() {
    crate::overlay::save("hdr_paper_white", &format!("{:.0}", HDR_PAPER_WHITE.get()));
}

/// What kind of value an entry has.
pub(crate) enum Kind {
    Bool(&'static LiveBool),
    /// With its range, the decimals shown and its unit ("ms", "×", "m"; ""
    /// for none).
    Number { value: &'static LiveF32, min: f32, max: f32, decimals: usize, unit: &'static str },
}

/// A switch the menu can change.
pub(crate) struct Entry {
    pub(crate) group: &'static str,
    /// What the menu calls it.
    pub(crate) label: &'static str,
    /// One or two sentences, shown when the pointer rests on it.
    pub(crate) description: &'static str,
    pub(crate) kind: Kind,
    /// Run after a change (makes it take effect where a read alone does not).
    pub(crate) apply: Option<fn()>,
}

impl Entry {
    pub(crate) fn name(&self) -> &'static str {
        match self.kind {
            Kind::Bool(b) => b.name,
            Kind::Number { value, .. } => value.name,
        }
    }

    /// Back to what the run started with.
    pub(crate) fn reset(&self) {
        match self.kind {
            Kind::Bool(b) => b.set(b.start()),
            Kind::Number { value, .. } => value.set(value.start()),
        }
        if let Some(apply) = self.apply {
            apply();
        }
    }

    /// Whether it differs from what the run started with.
    pub(crate) fn changed(&self) -> bool {
        match self.kind {
            Kind::Bool(b) => b.get() != b.start(),
            Kind::Number { value, .. } => value.get() != value.start(),
        }
    }
}

fn frame_interval_changed() {
    crate::frame::interval_changed();
}

const fn number(value: &'static LiveF32, min: f32, max: f32, decimals: usize, unit: &'static str) -> Kind {
    Kind::Number { value, min, max, decimals, unit }
}

/// The switches the menu can change, in the order shown.
pub(crate) fn entries() -> &'static [Entry] {
    static ENTRIES: &[Entry] = &[
        Entry {
            group: "光线追踪",
            label: "硬件光线追踪",
            description: "DXR 1.1 硬件光线追踪（GI、反射、RT 阴影）。下一帧（F5）可在真实 DXR 1.1 光追与无光追的环境光/反射替代渲染之间实时切换。需在启动器中启用光线追踪启动（或 VICTORY_HW_RT=standby）。",
            kind: Kind::Bool(&HW_RT),
            apply: Some(hw_rt_changed),
        },
        Entry {
            group: "光照",
            label: "间接光",
            description: "用于替代光线追踪间接光：估算值占比，或固定值。0 表示保留游戏原来的输出。F6 / F7 可步进调整。",
            kind: number(&AMBIENT_LEVEL, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "真实相机",
            description: "从游戏的视图常量读取每个视图的近裁剪面和垂直视野。关闭时沿用固定的 0.1 m 与 0.45。",
            kind: Kind::Bool(&AMBIENT_CAMERA),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "折痕阴影",
            description: "根据场景深度压暗角落和折痕处的替代光照（F8）。",
            kind: Kind::Bool(&AMBIENT_SHADED),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "折痕强度",
            description: "折痕处的压暗程度。",
            kind: number(&AMBIENT_STRENGTH, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "折痕半径",
            description: "在一点周围多远范围内寻找折痕。",
            kind: number(&AMBIENT_RADIUS, 0.05, 3.0, 2, "m"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "空气辉光上限",
            description: "空气散射的上限，以周围光量的倍数表示（日落时的棕色薄雾）。0 表示保留游戏原值。",
            kind: number(&AMBIENT_AIR, 0.0, 8.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "玻璃与烟雾上限",
            description: "把室内 alpha 光 froxel（玻璃、烟雾、粒子、雾霭）限制为周围光量的这个倍数；室外、窗户和零值不受影响。0 表示保留游戏原值。",
            kind: number(&AMBIENT_ALPHA, 0.0, 8.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "光照稳定时间",
            description: "进出室内时周围光照的跟随速度。0 表示沿用原来的每帧固定比例。",
            kind: number(&AMBIENT_SETTLE_MS, 0.0, 5000.0, 0, "ms"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "突变阈值",
            description: "周围光量变化超过这个倍数时立即切换，就像进入新房间一样。0 表示从不立即切换。",
            kind: number(&AMBIENT_JUMP, 0.0, 20.0, 1, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "反射替代",
            description: "没有光线追踪时，室内反射也会显示天空。大于 0 时，表面反射会贴近估算出的反射方向光照（若该方向是天空，则保留游戏原值）。0 表示保留游戏原来的反射。需要间接光估算。",
            kind: number(&REFLECT_LEVEL, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "玻璃反射",
            description: "用与不透明反射相同的估算和天空光判定，限制室内玻璃（窗户、挡风玻璃、瓶子）的反射。0 表示保留游戏原值。",
            kind: number(&REFLECT_GLASS, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "水面反射",
            description: "用与不透明反射相同的估算和天空光判定，限制有遮挡水面（桥下、码头下、室内泳池）的天空反射。0 表示保留游戏原值。",
            kind: number(&REFLECT_WATER, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "降噪前光线缺失",
            description: "在 CS_RayMiss（1280x720）之后、时空降噪之前，用每条光线自身的打包方向限制未命中的反射光线。可改善曲面玻璃和水面的法线。0 表示关闭。",
            kind: number(&REFLECT_RAYMISS, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "屏幕外局部光",
            description: "把游戏上传的光源列表中相机后方附近的灯和招牌加入环境光估算，让灯离开画面后房间仍保持暖光。0 表示关闭。",
            kind: number(&AMBIENT_LIGHTS, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "次级视图",
            description: "在屏幕探针不运行的视图（暂停菜单、衣柜、镜子）中，用场景深度和环境光估算填补探针未命中的黑色区域，并限制室内天空光尖峰。0 表示保留游戏原值。",
            kind: number(&AMBIENT_SECONDARY, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "激光深度碰撞",
            description: "让武器激光瞄准线与缓存的场景深度求交，使光束停在墙壁和障碍物上，而不是穿透几何体。",
            kind: Kind::Bool(&LASER_DEPTH),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "粒子深度碰撞",
            description: "让光线追踪的 GPU 粒子（火花、碎屑）与缓存场景深度碰撞，而不是穿过地板和墙壁。",
            kind: Kind::Bool(&PARTICLE_DEPTH),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "反射上限",
            description: "表面反射的上限，以反射方向光量的倍数表示。数值越低，室内地板越暗。",
            kind: number(&REFLECT_MOST, 0.0, 10.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "反射下限",
            description: "低于反射方向光量这个比例的反射会被提升到该值（保持黑色的反射不受影响）。0 表示不提升。",
            kind: number(&REFLECT_LEAST, 0.0, 2.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "反射：天空光判定",
            description: "只有当游戏自身的漫反射光就是天空光时，视图才在反射中保留游戏的天空（按室外处理）。关闭时，被灯光照亮或有窗户的房间可能被当成室外，其中的光滑表面（眼睛、光亮地板）会反射天空。",
            kind: Kind::Bool(&REFLECT_SKYLIT),
            apply: None,
        },
        Entry {
            group: "光照",
            label: "窗户雾霾修复",
            description: "室内窗户和敞开门前的空气与玻璃会像房间其他部分一样受到限制，直到窗户为止，因此从室内看窗户不会蒙上一层白雾。默认开启（VICTORY_AMBIENT_WINDOW_AIR=0 关闭）。",
            kind: Kind::Bool(&AMBIENT_WINDOW_AIR),
            apply: None,
        },
        Entry {
            group: "帧率控制",
            label: "帧间隔",
            description: "我们的帧时钟间隔：16.667 ms 为 60 fps，33.333 为 30，0 表示不等待。",
            kind: Kind::Bool(&AMBIENT_LOCAL_GATE),
            apply: None,
        },
        Entry {
            group: "管线",
            label: "管线等待",
            description: "游戏帧等待主机管线编译的最长时间（所有线程合计）；超过后本帧跳过绘制。",
            kind: Kind::Bool(&FRAME_INTERVAL_SET),
            apply: Some(frame_interval_changed),
        },
        Entry {
            group: "管线",
            label: "遮挡图回退",
            description: "修复物体（树木、建筑、车辆）短暂消失：当游戏的小型 CPU 遮挡图某一帧尚未上传时，剔除会按“很远”而不是“就在相机前”处理，因此该帧不会误隐藏物体。",
            kind: number(&FRAME_INTERVAL_MS, 0.0, 100.0, 2, "ms"),
            apply: Some(frame_interval_changed),
        },
        Entry {
            group: "管线",
            label: "树木：复制剔除表",
            description: "记录时复制剔除通道使用的 UAV 表，避免游戏为下一帧重写槽位时把剔除结果写入错误缓冲区或空缓冲区（树木、地形块和阴影短暂消失）。",
            kind: number(&PIPELINE_WAIT_MS, 0.0, 10000.0, 0, "ms"),
            apply: None,
        },
        Entry {
            group: "纹理",
            label: "不等待重映射",
            description: "纹理刷新遇到运行时重映射时，通过内核读取内存而不是等待；这样的纹理可能晚一帧显示。",
            kind: Kind::Bool(&OCCLUSION_FAR),
            apply: None,
        },
        Entry {
            group: "纹理",
            label: "热纹理",
            description: "通过其他视图（视频、加载画面）写入的纹理，会在一段时间内每帧检查，而不是每八帧。",
            kind: Kind::Bool(&SNAPSHOT_UAV_TABLES),
            apply: None,
        },
        Entry {
            group: "管线",
            label: "精简：检查拆分点（不拆分）",
            description: "跨线程拆分大列表的诊断：空闲线程跟随游戏在每个列表中设置的状态，并在每个分段处与翻译线程的状态比较。不会实际拆分，只记录匹配和不匹配（STATS 日志）。",
            kind: Kind::Bool(&THIN_SPLIT_CHECK),
            apply: None,
        },
        Entry {
            group: "管线",
            label: "精简：跨线程拆分大列表",
            description: "实验性（默认关闭；VICTORY_THIN_SPLIT=1）：当封闭的直接列表（不含 HWRT/外部操作）有 4 个或更多分段等待翻译线程时，空闲线程会接管尾部的均衡切片，按录制顺序运行，最多 VICTORY_THIN_SPLIT_PARTS（默认 8）。可降低巨型列表的“thin”等待。",
            kind: Kind::Bool(&THIN_SPLIT),
            apply: None,
        },
        Entry {
            group: "纹理",
            label: "不等待重映射",
            description: "纹理刷新遇到运行时重映射时，通过内核读取内存而不是等待；这样的纹理可能晚一帧显示。",
            kind: Kind::Bool(&TEXTURE_NO_WAIT),
            apply: None,
        },
        Entry {
            group: "纹理",
            label: "热纹理",
            description: "通过其他视图（视频、加载画面）写入的纹理，会在一段时间内每帧检查，而不是每八帧。",
            kind: Kind::Bool(&TEXTURE_HOT),
            apply: None,
        },
        Entry {
            group: "覆盖层",
            label: "覆盖层大小",
            description: "同时缩放 F3 HUD 和 F1 菜单（也会跟随画面高度）。会记住设置供下次运行使用。",
            kind: number(&OVERLAY_SCALE, 0.5, 2.5, 2, "×"),
            apply: Some(overlay_scale_changed),
        },
        Entry {
            group: "覆盖层",
            label: "HUD 不透明度",
            description: "控制带底框的 F3 HUD 样式（Ticker、Card、Pill）的背景不透明度，以及无边框样式的文字遮罩对比度。",
            kind: number(&HUD_OPACITY, 0.35, 1.0, 2, ""),
            apply: Some(hud_opacity_changed),
        },
        Entry {
            group: "覆盖层",
            label: "帧时间曲线",
            description: "在 F3 HUD 上显示实时帧时间曲线。",
            kind: Kind::Bool(&HUD_SHOW_GRAPH),
            apply: Some(hud_graph_changed),
        },
        Entry {
            group: "覆盖层",
            label: "CPU 与内存",
            description: "在 F3 HUD 上显示总体 CPU 负载和系统内存占用。",
            kind: Kind::Bool(&HUD_SHOW_CPU_RAM),
            apply: Some(hud_cpu_ram_changed),
        },
        Entry {
            group: "覆盖层",
            label: "开发者 HUD 指标",
            description: "在 F3 HUD 上显示翻译器耗时（Submit ms 和 Late 命令列表）。默认关闭，保持游戏画面简洁。",
            kind: Kind::Bool(&HUD_SHOW_DEV),
            apply: Some(hud_dev_changed),
        },
        Entry {
            group: "覆盖层",
            label: "菜单不透明度",
            description: "控制 F1 菜单抽屉或浮动窗口的背景不透明度。数值越低，越能看清菜单后面的游戏画面。会记住设置供下次运行使用。",
            kind: number(&MENU_OPACITY, 0.50, 1.0, 2, ""),
            apply: Some(menu_opacity_changed),
        },
        Entry {
            group: "覆盖层",
            label: "菜单宽度",
            description: "调整 F1 菜单的宽度（也可拖动边缘调整）。会记住设置供下次运行使用。",
            kind: number(&MENU_WIDTH, 460.0, 1120.0, 0, "px"),
            apply: Some(menu_width_changed),
        },
        Entry {
            group: "覆盖层",
            label: "浮动窗口高度",
            description: "调整浮动窗口模式下 F1 菜单的高度（也可拖动底边或角调整）。会记住设置供下次运行使用。",
            kind: number(&MENU_HEIGHT, 380.0, 1040.0, 0, "px"),
            apply: Some(menu_height_changed),
        },
        Entry {
            group: "覆盖层",
            label: "隐藏鼠标指针",
            description: "隐藏游戏窗口内的鼠标指针。打开 F1 菜单时仍会显示。会记住设置供下次运行使用。",
            kind: Kind::Bool(&HIDE_CURSOR),
            apply: Some(hide_cursor_changed),
        },
        Entry {
            group: "覆盖层",
            label: "作弊页签",
            description: "在 F1 菜单中显示“作弊”页签（故事模式：无敌、治疗、现金、通缉等级、修理载具、天气、时间、生成载具）。默认关闭。",
            kind: Kind::Bool(&CHEATS),
            apply: Some(cheats_changed),
        },
        Entry {
            group: "覆盖层",
            label: "菜单打开时仍可操作游戏",
            description: "F1 菜单打开时，允许手柄和键盘继续控制游戏（在搜索框输入时会自动暂停）。会记住设置供下次运行使用。",
            kind: Kind::Bool(&MENU_PASSTHROUGH),
            apply: Some(menu_passthrough_changed),
        },
        Entry {
            group: "覆盖层",
            label: "开发者模式页签",
            description: "显示开发者页签，包含完整遥测、翻译器与管线统计、诊断转储、流式加载开关、21 个内部光照滑杆和 VICTORY_* 启动变量。",
            kind: Kind::Bool(&DEV_MODE),
            apply: Some(dev_mode_changed),
        },
        Entry {
            group: "延迟",
            label: "AMD Anti-Lag 2",
            description: "仅 AMD Radeon：驱动会尽量晚地开始每个游戏 tick，让画面显示时读到的输入更新鲜（显卡成为瓶颈时降低输入延迟）。下一个游戏 tick 起生效；可与 FSR 帧生成共存（设 VICTORY_ANTILAG2_FG=0 则期间暂停）。会记住设置供下次运行使用。",
            kind: Kind::Bool(&ANTILAG2),
            apply: Some(antilag2_changed),
        },
        Entry {
            group: "帧生成",
            label: "帧生成",
            description: "AMD FSR 或 NVIDIA DLSS 帧生成：在游戏每两帧之间，用 PC 超分的深度和运动矢量生成一帧。若本次运行已启用则立即生效（FFX 或 Streamline 交换链），否则下次启动生效。游戏 HUD 不参与插帧（VICTORY_FRAMEGEN_HUDLESS）。会记住设置供下次运行使用。",
            kind: Kind::Bool(&FRAMEGEN),
            apply: Some(framegen_changed),
        },
        Entry {
            group: "帧生成",
            label: "异步计算帧生成",
            description: "实验性（AMD FSR）：生成帧在 FFX 的异步计算队列上、与下一帧绘制并行完成，而不是让绘制队列等待它（RX 6800 在 4K 下约每帧 2.6 ms）。下一次呈现时切换。请留意生成帧的异常。",
            kind: Kind::Bool(&FRAMEGEN_ASYNC),
            apply: None,
        },
        Entry {
            group: "帧生成",
            label: "DLSS 倍率",
            description: "每个游戏帧生成多少 NVIDIA DLSS 帧：2x 需要 RTX 40 或更新；3x 到 6x（多帧生成）需要 RTX 50。若本次运行以 DLSS 帧生成启动则立即生效，上限由显卡报告决定。下次启动请设置启动器选项。",
            kind: number(&DLSS_FG_MULT, 2.0, 6.0, 0, "×"),
            apply: Some(fg_multiplier_changed),
        },
        Entry {
            group: "后处理",
            label: "暗角",
            description: "通过游戏的 PostFX 暗角层（TimeCycle 和效果暗角）压暗屏幕四角和边缘。下一帧即时生效，并会记住设置供下次运行使用。",
            kind: Kind::Bool(&VIGNETTE),
            apply: Some(vignette_changed),
        },
        Entry {
            group: "后处理",
            label: "景深",
            description: "通过游戏的景深通道，在游戏和过场中模糊焦外的前景和背景。关闭后下一帧会干净地跳过景深通道，并会记住设置供下次运行使用。",
            kind: Kind::Bool(&DOF),
            apply: Some(dof_changed),
        },
        Entry {
            group: "后处理",
            label: "曝光（EV）",
            description: "对最终画面做实时亮度偏移，-2.0 到 +2.0 EV（0 = 关闭）。下一帧生效，SDR 和 HDR10 输出都适用，并会记住设置供下次运行使用。",
            kind: number(&EXPOSURE, -2.0, 2.0, 2, "EV"),
            apply: Some(exposure_changed),
        },
        Entry {
            group: "后处理",
            label: "线框模式",
            description: "把经过深度测试的 3D 世界几何（VS 与网格着色器）用 D3D12 线框渲染，HUD、天空、光照、后期和本菜单仍保持实体。首次切换时异步编译线框 PSO 变体（不会卡顿），可立即切回实体。仅本次运行有效（不跨重启保存）。",
            kind: Kind::Bool(&WIREFRAME),
            apply: None,
        },
        Entry {
            group: "HDR",
            label: "HDR 界面亮度",
            description: "纸白亮度（尼特）：本覆盖层、Series S 界面层，以及为 SDR 显示器做色调映射的 HDR 画面里白色有多亮（80 到 500；203 是 BT.2408 参考值）。游戏自带 HUD 亮度在它的 HDR 设置里。下一帧生效并会记住。",
            kind: number(&HDR_PAPER_WHITE, 80.0, 500.0, 0, "nits"),
            apply: Some(hdr_paper_white_changed),
        },
    ];
    ENTRIES
}/// The `VICTORY_*` variables of the environment, which the menu shows as
/// they were at the start (the ones read once).
pub(crate) fn environment() -> &'static [(String, String)] {
    static ENV: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        let mut all: Vec<(String, String)> = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.to_string_lossy().into_owned())))
            .filter(|(k, _)| k.starts_with("VICTORY_"))
            .collect();
        all.sort();
        all
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_starts_from_its_variable_and_changes() {
        static B: LiveBool = LiveBool::new("TEST_B", || true);
        static F: LiveF32 = LiveF32::new("TEST_F", || 1.5);
        assert!(B.get());
        B.set(false);
        assert!(!B.get());
        assert!(B.start());
        assert_eq!(F.get(), 1.5);
        F.set(0.25);
        assert_eq!((F.get(), F.start()), (0.25, 1.5));
        F.set(F.start());
        assert_eq!(F.get(), 1.5);
    }

    #[test]
    fn entries_have_names() {
        for e in entries() {
            assert!(e.name().starts_with("VICTORY_"), "{}", e.name());
            assert!(!e.description.is_empty());
        }
    }

    #[test]
    fn exposure_parsing() {
        assert_eq!(parse_exposure("0.5"), Some(0.5));
        assert_eq!(parse_exposure("-2"), Some(-2.0));
        assert_eq!(parse_exposure("+1.5"), Some(1.5));
        assert_eq!(parse_exposure("-9"), Some(-2.0));
        assert_eq!(parse_exposure("9"), Some(2.0));
        assert_eq!(parse_exposure("off"), Some(0.0));
        assert_eq!(parse_exposure("OFF"), Some(0.0));
        assert_eq!(parse_exposure("nan"), None);
        assert_eq!(parse_exposure("bright"), None);
    }
}
