//! Controller-first GTA-style floating Mod Menu, separate from the F1 drawer.
//!
//! Styled in ReVIctory's **Tactical Slate** palette (matte obsidian, crisp
//! architectural hairlines, Vice Amber accent, Emerald active state) and
//! anchored to the top-left corner so gameplay remains visible and playable.
//!
//! - Toggle open/close with a customizable controller button or 2-button combo
//!   (default: `LB + D-Pad Right`), configured in F1 → `HUD & Overlay`.
//! - Navigate with D-Pad Up/Down, adjust steppers with D-Pad Left/Right,
//!   confirm/toggle with A, and go back / close with B.
//! - Left/Right sticks and triggers remain free so the player can keep moving
//!   or driving while the Mod Menu is open.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, Once};
use std::time::Instant;

use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use super::feed::{self, Cheat};
use super::ui;

/// GameInput controller button bitmask constants (identical to
/// `victory_hle::modules::gameinput`).
pub mod btn {
    pub const MENU: u32 = 0x0001;
    pub const VIEW: u32 = 0x0002;
    pub const A: u32 = 0x0004;
    pub const B: u32 = 0x0008;
    pub const X: u32 = 0x0010;
    pub const Y: u32 = 0x0020;
    pub const UP: u32 = 0x0040;
    pub const DOWN: u32 = 0x0080;
    pub const LEFT: u32 = 0x0100;
    pub const RIGHT: u32 = 0x0200;
    pub const LB: u32 = 0x0400;
    pub const RB: u32 = 0x0800;
    pub const LS: u32 = 0x1000;
    pub const RS: u32 = 0x2000;
    pub const ALL: u32 = 0x3FFF;
    /// Default toggle combo: `LB + D-Pad Right`.
    pub const DEFAULT_TOGGLE: u32 = LB | RIGHT;
}

/// Ordered button names for display (modifiers first, then D-Pad, then face).
const BUTTON_LABELS: &[(u32, &str)] = &[
    (btn::LB, "LB"),
    (btn::RB, "RB"),
    (btn::LS, "L3"),
    (btn::RS, "R3"),
    (btn::VIEW, "View"),
    (btn::MENU, "Menu"),
    (btn::UP, "十字键上"),
    (btn::DOWN, "十字键下"),
    (btn::LEFT, "十字键左"),
    (btn::RIGHT, "十字键右"),
    (btn::A, "A"),
    (btn::B, "B"),
    (btn::X, "X"),
    (btn::Y, "Y"),
];

/// Short button labels for the compact footer legend strip.
const SHORT_BUTTON_LABELS: &[(u32, &str)] = &[
    (btn::LB, "LB"),
    (btn::RB, "RB"),
    (btn::LS, "L3"),
    (btn::RS, "R3"),
    (btn::VIEW, "View"),
    (btn::MENU, "Menu"),
    (btn::UP, "▲"),
    (btn::DOWN, "▼"),
    (btn::LEFT, "◀"),
    (btn::RIGHT, "▶"),
    (btn::A, "A"),
    (btn::B, "B"),
    (btn::X, "X"),
    (btn::Y, "Y"),
];

/// Controller navigation events pushed by `victory_hle::modules::gameinput`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Toggle,
}

// ============================================================================
// Persistent settings & live state atomics
// ============================================================================

static ENABLED: AtomicBool = AtomicBool::new(true);
/// What the feature started with, for the menu's "恢复本页设置".
static ENABLED_START: AtomicBool = AtomicBool::new(true);
static OPEN: AtomicBool = AtomicBool::new(false);
static BIND_MASK: AtomicU32 = AtomicU32::new(btn::DEFAULT_TOGGLE);
/// What the toggle bind started with, for the menu's "恢复本页设置".
static BIND_MASK_START: AtomicU32 = AtomicU32::new(btn::DEFAULT_TOGGLE);
static DIRTY_SEQ: AtomicU64 = AtomicU64::new(1);

static CAPTURING_BIND: AtomicBool = AtomicBool::new(false);
static CAPTURE_WAIT_CLEAR: AtomicBool = AtomicBool::new(false);
static CAPTURE_PEAK: AtomicU32 = AtomicU32::new(0);

fn enabled_initial_state(env_val: Option<&std::ffi::OsStr>, saved_val: Option<&str>) -> bool {
    if let Some(v) = env_val {
        return !matches!(v.to_string_lossy().trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false");
    }
    saved_val.is_none_or(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false"))
}

fn init_settings() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let env = std::env::var_os("VICTORY_MOD_MENU");
        let saved_en = super::saved("mod_menu_enabled");
        let on = enabled_initial_state(env.as_deref(), saved_en.as_deref());
        ENABLED.store(on, Ordering::Relaxed);
        ENABLED_START.store(on, Ordering::Relaxed);
        if let Some(saved_bind) = super::saved("mod_menu_bind")
            && let Some(mask) = parse_bind(&saved_bind)
        {
            BIND_MASK.store(mask, Ordering::Relaxed);
            BIND_MASK_START.store(mask, Ordering::Relaxed);
        }
    });
}

fn bump_dirty() {
    DIRTY_SEQ.fetch_add(1, Ordering::Relaxed);
}

/// Called by `overlay::feed` when game-thread cheat state or catalogs update
/// so an open Mod Menu reflects toggles/catalogs immediately on the next frame.
pub(crate) fn notify_external_change() {
    if OPEN.load(Ordering::Relaxed) {
        bump_dirty();
    }
}

static STATUS: Mutex<Option<(String, bool, Instant)>> = Mutex::new(None);

fn set_status(msg: impl Into<String>, ok: bool) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Some((msg.into(), ok, Instant::now()));
}

/// Records the real game-thread outcome for the status line when the Mod Menu is open.
pub(crate) fn on_cheat_outcome(ok: bool, text: &str) {
    if OPEN.load(Ordering::Relaxed) {
        set_status(text.to_owned(), ok);
        bump_dirty();
    }
}

/// Monotonic revision bumped whenever the Mod Menu opens, closes, navigates, or
/// changes state so `Panel` only re-tessellates when needed.
pub(crate) fn dirty_seq() -> u64 {
    DIRTY_SEQ.load(Ordering::Relaxed)
}

/// Whether the Controller Mod Menu feature is enabled in settings (default on).
pub fn is_enabled() -> bool {
    init_settings();
    super::enabled() && ENABLED.load(Ordering::Relaxed)
}

/// Whether the feature was enabled when the run started (`VICTORY_MOD_MENU` or saved
/// `mod_menu_enabled`), for the menu's "恢复本页设置".
pub(crate) fn enabled_start() -> bool {
    init_settings();
    ENABLED_START.load(Ordering::Relaxed)
}

/// Enables or disables the Controller Mod Menu and persists to `overlay.txt`.
pub fn set_enabled(on: bool) {
    init_settings();
    if ENABLED.swap(on, Ordering::Relaxed) != on {
        super::save("mod_menu_enabled", if on { "1" } else { "0" });
        tracing::info!(enabled = on, "modmenu: toggled");
    }
    if !on {
        cancel_bind_capture();
        set_open(false);
    }
    bump_dirty();
}

/// Whether the floating Mod Menu is currently visible on screen.
pub fn is_open() -> bool {
    is_enabled() && OPEN.load(Ordering::Relaxed)
}

/// Opens or closes the floating Mod Menu.
pub fn set_open(open: bool) {
    let want = open && is_enabled();
    let prev = OPEN.swap(want, Ordering::Relaxed);
    if want && !prev {
        // Ensure vehicle/weapon/weather/ped/clothing catalogs populate automatically.
        if feed::vehicles().is_empty() || feed::weapons().is_empty() {
            feed::request_cheat(Cheat::RefreshCatalogs);
        }
    }
    if want != prev {
        bump_dirty();
    }
}

/// Active controller toggle button/combo bitmask (never zero).
pub fn bind_mask() -> u32 {
    init_settings();
    let m = BIND_MASK.load(Ordering::Relaxed) & btn::ALL;
    if m == 0 { btn::DEFAULT_TOGGLE } else { m }
}

/// The controller toggle bind the run started with (`mod_menu_bind` or default),
/// for the menu's "恢复本页设置".
pub(crate) fn bind_mask_start() -> u32 {
    init_settings();
    let m = BIND_MASK_START.load(Ordering::Relaxed) & btn::ALL;
    if m == 0 { btn::DEFAULT_TOGGLE } else { m }
}

/// Updates the controller toggle button/combo bitmask and persists to `overlay.txt`.
pub fn set_bind_mask(mask: u32) {
    init_settings();
    let cleaned = mask & btn::ALL;
    if cleaned == 0 {
        return;
    }
    BIND_MASK.store(cleaned, Ordering::Relaxed);
    super::save("mod_menu_bind", &format!("{cleaned:#06x}"));
    tracing::info!(bind = %format_bind(cleaned), mask = format_args!("{cleaned:#06x}"), "modmenu: controller bind updated");
    bump_dirty();
}

/// Resets the controller toggle bind to the default (`LB + D-Pad Right`).
pub fn reset_bind() {
    cancel_bind_capture();
    set_bind_mask(btn::DEFAULT_TOGGLE);
}

/// Formats a GameInput button bitmask as human-readable text (e.g. `"LB + 十字键右"`).
pub fn format_bind(mask: u32) -> String {
    let mask = mask & btn::ALL;
    let parts: Vec<&str> = BUTTON_LABELS.iter().filter_map(|&(bit, name)| (mask & bit != 0).then_some(name)).collect();
    if parts.is_empty() { "未绑定".to_owned() } else { parts.join(" + ") }
}

/// Compact button combo label for the bottom legend strip (e.g. `"LB+▶"`).
fn format_bind_short(mask: u32) -> String {
    let mask = mask & btn::ALL;
    let parts: Vec<&str> =
        SHORT_BUTTON_LABELS.iter().filter_map(|&(bit, name)| (mask & bit != 0).then_some(name)).collect();
    if parts.is_empty() { "?".to_owned() } else { parts.join("+") }
}

/// Parses a persisted hex (`0x0600`) or decimal bitmask string.
pub fn parse_bind(raw: &str) -> Option<u32> {
    let s = raw.trim();
    let parsed = s
        .strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .or_else(|| s.parse::<u32>().ok())?;
    let masked = parsed & btn::ALL;
    (masked != 0).then_some(masked)
}

// ============================================================================
// Live controller bind capture (used in F1 -> HUD & Overlay)
// ============================================================================

/// Begins listening for the next controller button or 2-button combo.
pub fn start_bind_capture() {
    CAPTURE_PEAK.store(0, Ordering::Relaxed);
    CAPTURE_WAIT_CLEAR.store(true, Ordering::Relaxed);
    CAPTURING_BIND.store(true, Ordering::Release);
    bump_dirty();
}

/// Cancels any in-progress controller bind capture.
pub fn cancel_bind_capture() {
    if CAPTURING_BIND.swap(false, Ordering::Release) {
        CAPTURE_PEAK.store(0, Ordering::Relaxed);
        CAPTURE_WAIT_CLEAR.store(false, Ordering::Relaxed);
        bump_dirty();
    }
}

/// Whether the F1 menu is currently listening for a controller button bind.
pub fn is_capturing_bind() -> bool {
    CAPTURING_BIND.load(Ordering::Acquire)
}

/// Returns the buttons currently captured in an in-progress bind preview.
pub fn bind_capture_preview() -> u32 {
    CAPTURE_PEAK.load(Ordering::Relaxed)
}

/// Feeds the current raw physical controller button mask during bind capture.
///
/// Supports both single-button taps and 2-button combos:
/// - Waits for an initial all-released state so previously held buttons aren't recorded.
/// - Accumulates up to 2 distinct buttons pressed while held.
/// - Commits the captured bind once all buttons are released.
///
/// Returns `true` when a new bind has just been committed.
pub fn feed_bind_capture(raw_buttons: u32) -> bool {
    if !CAPTURING_BIND.load(Ordering::Acquire) {
        return false;
    }
    let held = raw_buttons & btn::ALL;
    if CAPTURE_WAIT_CLEAR.load(Ordering::Relaxed) {
        if held == 0 {
            CAPTURE_WAIT_CLEAR.store(false, Ordering::Relaxed);
        }
        return false;
    }
    let peak = CAPTURE_PEAK.load(Ordering::Relaxed);
    if held != 0 {
        // Add newly pressed buttons up to a maximum of 2 buttons in a combo.
        let mut next = peak;
        for &(bit, _) in BUTTON_LABELS {
            if held & bit != 0 && next & bit == 0 && next.count_ones() < 2 {
                next |= bit;
            }
        }
        if next != peak {
            CAPTURE_PEAK.store(next, Ordering::Relaxed);
            bump_dirty();
        }
        return false;
    }
    // All buttons released: commit if at least one button was pressed.
    if peak != 0 {
        CAPTURING_BIND.store(false, Ordering::Release);
        CAPTURE_PEAK.store(0, Ordering::Relaxed);
        set_bind_mask(peak);
        return true;
    }
    false
}

// ============================================================================
// Menu hierarchy & state
// ============================================================================

const MAX_VISIBLE_ROWS: usize = 11;

const TIME_SCALE_STEPS: &[(f32, &str)] = &[
    (0.25, "0.25×"),
    (0.50, "0.50×"),
    (0.75, "0.75×"),
    (1.00, "1.0×"),
    (1.50, "1.5×"),
    (2.00, "2.0×"),
    (3.00, "3.0×"),
];

const GRAVITY_STEPS: &[(f32, &str)] = &[
    (-9.8, "正常"),
    (-1.62, "月球"),
    (-3.5, "低重力"),
    (0.0, "零重力"),
    (-20.0, "超重"),
    (9.8, "反向"),
];

const SUPER_JUMP_LABELS: [&str; 4] = ["关闭", "2×", "4×", "8×"];
const SNOW_LABELS: [&str; 4] = ["关闭", "地面积雪", "降雪", "暴风雪"];

const FOV_STEPS: &[(f32, &str)] = &[
    (0.0, "原生"),
    (45.0, "45°"),
    (55.0, "55°"),
    (65.0, "65°"),
    (75.0, "75°"),
    (85.0, "85°"),
    (95.0, "95°"),
    (105.0, "105°"),
    (115.0, "115°"),
];

const FPS_STEPS: &[(Option<f32>, &str)] = &[
    (None, "游戏默认"),
    (Some(33.333), "30 帧"),
    (Some(25.0), "40 帧"),
    (Some(22.222), "45 帧"),
    (Some(16.667), "60 帧"),
    (Some(13.889), "72 帧"),
    (Some(11.111), "90 帧"),
    (Some(8.333), "120 帧"),
    (Some(6.944), "144 帧"),
    (Some(0.0), "不限制"),
];

/// Verified Rockstar timecycle visual modes (matching F1 Trainer).
const VISUAL_MODE_STEPS: &[(u32, &str)] = &[
    (0, "关闭"),
    (0x9b1e_41eb, "彩虹镜面"),
    (0x6f07_75fe, "全白黏土"),
    (0x8263_1cb5, "全黑胶片"),
    (0xc395_dd3e, "粉彩波普"),
    (0xcf79_f506, "蓝图世界"),
    (0x812e_8de0, "血月"),
    (0x496b_aac7, "亮粉蒸汽波"),
    (0x26a6_58d1, "10× 延时"),
    (0x93ca_bf68, "运动拖影"),
    (0xd910_3da6, "鱼眼镜头"),
    (0xc2ca_111a, "桶形畸变"),
    (0xa7ac_e748, "霓虹水"),
    (0x3975_0ada, "黑白单色"),
    (0x00ab_9944, "复古胶片"),
    (0x5b28_4e40, "暖色电影"),
    (0x818c_1aeb, "高对比"),
    (0x2796_a53e, "素描白化"),
    (0x8655_eac1, "夜视"),
    (0x4ad6_5417, "街机 CRT"),
    (0x35e3_b679, "监控摄像头"),
    (0x125a_960c, "5× 超级月亮"),
    (0xbeea_b780, "轻度停电"),
    (0xcb4c_2c7f, "Mandy 幻境"),
    (0x03e4_b6c9, "大麻迷雾"),
    (0x1f06_240b, "可卡因亢奋"),
    (0xd554_bce7, "MKU 幻境"),
    (0x284f_e3d3, "地狱之环"),
    (0xe992_8d30, "致幻之旅"),
    (0xb211_4fee, "UFO 遗弃"),
    (0xf281_3c17, "幽灵旅馆"),
    (0x5469_07f3, "小丑停电"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    Root,
    Player,
    Vehicles,
    VehicleClasses,
    VehicleClass(String),
    Weapons,
    WeaponCategories,
    WeaponCategory(String),
    World,
    WeatherList,
    Npcs,
    NpcGroup(String),
    Wardrobe,
    Outfits,
    ClothingItems,
    Visuals,
    QuickSettings,
}

impl Page {
    fn title(&self) -> String {
        match self {
            Page::Root => "主菜单".to_owned(),
            Page::Player => "玩家".to_owned(),
            Page::Vehicles => "载具".to_owned(),
            Page::VehicleClasses => "载具 › 生成".to_owned(),
            Page::VehicleClass(c) => format!("生成 › {}", c.to_ascii_uppercase()),
            Page::Weapons => "武器".to_owned(),
            Page::WeaponCategories => "武器 › 发放".to_owned(),
            Page::WeaponCategory(c) => format!("武器 › {}", c.to_ascii_uppercase()),
            Page::World => "世界与天气".to_owned(),
            Page::WeatherList => "世界 › 天气".to_owned(),
            Page::Npcs => "NPC 生成器".to_owned(),
            Page::NpcGroup(g) => format!("NPC › {}", g.to_ascii_uppercase()),
            Page::Wardrobe => "衣柜".to_owned(),
            Page::Outfits => "衣柜 › 套装".to_owned(),
            Page::ClothingItems => "衣柜 › 服装".to_owned(),
            Page::Visuals => "视觉与相机".to_owned(),
            Page::QuickSettings => "快捷设置".to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
struct Frame {
    page: Page,
    selected: usize,
    scroll: usize,
}

#[derive(Clone, Debug)]
enum ItemKind {
    Submenu { target: Page, badge: Option<String> },
    Toggle { on: bool },
    Stepper { value: String },
    Action,
    Info { value: String },
}

#[derive(Clone, Copy, Debug)]
enum ItemAction {
    None,
    // Player
    GodMode,
    FortifiedHealth,
    Heal,
    AddCash,
    NeverWanted,
    SixStar,
    WantedStep,
    ClearWanted,
    InfiniteStamina,
    Invisible,
    SuperJump,
    RevealMap,
    TeleportWaypoint,
    TeleportFreeCam,
    // Vehicles
    WarpInSpawnToggle,
    SpawnVehicle(u64),
    RepairVehicle,
    FlipVehicle,
    VehicleGodMode,
    NoVehicleTracker,
    VehicleBoost,
    VehicleSuperBrake,
    VehicleJump,
    WarpIntoLastVehicle,
    DeleteVehicle,
    // Weapons
    InfiniteAmmo,
    AutoEquipToggle,
    GiveWeapon(u32),
    // World
    LockWeatherToggle,
    ClearWeatherOverride,
    NextWeather,
    SetWeather(u32),
    SnowMode,
    HourStep,
    FreezeTime,
    TimeScaleStep,
    GravityStep,
    CityBlackout,
    LightningFlash,
    LightningBolt,
    // NPCs
    SpawnPed(u64),
    DeleteLastPed,
    // Wardrobe
    EquipOutfit(u32),
    EquipClothing(u32),
    RefreshCatalogs,
    // Visuals & Camera
    FreeCam,
    FovStep,
    VisualModeStep,
    Vignette,
    DepthOfField,
    Wireframe,
    // Quick Settings
    HwRayTracing,
    FpsCapStep,
    ShowF3Hud,
    ShowSpeedo,
    SpeedoUnitStep,
    // Global
    ResetAllCheats,
}

#[derive(Clone, Debug)]
struct MenuItem {
    label: String,
    desc: String,
    kind: ItemKind,
    action: ItemAction,
}

struct ModMenuState {
    stack: Vec<Frame>,
    warp_into_vehicle: bool,
    auto_equip_weapon: bool,
    lock_weather: bool,
    hour_cursor: u8,
}

impl Default for ModMenuState {
    fn default() -> Self {
        Self {
            stack: vec![Frame { page: Page::Root, selected: 0, scroll: 0 }],
            warp_into_vehicle: true,
            auto_equip_weapon: true,
            lock_weather: false,
            hour_cursor: 12,
        }
    }
}

impl ModMenuState {
    fn top(&self) -> &Frame {
        self.stack.last().expect("modmenu stack is never empty")
    }

    fn top_mut(&mut self) -> &mut Frame {
        if self.stack.is_empty() {
            self.stack.push(Frame { page: Page::Root, selected: 0, scroll: 0 });
        }
        self.stack.last_mut().unwrap()
    }

    fn set_status(&mut self, msg: impl Into<String>, ok: bool) {
        set_status(msg, ok);
    }

    fn clamp_top(&mut self, len: usize) {
        let top = self.top_mut();
        if len == 0 {
            top.selected = 0;
            top.scroll = 0;
            return;
        }
        if top.selected >= len {
            top.selected = len - 1;
        }
        if top.selected < top.scroll {
            top.scroll = top.selected;
        } else if top.selected >= top.scroll + MAX_VISIBLE_ROWS {
            top.scroll = top.selected + 1 - MAX_VISIBLE_ROWS;
        }
        let max_scroll = len.saturating_sub(MAX_VISIBLE_ROWS);
        if top.scroll > max_scroll {
            top.scroll = max_scroll;
        }
    }
}

static STATE: Mutex<Option<ModMenuState>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut ModMenuState) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(ModMenuState::default);
    f(st)
}

fn npc_bucket_label(name: &str) -> String {
    let first = name.chars().find(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase());
    match first {
        Some('A'..='C') => "A – C".to_owned(),
        Some('D'..='F') => "D – F".to_owned(),
        Some('G'..='I') => "G – I".to_owned(),
        Some('J'..='L') => "J – L".to_owned(),
        Some('M'..='O') => "M – O".to_owned(),
        Some('P'..='R') => "P – R".to_owned(),
        Some('S'..='U') => "S – U".to_owned(),
        Some('V'..='Z') => "V – Z".to_owned(),
        _ => "0 – 9 / 其他".to_owned(),
    }
}

fn current_time_scale_idx() -> usize {
    let cur = feed::time_scale();
    TIME_SCALE_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, (a, _)), (_, (b, _))| (cur - *a).abs().total_cmp(&(cur - *b).abs()))
        .map_or(3, |(i, _)| i)
}

fn current_gravity_idx() -> usize {
    let cur = feed::gravity();
    GRAVITY_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, (a, _)), (_, (b, _))| (cur - *a).abs().total_cmp(&(cur - *b).abs()))
        .map_or(0, |(i, _)| i)
}

fn current_fov_idx() -> usize {
    let cur = feed::camera_fov_override();
    if cur <= 0.1 {
        return 0;
    }
    FOV_STEPS
        .iter()
        .enumerate()
        .skip(1)
        .min_by(|(_, (a, _)), (_, (b, _))| (cur - *a).abs().total_cmp(&(cur - *b).abs()))
        .map_or(0, |(i, _)| i)
}

fn current_visual_mode_idx() -> usize {
    let h = feed::visual_mode_hash();
    VISUAL_MODE_STEPS.iter().position(|&(hash, _)| hash == h).unwrap_or(0)
}

fn current_fps_step_idx() -> usize {
    if !crate::live::FRAME_INTERVAL_SET.get() {
        return 0;
    }
    let ms = crate::live::FRAME_INTERVAL_MS.get();
    if ms <= 0.05 {
        return FPS_STEPS.len() - 1;
    }
    FPS_STEPS
        .iter()
        .enumerate()
        .skip(1)
        .filter_map(|(i, &(opt, _))| opt.filter(|&v| v > 0.05).map(|v| (i, (ms - v).abs())))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(i, _)| i)
}

fn active_cheat_count() -> usize {
    usize::from(feed::god_mode())
        + usize::from(feed::fortified_health())
        + usize::from(feed::invisible())
        + usize::from(feed::super_jump() > 0)
        + usize::from(feed::never_wanted())
        + usize::from(feed::six_star_unlock())
        + usize::from(feed::infinite_ammo())
        + usize::from(feed::infinite_stamina())
        + usize::from(feed::vehicle_god_mode())
        + usize::from(feed::no_vehicle_tracker())
        + usize::from(feed::snow_mode() > 0)
        + usize::from(feed::city_blackout())
        + usize::from(feed::freeze_time())
        + usize::from(feed::reveal_map())
        + usize::from((feed::time_scale() - 1.0).abs() > 0.02)
        + usize::from((feed::gravity() - (-9.8)).abs() > 0.05)
        + usize::from(feed::visual_mode_hash() != 0)
        + usize::from(feed::freecam_enabled())
        + usize::from(feed::camera_fov_override() > 0.0)
        + usize::from(crate::live::WIREFRAME.get())
}

fn build_items(st: &ModMenuState) -> Vec<MenuItem> {
    let sub = |label: &str, desc: &str, target: Page, badge: Option<String>| MenuItem {
        label: label.to_owned(),
        desc: desc.to_owned(),
        kind: ItemKind::Submenu { target, badge },
        action: ItemAction::None,
    };
    let tog = |label: &str, desc: &str, on: bool, action: ItemAction| MenuItem {
        label: label.to_owned(),
        desc: desc.to_owned(),
        kind: ItemKind::Toggle { on },
        action,
    };
    let step = |label: &str, desc: &str, value: String, action: ItemAction| MenuItem {
        label: label.to_owned(),
        desc: desc.to_owned(),
        kind: ItemKind::Stepper { value },
        action,
    };
    let act = |label: &str, desc: &str, action: ItemAction| MenuItem {
        label: label.to_owned(),
        desc: desc.to_owned(),
        kind: ItemKind::Action,
        action,
    };

    match &st.top().page {
        Page::Root => {
            let active = active_cheat_count();
            let active_badge = (active > 0).then(|| format!("{active} 项开启"));
            vec![
                sub("玩家", "无敌、通缉等级、生命、现金、耐力、超级跳跃与传送。", Page::Player, None),
                sub("载具", "生成任意载具、维修、翻正、无敌、火箭加速与超级刹车。", Page::Vehicles, None),
                sub("武器", "无限弹药，并从游戏目录实时发放武器。", Page::Weapons, None),
                sub("世界与天气", "天气选择、雪模式、时钟、游戏速度、重力与停电。", Page::World, None),
                sub("NPC 生成器", "从实时模型目录生成行人 NPC，或删除上次生成的 NPC。", Page::Npcs, None),
                sub("衣柜", "为当前角色穿脱套装与单件服装。", Page::Wardrobe, None),
                sub("视觉与相机", "自由视角、FOV 覆盖、Rockstar 视觉滤镜、暗角与景深。", Page::Visuals, None),
                sub("快捷设置", "DXR 1.1 实时光线追踪、帧率上限、F3 HUD 与载具速度表。", Page::QuickSettings, None),
                MenuItem {
                    label: "重置全部修改项".to_owned(),
                    desc: "关闭所有已启用的修改项，并重置重力、时间缩放、FOV 与视觉滤镜。".to_owned(),
                    kind: if let Some(b) = active_badge {
                        ItemKind::Info { value: b }
                    } else {
                        ItemKind::Action
                    },
                    action: ItemAction::ResetAllCheats,
                },
            ]
        }

        Page::Player => vec![
            tog("无敌模式", "玩家原生无敌，并自动补满生命。", feed::god_mode(), ItemAction::GodMode),
            tog("强化护盾", "获得金色强化护盾层。", feed::fortified_health(), ItemAction::FortifiedHealth),
            act("治疗玩家", "立即把玩家生命补满。", ItemAction::Heal),
            act("增加现金", "通过游戏原生奖励流程发放现金。", ItemAction::AddCash),
            tog("永不通缉", "把最高通缉等级锁定为零，警察永不追捕。", feed::never_wanted(), ItemAction::NeverWanted),
            tog("六星通缉上限", "解锁六星最高通缉等级（默认五星）。", feed::six_star_unlock(), ItemAction::SixStar),
            step("通缉等级", "十字键左/右降低或提高星数 · A 清除通缉。", "-1 ★  /  +1 ★".to_owned(), ItemAction::WantedStep),
            act("清除通缉", "立即清除当前通缉等级。", ItemAction::ClearWanted),
            tog("无限耐力", "冲刺与行动耐力始终保持满值。", feed::infinite_stamina(), ItemAction::InfiniteStamina),
            tog("隐身", "切换玩家模型渲染隐身。", feed::invisible(), ItemAction::Invisible),
            step(
                "超级跳跃",
                "十字键左/右或 A 循环切换跳跃高度倍数。",
                SUPER_JUMP_LABELS[usize::from(feed::super_jump().min(3))].to_owned(),
                ItemAction::SuperJump,
            ),
            tog("显示完整地图", "清除暂停地图与小地图上的战争迷雾。", feed::reveal_map(), ItemAction::RevealMap),
            act("传送到导航点", "把你（或当前载具）传送到地图上已激活的 GPS 导航点。", ItemAction::TeleportWaypoint),
            act("传送到自由视角", "把玩家或载具移动到当前自由视角坐标。", ItemAction::TeleportFreeCam),
        ],

        Page::Vehicles => {
            let count = feed::vehicles().len();
            let badge = (count > 0).then(|| count.to_string());
            vec![
                sub("生成载具", "按类别浏览实时载具模型。", Page::VehicleClasses, badge),
                tog("生成后自动上车", "生成载具后自动把玩家放入驾驶座。", st.warp_into_vehicle, ItemAction::WarpInSpawnToggle),
                act("维修载具", "完全修复当前载具的车身损伤与损坏部件。", ItemAction::RepairVehicle),
                act("翻正载具", "把当前载具重新放回车轮着地状态。", ItemAction::FlipVehicle),
                tog("载具无敌", "载具原生无敌、免疫损伤并自动维修。", feed::vehicle_god_mode(), ItemAction::VehicleGodMode),
                tog("无 GPS 追踪器", "移除当前与附近载具上的防盗追踪器。", feed::no_vehicle_tracker(), ItemAction::NoVehicleTracker),
                act("火箭加速", "给当前载具一个瞬时前冲速度。", ItemAction::VehicleBoost),
                act("超级刹车", "让当前载具瞬间停死。", ItemAction::VehicleSuperBrake),
                act("载具跳跃", "把当前载具向上弹起。", ItemAction::VehicleJump),
                act("进入上次生成的载具", "把你传送到上次生成载具的驾驶座。", ItemAction::WarpIntoLastVehicle),
                act("删除载具", "删除当前或上次生成的载具。", ItemAction::DeleteVehicle),
            ]
        }

        Page::VehicleClasses => {
            let vehicles = feed::vehicles();
            if vehicles.is_empty() {
                return vec![act(
                    "刷新载具目录",
                    "载具目录进入游戏世界后才会加载。按 A 立即刷新。",
                    ItemAction::RefreshCatalogs,
                )];
            }
            let mut by_class: BTreeMap<String, usize> = BTreeMap::new();
            for v in &vehicles {
                let cls = if v.class_name.trim().is_empty() { "其他" } else { v.class_name.trim() };
                *by_class.entry(cls.to_owned()).or_default() += 1;
            }
            by_class
                .into_iter()
                .map(|(cls, n)| {
                    sub(
                        &cls,
                        &format!("{cls} 分类共 {n} 辆载具。按 A 浏览并生成。"),
                        Page::VehicleClass(cls.clone()),
                        Some(n.to_string()),
                    )
                })
                .collect()
        }

        Page::VehicleClass(class) => {
            let mut list: Vec<_> = feed::vehicles()
                .into_iter()
                .filter(|v| {
                    let cls = if v.class_name.trim().is_empty() { "其他" } else { v.class_name.trim() };
                    cls.eq_ignore_ascii_case(class)
                })
                .collect();
            list.sort_by_key(|a| a.display_label().to_ascii_lowercase());
            if list.is_empty() {
                return vec![MenuItem {
                    label: "该分类没有载具".to_owned(),
                    desc: "按 B 返回。".to_owned(),
                    kind: ItemKind::Info { value: String::new() },
                    action: ItemAction::None,
                }];
            }
            let warp_hint = if st.warp_into_vehicle { "生成并把你送入车内" } else { "在你前方生成" };
            list.into_iter()
                .map(|v| {
                    let label = v.display_label();
                    act(&label, &format!("按 A 生成 {label}（{warp_hint}）。"), ItemAction::SpawnVehicle(v.hash))
                })
                .collect()
        }

        Page::Weapons => {
            let count = feed::weapons().len();
            let badge = (count > 0).then(|| count.to_string());
            vec![
                tog("无限弹药", "武器与载具弹匣无限、备弹无限。", feed::infinite_ammo(), ItemAction::InfiniteAmmo),
                tog("发放后自动装备", "发放武器时直接装到手中。", st.auto_equip_weapon, ItemAction::AutoEquipToggle),
                sub("发放武器", "从实时武器目录浏览全部武器。", Page::WeaponCategories, badge),
            ]
        }

        Page::WeaponCategories => {
            let weapons = feed::weapons();
            if weapons.is_empty() {
                return vec![act(
                    "刷新武器目录",
                    "武器列表进入游戏世界后才会填充。按 A 立即刷新。",
                    ItemAction::RefreshCatalogs,
                )];
            }
            let mut by_cat: BTreeMap<String, usize> = BTreeMap::new();
            for w in &weapons {
                let cat = if w.category.trim().is_empty() { "其他" } else { w.category.trim() };
                *by_cat.entry(cat.to_owned()).or_default() += 1;
            }
            by_cat
                .into_iter()
                .map(|(cat, n)| {
                    sub(
                        &cat,
                        &format!("{cat} 分类共 {n} 件武器。按 A 浏览。"),
                        Page::WeaponCategory(cat.clone()),
                        Some(n.to_string()),
                    )
                })
                .collect()
        }

        Page::WeaponCategory(cat) => {
            let mut list: Vec<_> = feed::weapons()
                .into_iter()
                .filter(|w| {
                    let c = if w.category.trim().is_empty() { "其他" } else { w.category.trim() };
                    c.eq_ignore_ascii_case(cat)
                })
                .collect();
            list.sort_by_key(|a| a.name.to_ascii_lowercase());
            list.into_iter()
                .map(|w| {
                    let desc = if w.has_ammo {
                        format!("按 A 发放 {} 并装满弹药。", w.name)
                    } else {
                        format!("按 A 发放 {}。", w.name)
                    };
                    act(&w.name, &desc, ItemAction::GiveWeapon(w.hash))
                })
                .collect()
        }

        Page::World => {
            let wc = feed::weathers();
            let cur_weather = wc
                .entries
                .iter()
                .find(|w| w.index == wc.current_to)
                .map(|w| w.name.clone());
            vec![
                sub("天气选择", "选择任意实时游戏天气，或恢复动态循环。", Page::WeatherList, cur_weather),
                tog("锁定所选天气", "开启后，在天气选择中选定的天气会一直保持。", st.lock_weather, ItemAction::LockWeatherToggle),
                step(
                    "雪模式",
                    "十字键左/右或 A 循环切换地面积雪、降雪与暴风雪。",
                    SNOW_LABELS[usize::from(feed::snow_mode().min(3))].to_owned(),
                    ItemAction::SnowMode,
                ),
                step(
                    "时间",
                    "十字键左/右即时调整时钟小时 · A 应用。",
                    format!("{:02}:00", st.hour_cursor),
                    ItemAction::HourStep,
                ),
                tog("冻结时间", "暂停或恢复游戏内时钟。", feed::freeze_time(), ItemAction::FreezeTime),
                step(
                    "游戏速度",
                    "十字键左/右调整全局模拟速度。",
                    TIME_SCALE_STEPS[current_time_scale_idx()].1.to_owned(),
                    ItemAction::TimeScaleStep,
                ),
                step(
                    "世界重力",
                    "十字键左/右切换重力预设（正常、月球、零重力、反向）。",
                    GRAVITY_STEPS[current_gravity_idx()].1.to_owned(),
                    ItemAction::GravityStep,
                ),
                tog("城市停电", "切断全市所有区域的电网照明。", feed::city_blackout(), ItemAction::CityBlackout),
                act("闪电", "立即触发一次天空闪电。", ItemAction::LightningFlash),
                act("落雷", "在你前方的地面打出闪电。", ItemAction::LightningBolt),
            ]
        }

        Page::WeatherList => {
            let wc = feed::weathers();
            let mut items = vec![
                act("恢复动态天气", "清除天气锁定并恢复自然循环。", ItemAction::ClearWeatherOverride),
                act("下一个天气", "立即切换到下一个天气状态。", ItemAction::NextWeather),
            ];
            if wc.entries.is_empty() {
                items.push(act("刷新天气目录", "天气列表进入游戏世界后才会填充。按 A 刷新。", ItemAction::RefreshCatalogs));
            } else {
                for w in &wc.entries {
                    let active = w.index == wc.current_to;
                    items.push(MenuItem {
                        label: w.name.clone(),
                        desc: if st.lock_weather {
                            format!("按 A 把天气设定并锁定为 {}。", w.name)
                        } else {
                            format!("按 A 把天气过渡为 {}。", w.name)
                        },
                        kind: if active {
                            ItemKind::Info { value: if wc.locked { "已锁定".to_owned() } else { "当前生效".to_owned() } }
                        } else {
                            ItemKind::Action
                        },
                        action: ItemAction::SetWeather(w.index),
                    });
                }
            }
            items
        }

        Page::Npcs => {
            let peds = feed::peds();
            let mut items = vec![act("删除上次生成的 NPC", "移除最近一次由修改器生成的 NPC。", ItemAction::DeleteLastPed)];
            if peds.is_empty() {
                items.push(act("刷新 NPC 目录", "NPC 目录进入游戏世界后才会加载。按 A 立即刷新。", ItemAction::RefreshCatalogs));
                return items;
            }
            let mut buckets: BTreeMap<String, usize> = BTreeMap::new();
            for p in &peds {
                *buckets.entry(npc_bucket_label(&p.name)).or_default() += 1;
            }
            for (bucket, n) in buckets {
                items.push(sub(
                    &format!("模型  {bucket}"),
                    &format!("{bucket} 分组共有 {n} 个 NPC 模型。按 A 浏览并生成。"),
                    Page::NpcGroup(bucket),
                    Some(n.to_string()),
                ));
            }
            items
        }

        Page::NpcGroup(bucket) => {
            let mut list: Vec<_> = feed::peds()
                .into_iter()
                .filter(|p| npc_bucket_label(&p.name) == *bucket)
                .collect();
            list.sort_by_key(|a| a.name.to_ascii_lowercase());
            list.into_iter()
                .map(|p| act(&p.name, &format!("按 A 在你前方生成 NPC“{}”。", p.name), ItemAction::SpawnPed(p.hash)))
                .collect()
        }

        Page::Wardrobe => {
            let cat = feed::clothing();
            let outfit_badge = (!cat.outfits.is_empty()).then(|| cat.outfits.len().to_string());
            let item_badge = (!cat.items.is_empty()).then(|| cat.items.len().to_string());
            vec![
                sub("套装", "穿上或脱下整套服装（A = 穿上，左 = 脱下）。", Page::Outfits, outfit_badge),
                sub("服装单品", "穿上或脱下单件服装（A = 穿上，左 = 脱下）。", Page::ClothingItems, item_badge),
                act("刷新衣柜", "重新扫描当前角色的实时套装与服装。", ItemAction::RefreshCatalogs),
            ]
        }

        Page::Outfits => {
            let cat = feed::clothing();
            if cat.outfits.is_empty() {
                return vec![act("刷新衣柜", "尚未加载套装。进入游戏世界后按 A 刷新。", ItemAction::RefreshCatalogs)];
            }
            cat.outfits
                .into_iter()
                .map(|o| act(&o.name, "按 A 或十字键右穿上 · 十字键左脱下。", ItemAction::EquipOutfit(o.hash)))
                .collect()
        }

        Page::ClothingItems => {
            let cat = feed::clothing();
            if cat.items.is_empty() {
                return vec![act("刷新衣柜", "尚未加载服装单品。进入游戏世界后按 A 刷新。", ItemAction::RefreshCatalogs)];
            }
            cat.items
                .into_iter()
                .map(|c| act(&c.name, "按 A 或十字键右穿上 · 十字键左脱下。", ItemAction::EquipClothing(c.hash)))
                .collect()
        }

        Page::Visuals => vec![
            tog("自由视角", "分离相机，可自由飞行漫游世界。", feed::freecam_enabled(), ItemAction::FreeCam),
            act("传送到自由视角", "把玩家或载具移动到自由视角所在位置。", ItemAction::TeleportFreeCam),
            step(
                "相机 FOV",
                "十字键左/右覆盖相机视野（原生 = 游戏默认）。",
                FOV_STEPS[current_fov_idx()].1.to_owned(),
                ItemAction::FovStep,
            ),
            step(
                "视觉滤镜",
                "十字键左/右循环内置 Rockstar 时段滤镜。",
                VISUAL_MODE_STEPS[current_visual_mode_idx()].1.to_owned(),
                ItemAction::VisualModeStep,
            ),
            tog("暗角", "实时切换屏幕边缘后期暗角。", crate::live::VIGNETTE.get(), ItemAction::Vignette),
            tog("景深", "实时切换后期景深虚化。", crate::live::DOF.get(), ItemAction::DepthOfField),
            tog("线框模式", "把深度测试过的 3D 世界几何用 D3D12 线框渲染（HUD 保持实体）。", crate::live::WIREFRAME.get(), ItemAction::Wireframe),
        ],

        Page::QuickSettings => {
            let mut items = Vec::new();
            #[cfg(windows)]
            {
                if crate::hwrt::ready() {
                    items.push(tog(
                        "硬件光线追踪",
                        "实时切换 DXR 1.1 硬件光线追踪（等同 F5 / 显示页）。",
                        crate::hwrt::live_enabled(),
                        ItemAction::HwRayTracing,
                    ));
                } else {
                    items.push(MenuItem {
                        label: "硬件光线追踪".to_owned(),
                        desc: "需先在启动器中启用光线追踪，才能在游戏内实时切换 DXR 1.1。".to_owned(),
                        kind: ItemKind::Info { value: "关".to_owned() },
                        action: ItemAction::None,
                    });
                }
            }
            items.push(step(
                "帧率上限",
                "十字键左/右调整实时帧率上限（跨重启记住）。",
                FPS_STEPS[current_fps_step_idx()].1.to_owned(),
                ItemAction::FpsCapStep,
            ));
            items.push(tog("显示 F3 HUD", "切换 F3 性能遥测浮层。", super::hud_shown(), ItemAction::ShowF3Hud));
            items.push(tog("载具速度表", "驾驶时右下角显示转速、档位与速度。", super::speedo_enabled(), ItemAction::ShowSpeedo));
            items.push(step(
                "速度表单位",
                "十字键左/右或 A 在 MPH 与 KM/H 之间切换。",
                if super::speedo_metric() { "KM/H".to_owned() } else { "MPH".to_owned() },
                ItemAction::SpeedoUnitStep,
            ));
            items
        }
    }
}

fn cycle_index(cur: usize, len: usize, delta: i32) -> usize {
    if len == 0 {
        return 0;
    }
    ((cur as isize + delta as isize).rem_euclid(len as isize)) as usize
}

fn apply_item(st: &mut ModMenuState, item: &MenuItem, delta: i32) {
    // Submenus open on Confirm or Right.
    if let ItemKind::Submenu { target, .. } = &item.kind {
        if delta >= 0 {
            st.stack.push(Frame { page: target.clone(), selected: 0, scroll: 0 });
        }
        return;
    }

    // For plain actions, only fire on Confirm (`delta == 0`).
    if matches!(item.kind, ItemKind::Action | ItemKind::Info { .. })
        && delta != 0
        && !matches!(item.action, ItemAction::EquipOutfit(_) | ItemAction::EquipClothing(_))
    {
        return;
    }

    let step = if delta == 0 { 1 } else { delta };
    match item.action {
        ItemAction::None => {}
        // Player
        ItemAction::GodMode => {
            let next = !feed::god_mode();
            feed::request_cheat(Cheat::GodMode(next));
            st.set_status(if next { "无敌模式：开" } else { "无敌模式：关" }, true);
        }
        ItemAction::FortifiedHealth => {
            let next = !feed::fortified_health();
            feed::request_cheat(Cheat::FortifiedHealth(next));
            st.set_status(if next { "强化护盾：开" } else { "强化护盾：关" }, true);
        }
        ItemAction::Heal => {
            feed::request_cheat(Cheat::Heal);
            st.set_status("已治疗玩家", true);
        }
        ItemAction::AddCash => {
            feed::request_cheat(Cheat::AddCash);
            st.set_status("已增加现金", true);
        }
        ItemAction::NeverWanted => {
            let next = !feed::never_wanted();
            feed::request_cheat(Cheat::NeverWanted(next));
            st.set_status(if next { "永不通缉：开" } else { "永不通缉：关" }, true);
        }
        ItemAction::SixStar => {
            let next = !feed::six_star_unlock();
            feed::request_cheat(Cheat::UnlockSixStar(next));
            st.set_status(if next { "六星通缉上限：开" } else { "六星通缉上限：关" }, true);
        }
        ItemAction::WantedStep => {
            if delta < 0 {
                feed::request_cheat(Cheat::WantedDown);
                st.set_status("通缉等级已降低", true);
            } else if delta > 0 {
                feed::request_cheat(Cheat::WantedUp);
                st.set_status("通缉等级已提高", true);
            } else {
                feed::request_cheat(Cheat::ClearWanted);
                st.set_status("通缉等级已清除", true);
            }
        }
        ItemAction::ClearWanted => {
            feed::request_cheat(Cheat::ClearWanted);
            st.set_status("通缉等级已清除", true);
        }
        ItemAction::InfiniteStamina => {
            let next = !feed::infinite_stamina();
            feed::request_cheat(Cheat::InfiniteStamina(next));
            st.set_status(if next { "无限耐力：开" } else { "无限耐力：关" }, true);
        }
        ItemAction::Invisible => {
            let next = !feed::invisible();
            feed::request_cheat(Cheat::Invisible(next));
            st.set_status(if next { "隐身：开" } else { "隐身：关" }, true);
        }
        ItemAction::SuperJump => {
            let next = cycle_index(usize::from(feed::super_jump()), 4, step) as u8;
            feed::request_cheat(Cheat::SuperJump(next));
            st.set_status(format!("超级跳跃：{}", SUPER_JUMP_LABELS[usize::from(next)]), true);
        }
        ItemAction::RevealMap => {
            let next = !feed::reveal_map();
            feed::request_cheat(Cheat::RevealMap(next));
            st.set_status(if next { "显示地图：开" } else { "显示地图：关" }, true);
        }
        ItemAction::TeleportWaypoint => {
            feed::request_cheat(Cheat::TeleportWaypoint);
            st.set_status("正在传送到 GPS 导航点", true);
        }
        ItemAction::TeleportFreeCam => {
            feed::request_cheat(Cheat::TeleportToFreeCam);
            st.set_status("已传送到自由视角", true);
        }

        // Vehicles
        ItemAction::WarpInSpawnToggle => {
            st.warp_into_vehicle = !st.warp_into_vehicle;
        }
        ItemAction::SpawnVehicle(hash) => {
            feed::request_cheat(Cheat::SpawnVehicle { hash, warp_in: st.warp_into_vehicle });
            st.set_status(format!("正在生成 {}", item.label), true);
        }
        ItemAction::RepairVehicle => {
            feed::request_cheat(Cheat::RepairVehicle);
            st.set_status("载具已维修", true);
        }
        ItemAction::FlipVehicle => {
            feed::request_cheat(Cheat::FlipVehicle);
            st.set_status("载具已翻正", true);
        }
        ItemAction::VehicleGodMode => {
            let next = !feed::vehicle_god_mode();
            feed::request_cheat(Cheat::VehicleGodMode(next));
            st.set_status(if next { "载具无敌：开" } else { "载具无敌：关" }, true);
        }
        ItemAction::NoVehicleTracker => {
            let next = !feed::no_vehicle_tracker();
            feed::request_cheat(Cheat::NoVehicleTracker(next));
            st.set_status(if next { "无 GPS 追踪：开" } else { "无 GPS 追踪：关" }, true);
        }
        ItemAction::VehicleBoost => {
            feed::request_cheat(Cheat::VehicleBoost);
            st.set_status("已点火火箭加速", true);
        }
        ItemAction::VehicleSuperBrake => {
            feed::request_cheat(Cheat::VehicleSuperBrake);
            st.set_status("已应用超级刹车", true);
        }
        ItemAction::VehicleJump => {
            feed::request_cheat(Cheat::VehicleJump);
            st.set_status("载具已跳跃", true);
        }
        ItemAction::WarpIntoLastVehicle => {
            feed::request_cheat(Cheat::WarpIntoLastVehicle);
            st.set_status("已进入上次生成的载具", true);
        }
        ItemAction::DeleteVehicle => {
            feed::request_cheat(Cheat::DeleteVehicle);
            st.set_status("载具已删除", true);
        }

        // Weapons
        ItemAction::InfiniteAmmo => {
            let next = !feed::infinite_ammo();
            feed::request_cheat(Cheat::InfiniteAmmo(next));
            st.set_status(if next { "无限弹药：开" } else { "无限弹药：关" }, true);
        }
        ItemAction::AutoEquipToggle => {
            st.auto_equip_weapon = !st.auto_equip_weapon;
        }
        ItemAction::GiveWeapon(hash) => {
            feed::request_cheat(Cheat::GiveWeapon { hash, equip: st.auto_equip_weapon });
            st.set_status(format!("已发放 {}", item.label), true);
        }

        // World
        ItemAction::LockWeatherToggle => {
            st.lock_weather = !st.lock_weather;
        }
        ItemAction::ClearWeatherOverride => {
            feed::request_cheat(Cheat::ClearWeatherOverride);
            st.set_status("已恢复动态天气", true);
        }
        ItemAction::NextWeather => {
            feed::request_cheat(Cheat::NextWeather);
            st.set_status("已切换到下一个天气", true);
        }
        ItemAction::SetWeather(index) => {
            feed::request_cheat(Cheat::SetWeather { index, lock: st.lock_weather });
            let suffix = if st.lock_weather { "（已锁定）" } else { "" };
            st.set_status(format!("天气：{}{suffix}", item.label), true);
        }
        ItemAction::SnowMode => {
            let next = cycle_index(usize::from(feed::snow_mode()), 4, step) as u8;
            feed::request_cheat(Cheat::SetSnow(next));
            st.set_status(format!("雪：{}", SNOW_LABELS[usize::from(next)]), true);
        }
        ItemAction::HourStep => {
            if delta != 0 {
                st.hour_cursor = cycle_index(usize::from(st.hour_cursor), 24, delta) as u8;
            }
            feed::request_cheat(Cheat::SetHour(st.hour_cursor));
            st.set_status(format!("时间已设为 {:02}:00", st.hour_cursor), true);
        }
        ItemAction::FreezeTime => {
            let next = !feed::freeze_time();
            feed::request_cheat(Cheat::FreezeTime(next));
            st.set_status(if next { "时钟已冻结" } else { "时钟已恢复" }, true);
        }
        ItemAction::TimeScaleStep => {
            let idx = cycle_index(current_time_scale_idx(), TIME_SCALE_STEPS.len(), step);
            let (val, label) = TIME_SCALE_STEPS[idx];
            feed::request_cheat(Cheat::SetTimeScale(val.to_bits()));
            st.set_status(format!("游戏速度：{label}"), true);
        }
        ItemAction::GravityStep => {
            let idx = cycle_index(current_gravity_idx(), GRAVITY_STEPS.len(), step);
            let (gz, label) = GRAVITY_STEPS[idx];
            feed::request_cheat(Cheat::SetGravity(gz.to_bits()));
            st.set_status(format!("重力：{label}"), true);
        }
        ItemAction::CityBlackout => {
            let next = !feed::city_blackout();
            feed::request_cheat(Cheat::CityBlackout(next));
            st.set_status(if next { "城市停电：开" } else { "城市停电：关" }, true);
        }
        ItemAction::LightningFlash => {
            feed::request_cheat(Cheat::ForceLightning(false));
            st.set_status("已触发闪电", true);
        }
        ItemAction::LightningBolt => {
            feed::request_cheat(Cheat::ForceLightning(true));
            st.set_status("已触发落雷", true);
        }

        // NPCs
        ItemAction::SpawnPed(hash) => {
            feed::request_cheat(Cheat::SpawnPed { hash });
            st.set_status(format!("正在生成 NPC {}", item.label), true);
        }
        ItemAction::DeleteLastPed => {
            feed::request_cheat(Cheat::DeleteLastPed);
            st.set_status("已删除上次生成的 NPC", true);
        }

        // Wardrobe
        ItemAction::EquipOutfit(hash) => {
            if delta < 0 {
                feed::request_cheat(Cheat::RemoveClothing { hash, is_outfit: true });
                st.set_status(format!("已移除 {}", item.label), true);
            } else {
                feed::request_cheat(Cheat::EquipClothing { hash, is_outfit: true });
                st.set_status(format!("已穿上 {}", item.label), true);
            }
        }
        ItemAction::EquipClothing(hash) => {
            if delta < 0 {
                feed::request_cheat(Cheat::RemoveClothing { hash, is_outfit: false });
                st.set_status(format!("已移除 {}", item.label), true);
            } else {
                feed::request_cheat(Cheat::EquipClothing { hash, is_outfit: false });
                st.set_status(format!("已穿上 {}", item.label), true);
            }
        }
        ItemAction::RefreshCatalogs => {
            feed::request_cheat(Cheat::RefreshCatalogs);
            st.set_status("正在刷新实时目录…", true);
        }

        // Visuals & Camera
        ItemAction::FreeCam => {
            let next = !feed::freecam_enabled();
            feed::request_cheat(Cheat::FreeCam(next));
            st.set_status(if next { "自由视角：开" } else { "自由视角：关" }, true);
        }
        ItemAction::FovStep => {
            let idx = cycle_index(current_fov_idx(), FOV_STEPS.len(), step);
            let (fov, label) = FOV_STEPS[idx];
            feed::set_camera_fov_override(fov);
            st.set_status(format!("相机 FOV：{label}"), true);
        }
        ItemAction::VisualModeStep => {
            let idx = cycle_index(current_visual_mode_idx(), VISUAL_MODE_STEPS.len(), step);
            let (hash, label) = VISUAL_MODE_STEPS[idx];
            feed::request_cheat(Cheat::SetVisualMode { hash });
            st.set_status(format!("视觉滤镜：{label}"), true);
        }
        ItemAction::Vignette => {
            let next = !crate::live::VIGNETTE.get();
            crate::live::VIGNETTE.set(next);
            super::save("vignette", if next { "1" } else { "0" });
            feed::notify_postfx(next, crate::live::DOF.get());
            st.set_status(if next { "暗角：开" } else { "暗角：关" }, true);
        }
        ItemAction::DepthOfField => {
            let next = !crate::live::DOF.get();
            crate::live::DOF.set(next);
            super::save("dof", if next { "1" } else { "0" });
            feed::notify_postfx(crate::live::VIGNETTE.get(), next);
            st.set_status(if next { "景深：开" } else { "景深：关" }, true);
        }
        ItemAction::Wireframe => {
            let next = !crate::live::WIREFRAME.get();
            crate::live::WIREFRAME.set(next);
            st.set_status(if next { "线框模式：开" } else { "线框模式：关" }, true);
        }

        // Quick Settings
        ItemAction::HwRayTracing => {
            #[cfg(windows)]
            {
                let next = !crate::hwrt::live_enabled();
                crate::live::HW_RT.set(next);
                crate::hwrt::apply_live();
                st.set_status(if next { "硬件光线追踪：开" } else { "硬件光线追踪：已暂停" }, true);
            }
        }
        ItemAction::FpsCapStep => {
            let idx = cycle_index(current_fps_step_idx(), FPS_STEPS.len(), step);
            let (opt_ms, label) = FPS_STEPS[idx];
            match opt_ms {
                None => {
                    crate::live::FRAME_INTERVAL_SET.set(false);
                    crate::frame::interval_changed();
                }
                Some(ms) => {
                    crate::live::FRAME_INTERVAL_SET.set(true);
                    crate::live::FRAME_INTERVAL_MS.set(ms);
                    crate::frame::interval_changed();
                }
            }
            st.set_status(format!("帧率上限：{label}"), true);
        }
        ItemAction::ShowF3Hud => {
            let next = !super::hud_shown();
            super::set_hud(next);
            st.set_status(if next { "F3 HUD：开" } else { "F3 HUD：关" }, true);
        }
        ItemAction::ShowSpeedo => {
            let next = !super::speedo_enabled();
            super::set_speedo(next);
            st.set_status(if next { "载具速度表：开" } else { "载具速度表：关" }, true);
        }
        ItemAction::SpeedoUnitStep => {
            let next = !super::speedo_metric();
            super::set_speedo_metric(next);
            st.set_status(if next { "速度单位：KM/H" } else { "速度单位：MPH" }, true);
        }

        // Global reset
        ItemAction::ResetAllCheats => {
            reset_all_cheats();
            st.set_status("已重置全部启用项", true);
        }
    }
}

fn reset_all_cheats() {
    if feed::god_mode() {
        feed::request_cheat(Cheat::GodMode(false));
    }
    if feed::fortified_health() {
        feed::request_cheat(Cheat::FortifiedHealth(false));
    }
    if feed::invisible() {
        feed::request_cheat(Cheat::Invisible(false));
    }
    if feed::super_jump() > 0 {
        feed::request_cheat(Cheat::SuperJump(0));
    }
    if feed::never_wanted() {
        feed::request_cheat(Cheat::NeverWanted(false));
    }
    if feed::six_star_unlock() {
        feed::request_cheat(Cheat::UnlockSixStar(false));
    }
    if feed::infinite_ammo() {
        feed::request_cheat(Cheat::InfiniteAmmo(false));
    }
    if feed::infinite_stamina() {
        feed::request_cheat(Cheat::InfiniteStamina(false));
    }
    if feed::vehicle_god_mode() {
        feed::request_cheat(Cheat::VehicleGodMode(false));
    }
    if feed::no_vehicle_tracker() {
        feed::request_cheat(Cheat::NoVehicleTracker(false));
    }
    if feed::snow_mode() > 0 {
        feed::request_cheat(Cheat::SetSnow(0));
    }
    if feed::city_blackout() {
        feed::request_cheat(Cheat::CityBlackout(false));
    }
    if feed::freeze_time() {
        feed::request_cheat(Cheat::FreezeTime(false));
    }
    if feed::reveal_map() {
        feed::request_cheat(Cheat::RevealMap(false));
    }
    if (feed::time_scale() - 1.0).abs() > 0.02 {
        feed::request_cheat(Cheat::SetTimeScale(1.0_f32.to_bits()));
    }
    if (feed::gravity() - (-9.8)).abs() > 0.05 {
        feed::request_cheat(Cheat::SetGravity((-9.8_f32).to_bits()));
    }
    if feed::visual_mode_hash() != 0 {
        feed::request_cheat(Cheat::SetVisualMode { hash: 0 });
    }
    if feed::freecam_enabled() {
        feed::request_cheat(Cheat::FreeCam(false));
    }
    if feed::camera_fov_override() > 0.0 {
        feed::set_camera_fov_override(0.0);
    }
    if crate::live::WIREFRAME.get() {
        crate::live::WIREFRAME.set(false);
    }
}

/// Applies a controller navigation event synchronously.
/// Returns `true` if the Mod Menu is open after processing `nav`.
pub fn push_nav(nav: Nav) -> bool {
    if !is_enabled() {
        set_open(false);
        return false;
    }
    if nav == Nav::Toggle {
        let next = !is_open();
        set_open(next);
        return next;
    }
    if !is_open() {
        return false;
    }
    let still_open = with_state(|st| {
        let items = build_items(st);
        st.clamp_top(items.len());
        match nav {
            Nav::Up => {
                if !items.is_empty() {
                    let top = st.top_mut();
                    top.selected = if top.selected == 0 { items.len() - 1 } else { top.selected - 1 };
                    st.clamp_top(items.len());
                }
                true
            }
            Nav::Down => {
                if !items.is_empty() {
                    let top = st.top_mut();
                    top.selected = (top.selected + 1) % items.len();
                    st.clamp_top(items.len());
                }
                true
            }
            Nav::Left => {
                if let Some(item) = items.get(st.top().selected).cloned() {
                    apply_item(st, &item, -1);
                }
                true
            }
            Nav::Right => {
                if let Some(item) = items.get(st.top().selected).cloned() {
                    apply_item(st, &item, 1);
                }
                true
            }
            Nav::Confirm => {
                if let Some(item) = items.get(st.top().selected).cloned() {
                    apply_item(st, &item, 0);
                }
                true
            }
            Nav::Back => {
                if st.stack.len() > 1 {
                    st.stack.pop();
                    true
                } else {
                    false
                }
            }
            Nav::Toggle => unreachable!(),
        }
    });
    if !still_open {
        set_open(false);
    } else {
        bump_dirty();
    }
    still_open
}

// ============================================================================
// Tactical Slate Renderer (top-left floating GTA Mod Menu)
// ============================================================================

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(
        ((r as u16 * a as u16 + 127) / 255) as u8,
        ((g as u16 * a as u16 + 127) / 255) as u8,
        ((b as u16 * a as u16 + 127) / 255) as u8,
        a,
    )
}

const BG_PANEL: Color32 = rgba(11, 12, 15, 238);
const BG_ROW_ALT: Color32 = rgba(16, 19, 26, 234);
const BG_HEADER: Color32 = rgba(18, 21, 29, 248);
const BG_WELL: Color32 = rgba(9, 10, 13, 248);
const BG_DESC: Color32 = rgba(14, 17, 23, 242);

const BORDER_OUTER: Color32 = Color32::from_rgb(38, 44, 56);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(28, 32, 42);

const TEXT: Color32 = Color32::from_rgb(238, 241, 246);
const SUBTEXT: Color32 = Color32::from_rgb(196, 203, 216);
const DIM: Color32 = Color32::from_rgb(138, 147, 166);
const FAINT: Color32 = Color32::from_rgb(92, 100, 117);

const AMBER: Color32 = Color32::from_rgb(240, 178, 58);
const AMBER_TEXT: Color32 = Color32::from_rgb(247, 195, 92);
const AMBER_ROW: Color32 = rgba(240, 178, 58, 40);
const AMBER_LINE: Color32 = rgba(240, 178, 58, 110);

const EMERALD: Color32 = Color32::from_rgb(75, 194, 123);
const EMERALD_SOFT: Color32 = rgba(75, 194, 123, 34);
const CORAL: Color32 = Color32::from_rgb(217, 76, 87);

/// Draws the top-left controller Mod Menu overlay when open.
pub(crate) fn draw(ctx: &egui::Context, _stats: &ui::Stats) {
    let (title, items, selected, scroll, bind_short, active_count) = with_state(|st| {
        let items = build_items(st);
        st.clamp_top(items.len());
        let top = st.top();
        (
            top.page.title(),
            items,
            top.selected,
            top.scroll,
            format_bind_short(bind_mask()),
            active_cheat_count(),
        )
    });
    let status_line = STATUS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|(msg, ok, at)| (at.elapsed().as_secs_f32() < 4.0).then(|| (msg.clone(), *ok)));

    let total = items.len();
    let visible_end = (scroll + MAX_VISIBLE_ROWS).min(total);
    let visible = &items[scroll.min(total)..visible_end];
    let has_overflow = total > MAX_VISIBLE_ROWS;
    let desc_text = items.get(selected).map(|i| i.desc.as_str()).unwrap_or("");

    let width = 314.0;
    let header_h = 56.0;
    let subbar_h = 25.0;
    let row_h = 28.0;
    let list_h = (visible.len().max(1) as f32) * row_h;
    let scroll_bar_h = if has_overflow { 16.0 } else { 0.0 };
    let status_h = if status_line.is_some() { 22.0 } else { 0.0 };
    let desc_h = 40.0;
    let footer_h = 24.0;
    let total_h = header_h + subbar_h + list_h + scroll_bar_h + status_h + desc_h + footer_h;

    egui::Area::new(egui::Id::new("victory_controller_mod_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(24.0, 24.0))
        .interactable(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(width, total_h), egui::Sense::hover());
            let p = ui.painter();

            // Outer drop shadow & Tactical Slate obsidian body.
            let shadow_rect = rect.translate(vec2(0.0, 6.0)).expand(2.0);
            p.rect_filled(shadow_rect, CornerRadius::same(4), rgba(0, 0, 0, 120));
            p.rect_filled(rect, CornerRadius::same(2), BG_PANEL);

            // 1. Header Banner
            let header_rect = Rect::from_min_size(rect.min, vec2(width, header_h));
            p.rect_filled(header_rect, CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, BG_HEADER);

            // Subtle architectural diagonal lines in header right corner.
            for i in 0..4 {
                let offset = i as f32 * 12.0;
                p.line_segment(
                    [
                        pos2(header_rect.right() - 62.0 + offset, header_rect.top()),
                        pos2(header_rect.right() - 28.0 + offset, header_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, rgba(240, 178, 58, 16)),
                );
            }

            // Crisp 2.5px Vice Amber top accent bar.
            p.rect_filled(
                Rect::from_min_size(header_rect.min, vec2(width, 2.5)),
                CornerRadius::ZERO,
                AMBER,
            );

            // Title + subtitle inside header.
            p.text(
                pos2(header_rect.left() + 14.0, header_rect.top() + 21.0),
                Align2::LEFT_CENTER,
                "REVICTORY",
                FontId::proportional(17.5),
                TEXT,
            );
            p.text(
                pos2(header_rect.left() + 14.0, header_rect.top() + 41.0),
                Align2::LEFT_CENTER,
                "控制器修改菜单",
                FontId::proportional(9.5),
                AMBER_TEXT,
            );

            // Right-side active cheats badge in header.
            if active_count > 0 {
                let pill_text = format!("{active_count} 项开启");
                let pill_rect = Rect::from_min_size(
                    pos2(header_rect.right() - 78.0, header_rect.center().y - 10.0),
                    vec2(66.0, 20.0),
                );
                p.rect_filled(pill_rect, CornerRadius::same(2), EMERALD_SOFT);
                p.rect_stroke(pill_rect, CornerRadius::same(2), Stroke::new(1.0_f32, rgba(75, 194, 123, 120)), StrokeKind::Inside);
                p.text(pill_rect.center(), Align2::CENTER_CENTER, pill_text, FontId::proportional(9.5), EMERALD);
            } else {
                let pill_rect = Rect::from_min_size(
                    pos2(header_rect.right() - 64.0, header_rect.center().y - 9.5),
                    vec2(52.0, 19.0),
                );
                p.rect_filled(pill_rect, CornerRadius::same(2), rgba(240, 178, 58, 22));
                p.rect_stroke(pill_rect, CornerRadius::same(2), Stroke::new(1.0_f32, rgba(240, 178, 58, 80)), StrokeKind::Inside);
                p.text(pill_rect.center(), Align2::CENTER_CENTER, "手柄", FontId::proportional(9.5), AMBER_TEXT);
            }

            // 2. Sub-header breadcrumb + counter bar (`MAIN MENU` / `3 / 9`).
            let sub_rect = Rect::from_min_size(pos2(rect.left(), header_rect.bottom()), vec2(width, subbar_h));
            p.rect_filled(sub_rect, CornerRadius::ZERO, BG_WELL);
            p.line_segment([sub_rect.left_top(), sub_rect.right_top()], Stroke::new(1.0_f32, BORDER_OUTER));
            p.line_segment([sub_rect.left_bottom(), sub_rect.right_bottom()], Stroke::new(1.0_f32, BORDER_OUTER));

            p.text(
                pos2(sub_rect.left() + 12.0, sub_rect.center().y),
                Align2::LEFT_CENTER,
                &title,
                FontId::proportional(10.5),
                AMBER_TEXT,
            );
            let counter = if total == 0 {
                "0 / 0".to_owned()
            } else {
                format!("{} / {}", selected + 1, total)
            };
            p.text(
                pos2(sub_rect.right() - 12.0, sub_rect.center().y),
                Align2::RIGHT_CENTER,
                counter,
                FontId::monospace(10.5),
                DIM,
            );

            // 3. Item rows
            let mut y = sub_rect.bottom();
            for (offset, item) in visible.iter().enumerate() {
                let idx = scroll + offset;
                let is_sel = idx == selected;
                let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(width, row_h));

                let fill = if is_sel {
                    AMBER_ROW
                } else if offset % 2 == 1 {
                    BG_ROW_ALT
                } else {
                    BG_PANEL
                };
                p.rect_filled(row_rect, CornerRadius::ZERO, fill);

                if is_sel {
                    // Crisp Vice Amber active left bar + top/bottom hairlines.
                    p.rect_filled(
                        Rect::from_min_size(row_rect.min, vec2(3.0, row_h)),
                        CornerRadius::ZERO,
                        AMBER,
                    );
                    p.line_segment([row_rect.left_top(), row_rect.right_top()], Stroke::new(1.0_f32, AMBER_LINE));
                    p.line_segment([row_rect.left_bottom(), row_rect.right_bottom()], Stroke::new(1.0_f32, AMBER_LINE));
                } else if offset > 0 {
                    p.line_segment(
                        [pos2(row_rect.left() + 10.0, row_rect.top()), pos2(row_rect.right() - 10.0, row_rect.top())],
                        Stroke::new(0.5_f32, BORDER_SUBTLE),
                    );
                }

                // Left label (truncate gracefully if very long).
                let label_color = if is_sel { TEXT } else { SUBTEXT };
                let label_text = truncate_label(&item.label, 28);
                p.text(
                    pos2(row_rect.left() + 12.0, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    label_text,
                    FontId::proportional(if is_sel { 12.5 } else { 12.0 }),
                    label_color,
                );

                // Right-side indicator per item kind.
                let rx = row_rect.right() - 12.0;
                let cy = row_rect.center().y;
                match &item.kind {
                    ItemKind::Submenu { badge, .. } => {
                        p.text(
                            pos2(rx, cy),
                            Align2::RIGHT_CENTER,
                            "›",
                            FontId::proportional(15.0),
                            if is_sel { AMBER_TEXT } else { DIM },
                        );
                        if let Some(b) = badge {
                            p.text(
                                pos2(rx - 14.0, cy),
                                Align2::RIGHT_CENTER,
                                truncate_label(b, 12),
                                FontId::monospace(10.0),
                                if is_sel { SUBTEXT } else { FAINT },
                            );
                        }
                    }
                    ItemKind::Toggle { on } => {
                        let pill_w = 42.0;
                        let pill_h = 17.0;
                        let pill = Rect::from_min_size(pos2(rx - pill_w, cy - pill_h * 0.5), vec2(pill_w, pill_h));
                        if *on {
                            p.rect_filled(pill, CornerRadius::same(2), EMERALD_SOFT);
                            p.rect_stroke(pill, CornerRadius::same(2), Stroke::new(1.0_f32, rgba(75, 194, 123, 130)), StrokeKind::Inside);
                            p.circle_filled(pos2(pill.left() + 8.5, cy), 3.0, EMERALD);
                            p.text(pos2(pill.right() - 6.0, cy), Align2::RIGHT_CENTER, "开", FontId::proportional(9.5), EMERALD);
                        } else {
                            p.rect_filled(pill, CornerRadius::same(2), BG_WELL);
                            p.rect_stroke(pill, CornerRadius::same(2), Stroke::new(1.0_f32, BORDER_OUTER), StrokeKind::Inside);
                            p.circle_filled(pos2(pill.left() + 8.5, cy), 2.8, FAINT);
                            p.text(pos2(pill.right() - 5.5, cy), Align2::RIGHT_CENTER, "关", FontId::proportional(9.5), FAINT);
                        }
                    }
                    ItemKind::Stepper { value } => {
                        let text = format!("◀  {}  ▶", truncate_label(value, 16));
                        p.text(
                            pos2(rx, cy),
                            Align2::RIGHT_CENTER,
                            text,
                            FontId::proportional(11.0),
                            if is_sel { AMBER_TEXT } else { DIM },
                        );
                    }
                    ItemKind::Info { value } => {
                        if !value.is_empty() {
                            p.text(
                                pos2(rx, cy),
                                Align2::RIGHT_CENTER,
                                value,
                                FontId::monospace(10.0),
                                if is_sel { EMERALD } else { DIM },
                            );
                        }
                    }
                    ItemKind::Action => {
                        if is_sel {
                            p.text(
                                pos2(rx, cy),
                                Align2::RIGHT_CENTER,
                                "A",
                                FontId::monospace(10.0),
                                AMBER_TEXT,
                            );
                        }
                    }
                }

                y += row_h;
            }

            // 4. Optional scroll overflow indicator bar (matches GTA NativeUI / Director Mode).
            if has_overflow {
                let sb_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(width, scroll_bar_h));
                p.rect_filled(sb_rect, CornerRadius::ZERO, BG_WELL);
                p.line_segment([sb_rect.left_top(), sb_rect.right_top()], Stroke::new(1.0_f32, BORDER_SUBTLE));
                let can_up = scroll > 0;
                let can_down = scroll + MAX_VISIBLE_ROWS < total;
                p.text(
                    pos2(sb_rect.center().x - 8.0, sb_rect.center().y),
                    Align2::CENTER_CENTER,
                    "▲",
                    FontId::proportional(9.0),
                    if can_up { AMBER_TEXT } else { FAINT },
                );
                p.text(
                    pos2(sb_rect.center().x + 8.0, sb_rect.center().y),
                    Align2::CENTER_CENTER,
                    "▼",
                    FontId::proportional(9.0),
                    if can_down { AMBER_TEXT } else { FAINT },
                );
                y += scroll_bar_h;
            }

            // 5. Optional transient feedback toast line.
            if let Some((msg, ok)) = &status_line {
                let st_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(width, status_h));
                p.rect_filled(st_rect, CornerRadius::ZERO, BG_WELL);
                p.line_segment([st_rect.left_top(), st_rect.right_top()], Stroke::new(1.0_f32, BORDER_SUBTLE));
                let color = if *ok { EMERALD } else { CORAL };
                p.text(
                    pos2(st_rect.left() + 12.0, st_rect.center().y),
                    Align2::LEFT_CENTER,
                    format!("• {}", truncate_label(msg, 42)),
                    FontId::proportional(10.5),
                    color,
                );
                y += status_h;
            }

            // 6. Footer description box.
            let desc_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(width, desc_h));
            p.rect_filled(desc_rect, CornerRadius::ZERO, BG_DESC);
            p.line_segment([desc_rect.left_top(), desc_rect.right_top()], Stroke::new(1.0_f32, BORDER_OUTER));
            let galley = p.layout(desc_text.to_owned(), FontId::proportional(10.5), SUBTEXT, width - 24.0);
            p.galley(pos2(desc_rect.left() + 12.0, desc_rect.top() + 7.0), galley, SUBTEXT);
            y += desc_h;

            // 7. Compact controller legend strip.
            let foot_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(width, footer_h));
            p.rect_filled(foot_rect, CornerRadius { nw: 0, ne: 0, sw: 2, se: 2 }, BG_WELL);
            p.line_segment([foot_rect.left_top(), foot_rect.right_top()], Stroke::new(1.0_f32, BORDER_SUBTLE));
            let legend = format!("A 选择  ·  B 返回  ·  ▲▼◀▶ 导航  ·  {bind_short} 关闭");
            p.text(
                Pos2::new(foot_rect.center().x, foot_rect.center().y),
                Align2::CENTER_CENTER,
                legend,
                FontId::proportional(9.5),
                DIM,
            );

            // Outer crisp architectural hairline border.
            p.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0_f32, BORDER_OUTER), StrokeKind::Inside);
        });
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let taken: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{taken}…")
    } else {
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_format_and_parse_roundtrip() {
        assert_eq!(format_bind(btn::DEFAULT_TOGGLE), "LB + 十字键右");
        assert_eq!(format_bind(btn::LB | btn::RB), "LB + RB");
        assert_eq!(format_bind(btn::VIEW), "View");
        assert_eq!(format_bind(0), "未绑定");
        assert_eq!(parse_bind("0x0600"), Some(btn::DEFAULT_TOGGLE));
        assert_eq!(parse_bind("1536"), Some(btn::DEFAULT_TOGGLE));
        assert_eq!(parse_bind("0"), None);
        assert_eq!(parse_bind("bogus"), None);
    }

    #[test]
    fn bind_capture_supports_single_button_and_two_button_combo() {
        let prev = bind_mask();

        // Single button: must wait for release first if already held.
        start_bind_capture();
        assert!(is_capturing_bind());
        assert!(!feed_bind_capture(btn::A)); // still waiting for clear
        assert!(!feed_bind_capture(0)); // cleared
        assert!(!feed_bind_capture(btn::VIEW)); // pressed View
        assert_eq!(bind_capture_preview(), btn::VIEW);
        assert!(feed_bind_capture(0)); // released -> committed!
        assert!(!is_capturing_bind());
        assert_eq!(bind_mask(), btn::VIEW);

        // Two-button combo: hold LB, press RB, release RB, release LB -> commits LB | RB.
        start_bind_capture();
        assert!(!feed_bind_capture(0));
        assert!(!feed_bind_capture(btn::LB));
        assert!(!feed_bind_capture(btn::LB | btn::RB));
        // A 3rd button is ignored to keep combos to 2 buttons.
        assert!(!feed_bind_capture(btn::LB | btn::RB | btn::X));
        assert_eq!(bind_capture_preview(), btn::LB | btn::RB);
        assert!(!feed_bind_capture(btn::LB)); // still holding LB
        assert!(feed_bind_capture(0)); // all released -> committed!
        assert_eq!(bind_mask(), btn::LB | btn::RB);

        // Restore previous mask.
        BIND_MASK.store(prev, Ordering::Relaxed);
    }

    #[test]
    fn navigation_stack_and_scrolling_work() {
        ENABLED.store(true, Ordering::Relaxed);
        set_open(true);
        with_state(|st| *st = ModMenuState::default());

        assert!(is_open());
        // Up from 0 wraps to last item on Root.
        assert!(push_nav(Nav::Up));
        let root_len = with_state(|st| build_items(st).len());
        assert_eq!(with_state(|st| st.top().selected), root_len - 1);

        // Down wraps back to 0 ("玩家").
        assert!(push_nav(Nav::Down));
        assert_eq!(with_state(|st| st.top().selected), 0);

        // Confirm enters Player submenu.
        assert!(push_nav(Nav::Confirm));
        assert_eq!(with_state(|st| st.top().page.clone()), Page::Player);
        assert_eq!(with_state(|st| st.stack.len()), 2);

        // Back pops to Root.
        assert!(push_nav(Nav::Back));
        assert_eq!(with_state(|st| st.top().page.clone()), Page::Root);
        assert!(is_open());

        // Back at Root closes the menu.
        assert!(!push_nav(Nav::Back));
        assert!(!is_open());
    }

    #[test]
    fn draw_smoke_renders_root_and_submenus() {
        ENABLED.store(true, Ordering::Relaxed);
        set_open(true);
        with_state(|st| *st = ModMenuState::default());

        let ctx = egui::Context::default();
        let stats = ui::Stats::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
            ..Default::default()
        };
        let out = ctx.run(raw.clone(), |ctx| draw(ctx, &stats));
        assert!(!out.shapes.is_empty(), "root mod menu must emit shapes");

        // Enter Player submenu (which overflows 11 rows) and verify scroll bar + render.
        push_nav(Nav::Confirm);
        for _ in 0..12 {
            push_nav(Nav::Down);
        }
        let out2 = ctx.run(raw, |ctx| draw(ctx, &stats));
        assert!(!out2.shapes.is_empty(), "player submenu must emit shapes");

        set_open(false);
    }
}


