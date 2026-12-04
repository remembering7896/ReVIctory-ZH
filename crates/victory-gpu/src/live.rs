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
pub(crate) static PIPELINE_WAIT_MS: LiveF32 = LiveF32::new("VICTORY_PIPELINE_WAIT_MS", || {
    let millis = std::env::var("VICTORY_PIPELINE_WAIT_MS").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(500);
    tracing::info!(millis, "host pipeline wait budget per frame");
    millis as f32
});
/// Texture refreshes (`crate::texture`): not waiting for the runtime's
/// remapping, and hot textures.
pub(crate) static TEXTURE_NO_WAIT: LiveBool =
    LiveBool::new("VICTORY_TEXTURE_NO_WAIT", || std::env::var_os("VICTORY_TEXTURE_NO_WAIT").is_some_and(|v| v == "1"));
pub(crate) static TEXTURE_HOT: LiveBool =
    LiveBool::new("VICTORY_TEXTURE_HOT", || std::env::var_os("VICTORY_TEXTURE_HOT").is_none_or(|v| v != "0"));
/// The overlay's size (`VICTORY_OVERLAY_SCALE`).
pub(crate) static OVERLAY_SCALE: LiveF32 = LiveF32::new("VICTORY_OVERLAY_SCALE", || {
    env_f32("VICTORY_OVERLAY_SCALE").filter(|v| (0.25..=4.0).contains(v)).unwrap_or(1.0)
});

/// The startup card (`VICTORY_STARTUP_CARD` if set; else what the menu
/// saved last; off by default: the user found it in the way). Saved when
/// changed in the menu.
pub(crate) static STARTUP_CARD: LiveBool = LiveBool::new("VICTORY_STARTUP_CARD", || {
    match std::env::var_os("VICTORY_STARTUP_CARD") {
        Some(v) => v != "0",
        None => crate::overlay::saved("startup_card").is_some_and(|v| v == "1"),
    }
});

fn startup_card_changed() {
    crate::overlay::save("startup_card", if STARTUP_CARD.get() { "1" } else { "0" });
}

/// FSR frame generation (`crate::framegen`): `VICTORY_FSR_FRAMEGEN` if set;
/// else what the menu saved last; off by default. It switches live once the
/// swap chain is FFX's (made at the start when asked for and the DLL is
/// there); otherwise a change applies at the next start. Saved when changed
/// in the menu.
pub(crate) static FRAMEGEN: LiveBool = LiveBool::new("VICTORY_FSR_FRAMEGEN", crate::framegen::asked);

fn framegen_changed() {
    crate::overlay::save("fsr_framegen", if FRAMEGEN.get() { "1" } else { "0" });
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
    static ENTRIES: [Entry; 32] = [
        Entry {
            group: "Lighting",
            label: "间接光",
            description: "用于替代光线追踪间接光：估算值占比，或固定值。0 表示保留游戏原来的输出。F6 / F7 可步进调整。",
            kind: number(&AMBIENT_LEVEL, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "真实相机",
            description: "从游戏的视图常量读取每个视图的近裁剪面和垂直视野。关闭时沿用固定的 0.1 m 与 0.45。",
            kind: Kind::Bool(&AMBIENT_CAMERA),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "折痕阴影",
            description: "根据场景深度压暗角落和折痕处的替代光照（F8）。",
            kind: Kind::Bool(&AMBIENT_SHADED),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "折痕强度",
            description: "折痕处的压暗程度。",
            kind: number(&AMBIENT_STRENGTH, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "折痕半径",
            description: "在一点周围多远范围内寻找折痕。",
            kind: number(&AMBIENT_RADIUS, 0.05, 3.0, 2, "m"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "空气辉光上限",
            description: "空气散射的上限，以周围光量的倍数表示（日落时的棕色薄雾）。0 表示保留游戏原值。",
            kind: number(&AMBIENT_AIR, 0.0, 8.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "玻璃与烟雾上限",
            description: "把室内 alpha 光 froxel（玻璃、烟雾、粒子、雾霭）限制为周围光量的这个倍数；室外、窗户和零值不受影响。0 表示保留游戏原值。",
            kind: number(&AMBIENT_ALPHA, 0.0, 8.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "光照稳定时间",
            description: "进出室内时周围光照的跟随速度。0 表示沿用原来的每帧固定比例。",
            kind: number(&AMBIENT_SETTLE_MS, 0.0, 5000.0, 0, "ms"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "突变阈值",
            description: "周围光量变化超过这个倍数时立即切换，就像进入新房间一样。0 表示从不立即切换。",
            kind: number(&AMBIENT_JUMP, 0.0, 20.0, 1, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "反射替代",
            description: "没有光线追踪时，室内反射也会显示天空。大于 0 时，表面反射会贴近估算出的反射方向光照（若该方向是天空，则保留游戏原值）。0 表示保留游戏原来的反射。需要间接光估算。",
            kind: number(&REFLECT_LEVEL, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "玻璃反射",
            description: "用与不透明反射相同的估算和天空光判定，限制室内玻璃（窗户、挡风玻璃、瓶子）的反射。0 表示保留游戏原值。",
            kind: number(&REFLECT_GLASS, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "水面反射",
            description: "用与不透明反射相同的估算和天空光判定，限制有遮挡水面（桥下、码头下、室内泳池）的天空反射。0 表示保留游戏原值。",
            kind: number(&REFLECT_WATER, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "降噪前光线缺失",
            description: "在 CS_RayMiss（1280x720）之后、时空降噪之前，用每条光线自身的打包方向限制未命中的反射光线。可改善曲面玻璃和水面的法线。0 表示关闭。",
            kind: number(&REFLECT_RAYMISS, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "屏幕外局部光",
            description: "把游戏上传的光源列表中相机后方附近的灯和招牌加入环境光估算，让灯离开画面后房间仍保持暖光。0 表示关闭。",
            kind: number(&AMBIENT_LIGHTS, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "次级视图",
            description: "在屏幕探针不运行的视图（暂停菜单、衣柜、镜子）中，用场景深度和环境光估算填补探针未命中的黑色区域，并限制室内天空光尖峰。0 表示保留游戏原值。",
            kind: number(&AMBIENT_SECONDARY, 0.0, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "激光深度碰撞",
            description: "让武器激光瞄准线与缓存的场景深度求交，使光束停在墙壁和障碍物上，而不是穿透几何体。",
            kind: Kind::Bool(&LASER_DEPTH),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "粒子深度碰撞",
            description: "让光线追踪的 GPU 粒子（火花、碎屑）与缓存场景深度碰撞，而不是穿过地板和墙壁。",
            kind: Kind::Bool(&PARTICLE_DEPTH),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "反射上限",
            description: "表面反射的上限，以反射方向光量的倍数表示。数值越低，室内地板越暗。",
            kind: number(&REFLECT_MOST, 0.0, 10.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "反射下限",
            description: "低于反射方向光量这个比例的反射会被提升到该值（保持黑色的反射不受影响）。0 表示不提升。",
            kind: number(&REFLECT_LEAST, 0.0, 2.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "反射：天空光判定",
            description: "只有当游戏自身的漫反射光就是天空光时，视图才在反射中保留游戏的天空（按室外处理）。关闭时，被灯光照亮或有窗户的房间可能被当成室外，其中的光滑表面（眼睛、光亮地板）会反射天空。",
            kind: Kind::Bool(&REFLECT_SKYLIT),
            apply: None,
        },
        Entry {
            group: "Lighting",
            label: "局部室外判定",
            description: "用局部漫反射光按位置判断室外与天空光，而不是用整个视图的中位数；这样隧道口、敞开车库和桥下水面仍受限制，室外日光不受影响。",
            kind: Kind::Bool(&AMBIENT_LOCAL_GATE),
            apply: None,
        },
        Entry {
            group: "Frame pacing",
            label: "帧率上限",
            description: "我们的帧时钟和游戏自身的限帧器会立即按下面的间隔运行，并保留到之后的运行。启动时没有 VICTORY_FRAME_INTERVAL_MS 的话，游戏限帧器保持原速率，因此只能降速。",
            kind: Kind::Bool(&FRAME_INTERVAL_SET),
            apply: Some(frame_interval_changed),
        },
        Entry {
            group: "Frame pacing",
            label: "帧间隔",
            description: "我们的帧时钟间隔：16.667 ms 为 60 fps，33.333 为 30，0 表示不等待。",
            kind: number(&FRAME_INTERVAL_MS, 0.0, 100.0, 2, "ms"),
            apply: Some(frame_interval_changed),
        },
        Entry {
            group: "Pipelines",
            label: "管线等待",
            description: "游戏帧等待主机管线编译的最长时间（所有线程合计）；超过后本帧跳过绘制。",
            kind: number(&PIPELINE_WAIT_MS, 0.0, 10000.0, 0, "ms"),
            apply: None,
        },
        Entry {
            group: "Textures",
            label: "不等待重映射",
            description: "纹理刷新遇到运行时重映射时，通过内核读取内存而不是等待；这样的纹理可能晚一帧显示。",
            kind: Kind::Bool(&TEXTURE_NO_WAIT),
            apply: None,
        },
        Entry {
            group: "Textures",
            label: "热纹理",
            description: "通过其他视图（视频、加载画面）写入的纹理，会在一段时间内每帧检查，而不是每八帧。",
            kind: Kind::Bool(&TEXTURE_HOT),
            apply: None,
        },
        Entry {
            group: "Overlay",
            label: "覆盖层大小",
            description: "HUD 和菜单的大小（也会跟随画面高度）。",
            kind: number(&OVERLAY_SCALE, 0.5, 3.0, 2, "×"),
            apply: None,
        },
        Entry {
            group: "Overlay",
            label: "启动卡片",
            description: "右上角的小卡片，显示启动正在做什么（着色器、管线、游戏加载）。会记住设置供下次运行使用。",
            kind: Kind::Bool(&STARTUP_CARD),
            apply: Some(startup_card_changed),
        },
        Entry {
            group: "Overlay",
            label: "作弊页签",
            description: "在菜单中显示“作弊”页签（故事模式：治疗、通缉等级、修理载具、天气），点击时由游戏自身函数在更新中执行。默认关闭，会记住设置供下次运行使用。",
            kind: Kind::Bool(&CHEATS),
            apply: Some(cheats_changed),
        },
        Entry {
            group: "Frame generation",
            label: "帧生成",
            description: "AMD FSR 或 NVIDIA DLSS 帧生成：在游戏每两帧之间，用 PC 超分的深度和运动矢量生成一帧。若本次运行已启用则立即生效（FFX 或 Streamline 交换链），否则下次启动生效。游戏 HUD 不参与插帧（VICTORY_FRAMEGEN_HUDLESS）。会记住设置供下次运行使用。",
            kind: Kind::Bool(&FRAMEGEN),
            apply: Some(framegen_changed),
        },
        Entry {
            group: "Post-processing",
            label: "Vignette",
            description: "Darkens screen corners and edges via the game's PostFX vignette layers (TimeCycle and effect vignettes). Switches live on the next frame and is remembered for future runs.",
            kind: Kind::Bool(&VIGNETTE),
            apply: Some(vignette_changed),
        },
        Entry {
            group: "Post-processing",
            label: "Depth of field",
            description: "Blurs out-of-focus foreground and background areas in gameplay and cutscenes via the game's DoF pass. Turning off skips the DoF passes cleanly on the next frame and is remembered for future runs.",
            kind: Kind::Bool(&DOF),
            apply: Some(dof_changed),
        },
    ];
    &ENTRIES
}

/// The `VICTORY_*` variables of the environment, which the menu shows as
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
}
