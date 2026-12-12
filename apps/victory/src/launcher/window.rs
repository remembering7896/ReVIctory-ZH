//! The launcher's window, drawn by us (GDI+ for artwork, sharp matte Tactical
//! Slate panels, dropdown popups, and vector shapes; GDI for ClearType text).
//!
//! Designed in the **Tactical Slate** aesthetic matching the in-game F1 & F3
//! overlays: matte obsidian surfaces, architectural `1px` hairlines, sharp
//! `2px` geometry, and disciplined Amber accents — full-bleed
//! waterfront artwork with the embedded ReVIctory emblem on Play, a 4-column
//! hairline telemetry strip + command bar, structured single-column AAA
//! Settings with inline descriptions, and a dedicated Save Profiles manager.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use anyhow::Result;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, ReleaseCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::Shell::{SHCreateMemStream, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::agility::{self, PromptChoice};
use super::choices::{
    CAPS, Choices, HDR_PEAKS, INPLACE_MODES, OUTPUT_RESOLUTIONS, PROFILES, PROMPT_STYLES, THREAD_PROFILES, extra,
    logical_cpus, thread_counts, threads_for,
};
use super::overrides::{self, OverrideSpec};
use super::pagefile::{self, PagefileHealth, PagefileInfo};
use super::profile_dialog;
use super::shader_pack::{self, InstallStats as ShaderPackStats, ReleaseInfo as ShaderPackRelease};
use super::{
    BUSY, CANCELLED, CANCELLED_CODE, CacheHealth, Job, Progress, TITLE, cancel, detected_gpus, fmt_num, home, keep,
    kept, load_save_profiles, probe_cache, selected_gpu, start, wide,
};
use victory_hle::profiles::{self, ProfileInfo};
use victory_shader::emit::host::{AdapterInfo, GpuVendor};

/// A job is over: its exit code, and what it was.
pub(super) const DONE: u32 = WM_APP + 1;
/// Startup check for Windows 10 D3D12 Agility SDK requirement.
const AGILITY_CHECK: u32 = WM_APP + 2;
/// Background D3D12 Agility SDK download & extraction finished.
const AGILITY_DONE: u32 = WM_APP + 3;
static AGILITY_RESULT: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);
/// Background cache-clearing operation finished.
const CACHE_CLEAR_DONE: u32 = WM_APP + 4;
static CACHE_CLEAR_RESULT: Mutex<Option<CacheClearReport>> = Mutex::new(None);
/// Background GitHub release update check finished.
const UPDATE_DONE: u32 = WM_APP + 5;
static UPDATE_CHECKING: AtomicBool = AtomicBool::new(false);
static UPDATE_RESULT: Mutex<Option<Result<(String, String), String>>> = Mutex::new(None);
/// Startup check for first-launch optimized shader pack offer / update check.
const SHADER_PACK_CHECK: u32 = WM_APP + 6;
/// Background optimized shader pack download & extraction finished.
const SHADER_PACK_DONE: u32 = WM_APP + 7;
static SHADER_PACK_RESULT: Mutex<Option<Result<ShaderPackStats, String>>> = Mutex::new(None);
/// Background GitHub release check found a newer optimized shader pack.
const SHADER_PACK_UPDATE: u32 = WM_APP + 8;
static SHADER_PACK_CHECKING: AtomicBool = AtomicBool::new(false);
static SHADER_PACK_UPDATE_RESULT: Mutex<Option<ShaderPackRelease>> = Mutex::new(None);

const RELEASES_PREFIX: &str = "https://github.com/ReTerryDavis/ReVIctory/releases/";
const RELEASES_FALLBACK: &str = "https://github.com/ReTerryDavis/ReVIctory/releases/latest";
const MAX_RELEASE_BODY_BYTES: usize = 256 * 1024;

struct CacheClearReport {
    freed_bytes: u64,
    failed: Vec<&'static str>,
    config_error: Option<String>,
}
const MOUSE_LEAVE: u32 = 0x2a3;
const EM_SETSEL: u32 = 0x00B1;
const EXE: i32 = 100;
const OVERRIDE_VAL_EDIT: i32 = 101;
const OVERRIDE_SEARCH_EDIT: i32 = 102;
static SYNCING_EDIT: AtomicBool = AtomicBool::new(false);

// Launch Overrides table & searchable Add Override modal geometry (96-DPI logical px).
const OV_TABLE_X: i32 = 260;
const OV_TABLE_Y: i32 = 108;
const OV_TABLE_W: i32 = 856;
const OV_HEADER_H: i32 = 30;
const OV_ROW_H: i32 = 46;
const OV_VISIBLE_ROWS: usize = 8;
const OV_TABLE_H: i32 = OV_HEADER_H + OV_ROW_H * OV_VISIBLE_ROWS as i32 + 4;
const OV_COL_VAR_X: i32 = OV_TABLE_X + 14;
const OV_COL_VAL_X: i32 = OV_TABLE_X + 272;
const OV_COL_VAL_W: i32 = 172;
const OV_COL_DESC_X: i32 = OV_TABLE_X + 460;
const OV_COL_DEL_X: i32 = OV_TABLE_X + OV_TABLE_W - 40;

const MODAL_X: i32 = 236;
const MODAL_Y: i32 = 96;
const MODAL_W: i32 = 680;
const MODAL_H: i32 = 456;
const MODAL_CLOSE_RECT: [i32; 4] = [MODAL_X + MODAL_W - 40, MODAL_Y + 8, 30, 26];
const MODAL_SEARCH_BOX: [i32; 4] = [MODAL_X + 14, MODAL_Y + 50, 460, 34];
const MODAL_CAT_BOX: [i32; 4] = [MODAL_X + 482, MODAL_Y + 50, 184, 34];
const MODAL_LIST_Y: i32 = MODAL_Y + 96;
const MODAL_ROW_H: i32 = 45;
const MODAL_VISIBLE_ROWS: usize = 7;

// Optimized Shader Pack modal geometry (96-DPI logical px).
const SP_MODAL_W: i32 = 540;
const SP_MODAL_H: i32 = 264;
const SP_MODAL_X: i32 = (WIDTH - SP_MODAL_W) / 2;
const SP_MODAL_Y: i32 = 176;
const SP_CLOSE_RECT: [i32; 4] = [SP_MODAL_X + SP_MODAL_W - 40, SP_MODAL_Y + 8, 30, 26];
const SP_CONFIRM_RECT: [i32; 4] = [SP_MODAL_X + SP_MODAL_W - 208, SP_MODAL_Y + SP_MODAL_H - 52, 188, 36];
const SP_CANCEL_RECT: [i32; 4] = [SP_MODAL_X + SP_MODAL_W - 332, SP_MODAL_Y + SP_MODAL_H - 52, 114, 36];

const WIDTH: i32 = 1152;
const HEIGHT: i32 = 648;
const TOP_H: i32 = 46;
const DOCK_Y: i32 = 572;
const DOCK_H: i32 = HEIGHT - DOCK_Y;

// Embedded waterfront background and ReVIctory emblem.
const BACKGROUND_BYTES: &[u8] = include_bytes!("../../assets/background.jpg");
const LOGO_BYTES: &[u8] = include_bytes!("../../assets/logo.png");

// Tactical Slate palette (matched to the in-game F1 & F3 overlays).
// 0xRRGGBB for GDI text; 0xAARRGGBB for GDI+ fills & hairlines.
const NIGHT_RGB: u32 = 0x0b0c0f;
const STAGE_RGB: u32 = 0x0e1014;
const FIELD_RGB: u32 = 0x101319;
const INK: u32 = 0xeef1f6;
const SUBTEXT: u32 = 0xaeb7c6;
const DIM: u32 = 0x7c8696;
const FAINT: u32 = 0x5c6475;
const INK_DARK: u32 = 0x0b0c0f;

// Disciplined Vice Amber accent & semantic status colors.
const ACCENT: u32 = 0xf0b23a;
const ACCENT_HOT: u32 = 0xf7c35c;
const GOOD: u32 = 0x4bc27b;
const AMBER: u32 = 0xf0b23a;
const CLOSE_HOT: u32 = 0xb8323c;
const DANGER_FG: u32 = 0xe05b66;
const AMD_RED: u32 = 0xe35461;
const NVIDIA_GREEN: u32 = 0x5cc96e;
const INTEL_BLUE: u32 = 0x5ca8f0;

const TOP_BAR_ARGB: u32 = 0xff0b0c0f;
const DOCK_BAR_ARGB: u32 = 0xff0b0c0f;
const STAGE_BG_ARGB: u32 = 0xff0e1014;
const SIDEBAR_BG_ARGB: u32 = 0xff0b0c0f;
const PANEL_BG_ARGB: u32 = 0xff13161d;
const PANEL_HOVER_ARGB: u32 = 0xff191d27;
const INPUT_BG_ARGB: u32 = 0xff101319;
const DROPDOWN_BG_ARGB: u32 = 0xf8101319;
const HAIRLINE_ARGB: u32 = 0xff22252d;
const HAIRLINE_SOFT_ARGB: u32 = 0xff1b1e26;
const BORDER_CRISP_ARGB: u32 = 0xff2e3442;
const BORDER_HOT_ARGB: u32 = 0xff4c5569;

// Profiles list geometry inside Tab::Profiles.
const PROF_LIST_X: i32 = 76;
const PROF_LIST_Y: i32 = 128;
const PROF_LIST_W: i32 = 1000;
const PROF_ROW_H: i32 = 56;
const PROF_ROW_GAP: i32 = 6;
const PROF_VISIBLE_ROWS: usize = 5;

// Dropdown popup layout constants.
const DROP_ITEM_H: i32 = 30;
const DROP_MAX_VISIBLE: usize = 8;
const DROP_PAD: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Play,
    Settings,
    Profiles,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Play, Tab::Settings, Tab::Profiles];

    fn prev(self) -> Tab {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    fn next(self) -> Tab {
        let i = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SettingsSub {
    Display,
    Upscaling,
    Game,
    Engine,
    Overrides,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Global,
    /// Bottom launch dock shared by Settings and Profiles (Play uses its own bottom command bar).
    Dock,
    Tab(Tab),
    Settings(SettingsSub),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    // Top bar & window controls
    TabPlay,
    TabSettings,
    TabProfiles,
    GpuSelect,
    Minimize,
    Close,
    // Play (Hero Hub) telemetry strip & command bar
    HomeProfileManage,
    HomeProfile,
    HomeDisplayCard,
    HomeHealthCard,
    HomeStatusArea,
    HomePlay,
    // Shared Settings/Profiles bottom command bar
    DockStatusArea,
    DockPlay,
    // Settings left sub-navigation (5 clean number-free tabs)
    SubDisplay,
    SubUpscaling,
    SubGame,
    SubEngine,
    SubOverrides,
    // Settings -> Display & Output
    Resolution,
    Ultrawide,
    Cap,
    Borderless,
    Console,
    Hdr,
    HdrPeak,
    // Settings -> Upscaling & Quality
    Fsr,
    FsrVersion,
    Framegen,
    FramegenVersion,
    RayTracing,
    PcQuality,
    PerformanceMode,
    // Settings -> Gameplay & Startup
    Browse,
    SkipIntro,
    Prompts,
    Kbm,
    PhoneYoutube,
    Prepare,
    Log,
    LogStats,
    ToolsLogs,
    CheckUpdates,
    // Settings -> Engine & Cache
    PresetFast,
    Safe,
    Defaults,
    AdvancedToggle,
    Fast,
    Stream,
    Soft,
    GpuOpt,
    Threads,
    Inplace,
    ToolsPagefile,
    Shaders,
    WarmAll,
    ShaderPack,
    ClearCaches,
    // Settings -> Launch Overrides
    OverrideAdd,
    OverrideClearAll,
    /// Category dropdown inside the `+ Add Override` modal picker.
    OverrideCategory,
    // Profiles tab
    ProfileNew,
    ProfileDuplicate,
    ProfileRename,
    ProfileFolder,
    ProfileDelete,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Tab,
    SubTab,
    GpuPill,
    WinBtn,
    HomeCard,
    HomeCardLink,
    /// Compact inline dropdown button (no row label; used in Play telemetry strip).
    CompactDropdown,
    /// Settings row with label (+ optional inline description) on the left and a flat dropdown on the right.
    Dropdown,
    /// Settings row with label (+ optional inline description) on the left and an `OFF | ON` toggle on the right.
    Switch,
    Button,
    BottomLink,
}

struct Widget {
    what: What,
    scope: Scope,
    kind: Kind,
    label: &'static str,
    help: &'static str,
    at: [i32; 4],
}

const fn disp_row(what: What, kind: Kind, label: &'static str, y: i32, help: &'static str) -> Widget {
    Widget { what, scope: Scope::Settings(SettingsSub::Display), kind, label, help, at: [260, y, 856, 46] }
}

const fn upsc_row(what: What, kind: Kind, label: &'static str, y: i32, help: &'static str) -> Widget {
    Widget { what, scope: Scope::Settings(SettingsSub::Upscaling), kind, label, help, at: [260, y, 856, 48] }
}

const fn game_row(what: What, kind: Kind, label: &'static str, y: i32, help: &'static str) -> Widget {
    Widget { what, scope: Scope::Settings(SettingsSub::Game), kind, label, help, at: [260, y, 856, 46] }
}

const fn eng_row(what: What, kind: Kind, label: &'static str, y: i32, help: &'static str) -> Widget {
    Widget { what, scope: Scope::Settings(SettingsSub::Engine), kind, label, help, at: [260, y, 856, 54] }
}

const fn eng_flag(what: What, label: &'static str, x: i32, y: i32, help: &'static str) -> Widget {
    Widget { what, scope: Scope::Settings(SettingsSub::Engine), kind: Kind::Switch, label, help, at: [x, y, 404, 36] }
}

const fn button(what: What, scope: Scope, label: &'static str, at: [i32; 4], help: &'static str) -> Widget {
    Widget { what, scope, kind: Kind::Button, label, help, at }
}

const WIDGETS: [Widget; 65] = [
    // --- Global top bar (46px high, sharp hairline-separated cells) ---
    Widget { what: What::TabPlay, scope: Scope::Global, kind: Kind::Tab, label: "开始游戏", help: "启动主页：快速切换配置档、查看画面摘要和启动控制。", at: [192, 0, 114, 46] },
    Widget { what: What::TabSettings, scope: Scope::Global, kind: Kind::Tab, label: "设置", help: "显示、升采样、游戏与启动、引擎缓存和自定义启动覆盖项。", at: [306, 0, 124, 46] },
    Widget { what: What::TabProfiles, scope: Scope::Global, kind: Kind::Tab, label: "配置档", help: "管理相互隔离的存档配置档，用于不同周目或测试。", at: [430, 0, 124, 46] },
    Widget { what: What::GpuSelect, scope: Scope::Global, kind: Kind::GpuPill, label: "显卡", help: "检测到的显卡（NVIDIA 模式会自动设置；多显卡电脑点击切换）。NVIDIA 支持仍在开发中，可能有 BUG。", at: [794, 0, 270, 46] },
    Widget { what: What::Minimize, scope: Scope::Global, kind: Kind::WinBtn, label: "\u{2014}", help: "最小化启动器。", at: [1064, 0, 44, 46] },
    Widget { what: What::Close, scope: Scope::Global, kind: Kind::WinBtn, label: "\u{2715}", help: "保存设置并关闭启动器。", at: [1108, 0, 44, 46] },
    // --- Play tab (Full-width hairline telemetry strip + bottom command bar) ---
    Widget { what: What::HomeProfileManage, scope: Scope::Tab(Tab::Play), kind: Kind::HomeCardLink, label: "存档配置档", help: "点击打开存档配置档管理器。", at: [0, 478, 336, 36] },
    Widget { what: What::HomeProfile, scope: Scope::Tab(Tab::Play), kind: Kind::CompactDropdown, label: "存档配置档", help: "直接在开始页切换当前存档配置档（游戏内也可按 Y 打开账号选择器切换）。", at: [22, 518, 292, 34] },
    Widget { what: What::HomeDisplayCard, scope: Scope::Tab(Tab::Play), kind: Kind::HomeCard, label: "显示与升采样", help: "点击配置分辨率、超宽屏、升采样、帧生成与帧率上限。", at: [336, 478, 346, 94] },
    Widget { what: What::HomeHealthCard, scope: Scope::Tab(Tab::Play), kind: Kind::HomeCard, label: "着色器与管线缓存", help: "点击查看着色器缓存、游戏可执行文件或页面文件设置。", at: [682, 478, 280, 94] },
    Widget { what: What::HomeStatusArea, scope: Scope::Tab(Tab::Play), kind: Kind::BottomLink, label: "系统状态", help: "点击查看游戏与缓存，或修复待处理的设置警告。", at: [24, 578, 850, 64] },
    button(What::HomePlay, Scope::Tab(Tab::Play), "开始游戏", [896, 587, 228, 46], "预热完成后启动游戏；显示“先预热”时，点击会先翻译着色器并预热全部已知管线。"),
    // --- Shared bottom command bar (Settings & Profiles) ---
    Widget { what: What::DockStatusArea, scope: Scope::Dock, kind: Kind::BottomLink, label: "系统状态", help: "点击打开游戏与缓存，或定位游戏可执行文件。", at: [24, 578, 850, 64] },
    button(What::DockPlay, Scope::Dock, "开始游戏", [896, 587, 228, 46], "预热完成后启动游戏；显示“先预热”时，点击会先翻译着色器并预热全部已知管线。"),
    // --- Settings left navigation rail (5 clean single-column categories, no numbers) ---
    Widget { what: What::SubDisplay, scope: Scope::Tab(Tab::Settings), kind: Kind::SubTab, label: "显示与输出", help: "输出分辨率、Hor+ 超宽屏补丁、帧率上限、全屏、控制台目标与 HDR10。", at: [0, 86, 226, 40] },
    Widget { what: What::SubUpscaling, scope: Scope::Tab(Tab::Settings), kind: Kind::SubTab, label: "升采样与画质", help: "NVIDIA DLSS / AMD FSR 档位、升采样引擎、帧生成、光线追踪、PC 高画质与性能模式。", at: [0, 126, 226, 40] },
    Widget { what: What::SubGame, scope: Scope::Tab(Tab::Settings), kind: Kind::SubTab, label: "游戏与启动", help: "游戏可执行文件、跳过片头、按钮提示、手机网页应用、自动预热、日志与更新。", at: [0, 166, 226, 40] },
    Widget { what: What::SubEngine, scope: Scope::Tab(Tab::Settings), kind: Kind::SubTab, label: "引擎与缓存", help: "渲染器预设、工作线程、就地内存、页面文件健康与着色器/管线缓存。", at: [0, 206, 226, 40] },
    Widget { what: What::SubOverrides, scope: Scope::Tab(Tab::Settings), kind: Kind::SubTab, label: "启动覆盖项", help: "搜索、添加、编辑和删除自定义 VICTORY_* 环境变量覆盖项。", at: [0, 246, 226, 40] },
    // --- Settings -> Display & Output (Single-column AAA video-menu rows) ---
    disp_row(What::Resolution, Kind::Dropdown, "输出分辨率", 102, "游戏输出分辨率（默认 4K、原生显示器、16:9、16:10、21:9 或 32:9）。非 16:9 模式会自动启用 Hor+ 超宽屏补丁。"),
    disp_row(What::Ultrawide, Kind::Switch, "超宽屏 Hor+ 补丁", 150, "移除主机的 16:9 比例锁定，让相机在 16:10、21:9 和 32:9 显示器上以真正的 Hor+ 透视渲染，画面不拉伸。"),
    disp_row(What::Cap, Kind::Dropdown, "帧率上限", 198, "游戏自身的帧率上限，与游戏内 F1 菜单实时同步。"),
    disp_row(What::Borderless, Kind::Switch, "无边框全屏", 246, "铺满显示器，不显示窗口边框。"),
    disp_row(What::Console, Kind::Dropdown, "主机型号", 294, "游戏认为自己运行在哪台主机上（决定内部渲染分辨率和内存配置）。"),
    disp_row(What::Hdr, Kind::Switch, "HDR10 输出", 342, "当 Windows 为显示器开启 HDR 时，游戏按显示器的亮度以 HDR10 渲染（VICTORY_HDR10=auto）。Windows HDR 关闭时游戏仍是 SDR，与以前一样。启动前请先开启 Windows HDR（Win+Alt+B）；游戏中关闭 HDR 会把画面色调映射回 SDR。F1 覆盖层的亮度：F1 > 游戏设置 > HDR 输出。"),
    disp_row(What::HdrPeak, Kind::Dropdown, "HDR 峰值亮度", 390, "游戏做色调映射的亮度上限（VICTORY_HDR_MAX_NITS）。\"显示器自报\"使用 Windows 从显示器读到的值；数值不准时请手动选择，例如 True Black 400 模式却报 1000 尼特的 OLED。"),

    // --- Settings -> Upscaling & Quality (Single-column AAA rows) ---
    upsc_row(What::Fsr, Kind::Dropdown, "升采样档位", 102, "用 PC 升采样替代游戏自带的升采样（NVIDIA DLSS 或 AMD FSR）。档位越低，GPU 负载越小。"),
    upsc_row(What::FsrVersion, Kind::Dropdown, "升采样引擎", 152, "NVIDIA DLSS（RTX 显卡经 Streamline）、支持时的 AMD FSR 4，或 AMD FSR 3.1。FSR 版本也可在游戏内（F1）切换。"),
    upsc_row(What::Framegen, Kind::Switch, "帧生成", 202, "在真实帧之间生成插值帧（NVIDIA DLSS FG + Reflex，或 AMD FSR FG）。需要先启用 PC 升采样。"),
    upsc_row(What::FramegenVersion, Kind::Dropdown, "生成方式", 252, "NVIDIA DLSS 帧生成（RTX 40+ 为 2x，RTX 50+ 配 Reflex 可 3x–6x 多帧），或 AMD FSR 4 / FSR 3.1。"),
    upsc_row(What::RayTracing, Kind::Switch, "光线追踪光照", 302, "游戏自带的追踪式间接光：室内光照更好，约慢三分之一。"),
    upsc_row(What::PcQuality, Kind::Switch, "PC 高画质预设", 352, "应用调校过的 PC 高画质等级（阴影、体积雾、水、贴花），小物体剔除 1.35，LOD 缩放 0.85，以提高原生帧率。"),
    upsc_row(What::PerformanceMode, Kind::Switch, "性能模式", 402, "调整过的画质设置，在几乎不损失画质的前提下提高帧率（启动时自动套用低画质预设；单项设置仍可在 F1 菜单中调整）。"),
    // --- Settings -> Gameplay & Startup (Unified single-column rows) ---
    button(What::Browse, Scope::Settings(SettingsSub::Game), "浏览", [998, 130, 118, 32], "定位 game_scarlett_master.exe。把 victory.exe 放在游戏文件夹内时会自动检测。"),
    game_row(What::Kbm, Kind::Switch, "键盘与鼠标控制", 174, "启用完整 PC 键鼠支持：GTA V PC 键位（F2 或 ` 锁定鼠标视角）、无加速 Raw Input、1:1 鼠标镜头、W/S 键盘驾驶，以及载具自由镜头（自动保持）。"),
    game_row(What::Prompts, Kind::Dropdown, "按钮提示", 220, "根据当前输入设备在游戏中实时切换 Xbox、PlayStation 或键盘提示，也可锁定一种样式（VICTORY_PROMPTS）。"),
    game_row(What::SkipIntro, Kind::Switch, "跳过开场片头", 266, "只跳过游戏的 4K 启动片头。游戏内过场、电视、电话和菜单背景仍正常播放。"),
    game_row(What::PhoneYoutube, Kind::Switch, "手机网页应用", 312, "在游戏内 3D 手机主屏添加 YouTube 和 DuckDuckGo 网页应用（通过 Edge WebView2；VICTORY_PHONE_YOUTUBE=1）。默认关闭。"),
    game_row(What::Prepare, Kind::Switch, "启动前自动预热", 358, "每次启动前自动翻译着色器并预热全部已知管线；已是最新时很快。"),
    button(What::ToolsLogs, Scope::Settings(SettingsSub::Game), "打开文件夹", [894, 413, 114, 28], "打开保存运行日志和启动器输出的文件夹。"),
    game_row(What::Log, Kind::Switch, "写入运行日志", 404, "在 %LOCALAPPDATA%\\revictory\\logs 保存每次运行的日志。"),
    game_row(What::LogStats, Kind::Switch, "额外诊断日志", 450, "启用 VICTORY_STATS_LOG=1 和 VICTORY_MEM_BREAKDOWN=1：记录每秒帧节奏（p50/p95/p99/1% low）、超过 50ms 的卡顿尖峰、GPU 计时、队列停顿、显存和内存明细。"),
    button(What::CheckUpdates, Scope::Settings(SettingsSub::Game), "检查更新", [944, 516, 156, 30], "向 GitHub 查询最新版本；如果有比当前构建更新的版本，会打开其页面。"),
    // --- Settings -> Engine & Cache (Single-column engine rows + unified bottom Cache strip) ---
    button(What::PresetFast, Scope::Settings(SettingsSub::Engine), "快速（推荐）", [728, 117, 104, 28], "启用推荐的快速渲染器、更大的流式加载上限、软件页表和 GPU 优化。"),
    button(What::Safe, Scope::Settings(SettingsSub::Engine), "安全模式", [836, 117, 94, 28], "关闭较新的优化：出问题时第一个该试的预设。"),
    button(What::Defaults, Scope::Settings(SettingsSub::Engine), "恢复默认", [934, 117, 84, 28], "恢复针对检测到的显卡推荐的设置，同时保留游戏路径和存档配置档。"),
    button(What::AdvancedToggle, Scope::Settings(SettingsSub::Engine), "单独开关", [1022, 117, 94, 28], "显示或隐藏单独的渲染器开关（快速渲染器、流式加载上限、软件页表、额外 GPU 优化）。"),
    eng_flag(What::Fast, "快速渲染器", 274, 167, "实测能省时间的渲染器设置。推荐。"),
    eng_flag(What::Stream, "更大的流式加载上限", 696, 167, "把游戏的流式加载上限提高到主机之上。推荐。"),
    eng_flag(What::Soft, "软件页表", 274, 205, "通过我们自己的页表流式加载：开车时不再卡死。推荐。"),
    eng_flag(What::GpuOpt, "额外 GPU 优化", 696, 205, "启用完整 GPU 优化：端口 5 CBV、ReBAR 映射窗口、安全 fast-math + 原生 FP16、精准重编译、关闭光追时的无光追 GI 预设，以及屏障合并。"),
    eng_row(What::Threads, Kind::Dropdown, "工作线程", 160, "命令列表翻译（精简）与宿主拷贝刷新（宽）线程数。自动按 CPU 核心数缩放。"),
    eng_row(What::Inplace, Kind::Dropdown, "内存就地映射", 216, "把游戏内存直接暴露给 GPU（ID3D12Device13），不再做影子拷贝。预先锁定最多 4 GiB 内存；无需重建着色器。"),
    button(What::ToolsPagefile, Scope::Settings(SettingsSub::Engine), "页面文件设置", [976, 285, 140, 28], "检查 Windows 页面文件（建议 32 GB 以上，避免流式加载卡顿和 OOM 崩溃），并帮助自动或手动配置。"),
    button(What::Shaders, Scope::Settings(SettingsSub::Engine), "翻译着色器", [276, 498, 164, 32], "提前翻译游戏着色器。更新或更换渲染器后运行一次。"),
    button(What::WarmAll, Scope::Settings(SettingsSub::Engine), "预热全部管线", [448, 498, 134, 32], "编译所有已知管线。第一次较久；中断后会从上次位置继续。"),
    button(What::ShaderPack, Scope::Settings(SettingsSub::Engine), "着色器包", [590, 498, 148, 32], "下载优化后的 DXIL 着色器包（约 77 MB）到 victory.exe 旁的 shader-replace\\ 目录，以提高 GPU 性能。"),
    button(What::ClearCaches, Scope::Settings(SettingsSub::Engine), "清除缓存", [960, 498, 140, 32], "删除已翻译着色器、已编译管线和缓存图片。存档、设置和配置档保留；下次启动会重新生成。"),
    // --- Settings -> Launch Overrides ---
    button(What::OverrideClearAll, Scope::Settings(SettingsSub::Overrides), "清除全部", [866, 58, 102, 28], "从列表中删除所有自定义启动覆盖项。"),
    button(What::OverrideAdd, Scope::Settings(SettingsSub::Overrides), "＋ 添加覆盖项", [976, 58, 140, 28], "搜索已知 VICTORY_* 开关或添加自定义启动覆盖项。"),
    // --- Profiles tab ---
    button(What::ProfileNew, Scope::Tab(Tab::Profiles), "＋ 新建配置档", [936, 68, 140, 34], "创建新的独立存档配置档（空档用于新游戏，或从当前配置档复制）。"),
    button(What::ProfileDuplicate, Scope::Tab(Tab::Profiles), "复制配置档", [564, 493, 116, 36], "把当前配置档的存档复制到新配置档，方便安全测试或分支。"),
    button(What::ProfileRename, Scope::Tab(Tab::Profiles), "重命名", [688, 493, 110, 36], "重命名选中的自定义配置档，不会丢失存档。默认配置档受保护。"),
    button(What::ProfileFolder, Scope::Tab(Tab::Profiles), "打开文件夹", [806, 493, 134, 36], "在资源管理器中打开当前配置档的文件夹。"),
    button(What::ProfileDelete, Scope::Tab(Tab::Profiles), "删除", [948, 493, 112, 36], "永久删除选中的自定义存档配置档。默认配置档受保护。"),
];

/// Decoded GDI+ bitmaps kept for the process's life.
struct Assets {
    background: usize,
    logo: usize,
    logo_w: u32,
    logo_h: u32,
}

static ASSETS: OnceLock<Assets> = OnceLock::new();

fn decode_bitmap(bytes: &[u8]) -> (usize, u32, u32) {
    // SAFETY: `SHCreateMemStream` copies `bytes` into an in-memory COM IStream;
    // GDI+ decodes the image and takes its own ref if needed, then we release ours.
    unsafe {
        let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
        if stream.is_null() {
            return (0, 0, 0);
        }
        let mut bmp: *mut GpBitmap = null_mut();
        let ok = GdipCreateBitmapFromStream(stream, &mut bmp) == Ok && !bmp.is_null();
        let vtbl = *(stream as *const *const *const c_void);
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        release(stream);
        if !ok {
            return (0, 0, 0);
        }
        let (mut w, mut h) = (0u32, 0u32);
        GdipGetImageWidth(bmp.cast(), &mut w);
        GdipGetImageHeight(bmp.cast(), &mut h);
        (bmp as usize, w, h)
    }
}

fn assets() -> &'static Assets {
    ASSETS.get_or_init(|| {
        let (background, _, _) = decode_bitmap(BACKGROUND_BYTES);
        let (logo, logo_w, logo_h) = decode_bitmap(LOGO_BYTES);
        Assets { background, logo, logo_w, logo_h }
    })
}

#[derive(Clone, Debug)]
struct OpenDropdown {
    what: What,
    popup_rect: [i32; 4],
    items: Vec<String>,
    selected: usize,
    hot_item: Option<usize>,
    scroll: usize,
}

impl OpenDropdown {
    fn visible_count(&self) -> usize {
        self.items.len().min(DROP_MAX_VISIBLE)
    }

    fn max_scroll(&self) -> usize {
        self.items.len().saturating_sub(self.visible_count())
    }

    fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        let [px, py, pw, ph] = self.popup_rect;
        if !(px..px + pw).contains(&x) || !(py..py + ph).contains(&y) {
            return None;
        }
        let rel_y = y - (py + DROP_PAD);
        if rel_y < 0 {
            return None;
        }
        let idx = self.scroll + (rel_y / DROP_ITEM_H) as usize;
        (idx < self.items.len() && idx < self.scroll + self.visible_count()).then_some(idx)
    }

    fn contains(&self, x: i32, y: i32) -> bool {
        let [px, py, pw, ph] = self.popup_rect;
        (px..px + pw).contains(&x) && (py..py + ph).contains(&y)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum OverrideHit {
    Row(usize),
    Value(usize),
    Preset(usize, usize),
    Remove(usize),
}

#[derive(Clone, Debug, Default)]
struct OverrideModal {
    query: String,
    category: usize,
    scroll: usize,
    hot_row: Option<usize>,
    hot_close: bool,
    hot_cat: bool,
}

enum ModalRow {
    Custom(String),
    Catalog(&'static OverrideSpec),
}

impl OverrideModal {
    fn rows(&self) -> Vec<ModalRow> {
        let mut out = Vec::new();
        if let Some(custom) = overrides::custom_candidate(&self.query) {
            out.push(ModalRow::Custom(custom));
        }
        for spec in overrides::filter_catalog(&self.query, self.category) {
            out.push(ModalRow::Catalog(spec));
        }
        out
    }

    fn max_scroll(&self, total: usize) -> usize {
        total.saturating_sub(MODAL_VISIBLE_ROWS)
    }

    fn contains(x: i32, y: i32) -> bool {
        (MODAL_X..MODAL_X + MODAL_W).contains(&x) && (MODAL_Y..MODAL_Y + MODAL_H).contains(&y)
    }

    fn row_at(&self, x: i32, y: i32, total: usize) -> Option<usize> {
        if !(MODAL_X + 2..MODAL_X + MODAL_W - 2).contains(&x) {
            return None;
        }
        let rel_y = y - MODAL_LIST_Y;
        if rel_y < 0 || rel_y >= MODAL_ROW_H * MODAL_VISIBLE_ROWS as i32 {
            return None;
        }
        let idx = self.scroll + (rel_y / MODAL_ROW_H) as usize;
        (idx < total && idx < self.scroll + MODAL_VISIBLE_ROWS).then_some(idx)
    }
}

#[derive(Clone, Debug, Default)]
struct ShaderPackModal {
    /// Number of valid `.dxil` files already installed (0 = first-time install).
    installed_count: usize,
    /// Display tag of the currently installed shader pack (e.g. `"v1"`), if installed.
    installed_tag: Option<String>,
    /// Newer release found on GitHub Releases when prompting an automatic update.
    available_update: Option<ShaderPackRelease>,
    /// `true` when triggered automatically on first launch (persists
    /// `shader_pack_prompted = true` on dismiss or confirm).
    first_launch: bool,
    hot_close: bool,
    hot_confirm: bool,
    hot_cancel: bool,
}

impl ShaderPackModal {
    fn contains(x: i32, y: i32) -> bool {
        (SP_MODAL_X..SP_MODAL_X + SP_MODAL_W).contains(&x) && (SP_MODAL_Y..SP_MODAL_Y + SP_MODAL_H).contains(&y)
    }
}

struct State {
    choices: Choices,
    tab: Tab,
    settings_sub: SettingsSub,
    advanced_engine: bool,
    hot: Option<usize>,
    hot_profile_row: Option<usize>,
    profile_scroll: usize,
    override_entries: Vec<(String, String)>,
    override_scroll: usize,
    override_editing: Option<usize>,
    override_hot: Option<OverrideHit>,
    override_modal: Option<OverrideModal>,
    shader_pack_modal: Option<ShaderPackModal>,
    open_dropdown: Option<OpenDropdown>,
    /// Last focused/hovered setting on the active settings sub-tab (drives the contextual help panel).
    selected: Option<usize>,
    status: String,
    cache: CacheHealth,
    progress: Option<Progress>,
    gpu: Option<AdapterInfo>,
    gpus: Vec<AdapterInfo>,
    pagefile: PagefileInfo,
    title_data_dir: Option<PathBuf>,
    profiles: Vec<ProfileInfo>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static DPI: AtomicU32 = AtomicU32::new(96);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f)
}

fn px(v: i32) -> i32 {
    v * DPI.load(Ordering::Relaxed) as i32 / 96
}

fn colour(rgb: u32) -> COLORREF {
    (rgb & 0xff) << 16 | rgb & 0xff00 | rgb >> 16
}

fn is_advanced_flag(what: What) -> bool {
    matches!(what, What::Fast | What::Stream | What::Soft | What::GpuOpt)
}

fn widget_visible(w: &Widget, s: &State) -> bool {
    if w.what == What::GpuSelect && s.gpu.is_none() {
        return false;
    }
    if is_advanced_flag(w.what) && !s.advanced_engine {
        return false;
    }
    match w.scope {
        Scope::Global => true,
        Scope::Dock => s.tab != Tab::Play,
        Scope::Tab(t) => s.tab == t,
        Scope::Settings(sub) => s.tab == Tab::Settings && s.settings_sub == sub,
    }
}

/// Live logical rect for `w`, accounting for dynamic vertical expansion on Engine & Cache
/// when `Individual renderer flags` is open.
fn widget_rect(w: &Widget, s: &State) -> [i32; 4] {
    if s.advanced_engine {
        match w.what {
            What::Threads => return [260, 254, 856, 48],
            What::Inplace => return [260, 304, 856, 48],
            What::ToolsPagefile => return [976, 364, 140, 28],
            _ => {}
        }
    }
    w.at
}

fn first_inspectable(sub: SettingsSub) -> Option<usize> {
    WIDGETS.iter().position(|w| {
        w.scope == Scope::Settings(sub) && matches!(w.kind, Kind::Dropdown | Kind::Switch | Kind::Button)
    })
}

fn upscaler_render_size(profile_idx: usize, (w, h): (u32, u32)) -> Option<(u32, u32)> {
    let scale: f32 = match profile_idx {
        1 => 2.0 / 3.0,
        2 => 1.0 / 1.7,
        3 => 0.5,
        4 => 1.0 / 3.0,
        5 => 1.0,
        _ => return None,
    };
    Some(((w as f32 * scale) as u32, (h as f32 * scale) as u32))
}

fn aspect_label(w: u32, h: u32) -> &'static str {
    let ratio = w as f64 / h.max(1) as f64;
    if (ratio - 16.0 / 9.0).abs() < 0.03 {
        "16:9 标准"
    } else if (ratio - 16.0 / 10.0).abs() < 0.03 {
        "16:10 宽屏"
    } else if (ratio - 21.0 / 9.0).abs() < 0.12 {
        "21:9 超宽屏"
    } else if (ratio - 32.0 / 9.0).abs() < 0.15 {
        "32:9 超级超宽"
    } else if ratio > 16.0 / 9.0 {
        "超宽屏"
    } else {
        "自定义"
    }
}

/// The texts a dropdown offers, and which index is active.
fn values(what: What, c: &Choices) -> (Vec<String>, usize) {
    values_for(what, c, &[])
}

fn values_for(what: What, c: &Choices, save_profiles: &[ProfileInfo]) -> (Vec<String>, usize) {
    let fixed = |names: &[&str], at: usize| (names.iter().map(|n| (*n).to_owned()).collect(), at);
    match what {
        What::Fsr => {
            let out = c.effective_output();
            if out == (3840, 2160) {
                fixed(&PROFILES.map(|(_, name)| name), c.fsr)
            } else {
                let names = PROFILES
                    .iter()
                    .enumerate()
                    .map(|(i, (_, fallback))| match (i, upscaler_render_size(i, out)) {
                        (1, Some((rw, rh))) => format!("质量（{rw}\u{00d7}{rh}）"),
                        (2, Some((rw, rh))) => format!("均衡（{rw}\u{00d7}{rh}）"),
                        (3, Some((rw, rh))) => format!("性能（{rw}\u{00d7}{rh}）"),
                        (4, Some((rw, rh))) => format!("超高性能（{rw}\u{00d7}{rh}）"),
                        (5, Some((rw, rh))) => format!("原生（{rw}\u{00d7}{rh}）"),
                        _ => (*fallback).to_owned(),
                    })
                    .collect();
                (names, c.fsr.min(PROFILES.len() - 1))
            }
        }
        What::FsrVersion => {
            if c.nvidia {
                fixed(&["FSR 4", "FSR 3.1", "NVIDIA DLSS"], if c.dlss { 2 } else { usize::from(!c.fsr4) })
            } else {
                fixed(&["FSR 4", "FSR 3.1"], usize::from(!c.fsr4))
            }
        }
        What::FramegenVersion => {
            if c.nvidia {
                fixed(
                    &["FSR 4", "FSR 3.1", "DLSS FG (2x)", "DLSS FG (3x)", "DLSS FG (4x)", "DLSS FG (5x)", "DLSS FG (6x)"],
                    match c.dlss_fg {
                        2 => 2,
                        3 => 3,
                        4 => 4,
                        5 => 5,
                        6 => 6,
                        _ => usize::from(c.framegen_3),
                    },
                )
            } else {
                fixed(&["FSR 4", "FSR 3.1"], usize::from(c.framegen_3))
            }
        }
        What::Resolution => {
            let mut names: Vec<String> = OUTPUT_RESOLUTIONS
                .iter()
                .map(|(k, label)| {
                    if let Some(held) = c.series_s_output_label(k) {
                        // (Series S mode: what a start gets in place of this entry.)
                        held
                    } else if *k == "native"
                        && let Some((mw, mh)) = victory_loader::resolution::primary_monitor_size()
                    {
                        format!("原生（{mw}\u{00d7}{mh}）")
                    } else {
                        (*label).to_owned()
                    }
                })
                .collect();
            let cur = c.output.trim();
            let at = if cur.is_empty() || cur.eq_ignore_ascii_case("3840x2160") {
                0
            } else if cur.eq_ignore_ascii_case("auto") {
                1
            } else if let Some(pos) = OUTPUT_RESOLUTIONS
                .iter()
                .position(|(k, _)| !k.is_empty() && k.eq_ignore_ascii_case(cur))
            {
                pos
            } else {
                names.push(format!("{cur}（自定义）"));
                names.len() - 1
            };
            (names, at)
        }
        What::Console => fixed(&["Xbox Series X", "Xbox Series S"], usize::from(c.series_s)),
        What::HdrPeak => {
            let names = HDR_PEAKS
                .iter()
                .enumerate()
                .map(|(i, (_, label))| match (i, display_hdr()) {
                    (0, Some((_, lum))) => format!("{label} ({:.0} nits)", lum[1]),
                    _ => (*label).to_owned(),
                })
                .collect();
            (names, c.hdr_peak.min(HDR_PEAKS.len() - 1))
        }
        What::Inplace => fixed(&INPLACE_MODES, usize::from(c.inplace.min(2))),
        What::Threads => {
            let cpus = logical_cpus();
            let names: Vec<String> = THREAD_PROFILES
                .iter()
                .enumerate()
                .map(|(i, (_, label))| {
                    let (thin, wide) = threads_for(i, cpus);
                    format!("{label}（精简 {thin} \u{00b7} 宽 {wide}）")
                })
                .collect();
            (names, c.threads.min(THREAD_PROFILES.len() - 1))
        }
        What::Prompts => {
            let names: Vec<String> = PROMPT_STYLES.iter().map(|(_, label)| (*label).to_owned()).collect();
            (names, c.prompts.min(PROMPT_STYLES.len() - 1))
        }
        What::HomeProfile => {
            if save_profiles.is_empty() {
                return (vec!["默认（Player）".to_owned()], 0);
            }
            let names: Vec<String> = save_profiles
                .iter()
                .map(|p| {
                    if p.is_default {
                        format!("默认（{}）", p.gamertag)
                    } else {
                        p.name.clone()
                    }
                })
                .collect();
            let active = profiles::display_name(&c.save_profile);
            let at = save_profiles
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(&active))
                .unwrap_or(0);
            (names, at)
        }
        What::Cap => {
            let near = |v: &str| {
                matches!((v.parse::<f64>(), c.cap.parse::<f64>()), (Result::Ok(a), Result::Ok(b)) if (a - b).abs() < 0.05)
            };
            match CAPS.iter().position(|(v, _)| near(v)) {
                Some(at) => fixed(&CAPS.map(|(_, name)| name), at),
                None => {
                    let mut all: Vec<String> = CAPS.iter().map(|(_, n)| (*n).to_owned()).collect();
                    let ms = c.cap.parse::<f64>().unwrap_or(0.0);
                    all.push(format!("{:.0} fps", 1000.0 / ms.max(1.0)));
                    let at = all.len() - 1;
                    (all, at)
                }
            }
        }
        _ => (Vec::new(), 0),
    }
}

#[cfg(test)]
fn choose(what: What, at: usize, c: &mut Choices) {
    choose_for(what, at, c, &[]);
}

fn choose_for(what: What, at: usize, c: &mut Choices, save_profiles: &[ProfileInfo]) {
    match what {
        What::Fsr => c.fsr = at.min(PROFILES.len() - 1),
        What::FsrVersion => match at {
            0 => {
                c.dlss = false;
                c.fsr4 = true;
            }
            1 => {
                c.dlss = false;
                c.fsr4 = false;
            }
            _ if c.nvidia => {
                c.dlss = true;
                c.fsr4 = false;
            }
            _ => {
                c.dlss = false;
                c.fsr4 = false;
            }
        },
        What::FramegenVersion => match at {
            0 => {
                c.dlss_fg = 0;
                c.framegen_3 = false;
            }
            1 => {
                c.dlss_fg = 0;
                c.framegen_3 = true;
            }
            2..=6 if c.nvidia => {
                c.dlss_fg = at as u8;
                c.dlss = true;
                c.fsr4 = false;
            }
            _ => {
                c.dlss_fg = 0;
            }
        },
        What::Resolution => {
            if let Some((key, _)) = OUTPUT_RESOLUTIONS.get(at) {
                c.output = (*key).to_owned();
                let (w, h) = c.effective_output();
                c.ultrawide = victory_loader::resolution::is_non_16_9(w, h);
            }
        }
        What::Console => c.series_s = at == 1,
        What::HdrPeak => c.hdr_peak = at.min(HDR_PEAKS.len() - 1),
        What::Inplace => c.inplace = at.min(2) as u8,
        What::Threads => c.threads = at.min(THREAD_PROFILES.len() - 1),
        What::Prompts => c.prompts = at.min(PROMPT_STYLES.len() - 1),
        What::HomeProfile => {
            if let Some(p) = save_profiles.get(at) {
                c.save_profile = if p.is_default { String::new() } else { p.name.clone() };
            }
        }
        What::Cap => {
            if let Some((v, _)) = CAPS.get(at) {
                c.cap = (*v).to_owned();
            }
        }
        _ => {}
    }
}

fn active_profile<'a>(c: &Choices, save_profiles: &'a [ProfileInfo]) -> Option<&'a ProfileInfo> {
    let want = profiles::display_name(&c.save_profile);
    save_profiles
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(&want))
        .or_else(|| save_profiles.first())
}

fn switch_of(what: What, c: &mut Choices) -> Option<&mut bool> {
    Some(match what {
        What::Framegen => &mut c.framegen,
        What::Ultrawide => &mut c.ultrawide,
        What::Borderless => &mut c.borderless,
        What::Hdr => &mut c.hdr,
        What::RayTracing => &mut c.ray_tracing,
        What::PcQuality => &mut c.pc_quality,
        What::PerformanceMode => &mut c.performance_mode,
        What::Fast => &mut c.fast,
        What::Stream => &mut c.stream,
        What::Soft => &mut c.soft,
        What::Log => &mut c.log,
        What::LogStats => &mut c.log_stats,
        What::GpuOpt => &mut c.gpu_opt,
        What::Prepare => &mut c.prepare,
        What::SkipIntro => &mut c.skip_intro,
        What::Kbm => &mut c.kbm,
        What::PhoneYoutube => &mut c.phone_youtube,
        _ => return None,
    })
}

fn is_play(what: What) -> bool {
    matches!(what, What::HomePlay | What::DockPlay)
}

fn usable(what: What, c: &Choices, cache: CacheHealth, has_progress: bool) -> bool {
    match what {
        What::FsrVersion | What::Framegen => c.fsr != 0,
        What::FramegenVersion => c.fsr != 0 && c.framegen,
        What::HdrPeak => c.hdr,
        What::Threads => c.fast,
        What::GpuSelect => !BUSY.load(Ordering::Acquire),
        What::HomeProfile | What::ProfileNew | What::ProfileDuplicate => !BUSY.load(Ordering::Acquire),
        What::ProfileRename | What::ProfileDelete => {
            !BUSY.load(Ordering::Acquire) && !profiles::is_default_name(&c.save_profile)
        }
        What::HomePlay | What::DockPlay => {
            (!BUSY.load(Ordering::Acquire) && !matches!(cache, CacheHealth::Checking)) || has_progress
        }
        What::Shaders | What::WarmAll | What::ShaderPack => !BUSY.load(Ordering::Acquire),
        What::ClearCaches => !BUSY.load(Ordering::Acquire) && !matches!(cache, CacheHealth::Checking),
        What::CheckUpdates => !UPDATE_CHECKING.load(Ordering::Acquire),
        What::OverrideClearAll => !overrides::parse_extra(&c.extra).is_empty(),
        _ => true,
    }
}

fn warm_jobs_for(cache: CacheHealth) -> Vec<Job> {
    match cache {
        CacheHealth::Cold => vec![Job::Shaders, Job::WarmAll],
        CacheHealth::NeedsWork(c) => {
            let mut jobs = Vec::new();
            if !c.shaders_fresh {
                jobs.push(Job::Shaders);
            }
            if !c.shaders_fresh || c.known_missing > 0 {
                jobs.push(Job::WarmAll);
            }
            jobs
        }
        CacheHealth::Checking | CacheHealth::Warm(_) => Vec::new(),
    }
}

fn cache_summary(health: CacheHealth) -> (String, u32) {
    match health {
        CacheHealth::Checking => ("正在检查缓存…".into(), SUBTEXT),
        CacheHealth::Cold => ("缓存为空 \u{2014} 需要翻译并预热".into(), AMBER),
        CacheHealth::NeedsWork(c) => match (!c.shaders_fresh, c.known_missing > 0) {
            (true, true) => (
                format!("着色器已过期 \u{00b7} {} 条管线待预热", fmt_num(c.known_missing)),
                AMBER,
            ),
            (true, false) => ("当前设置下着色器已过期".into(), AMBER),
            (false, true) => (
                format!("{} / {} 条管线需要预热", fmt_num(c.known_missing), fmt_num(c.known_total)),
                AMBER,
            ),
            (false, false) => ("已是最新".into(), GOOD),
        },
        CacheHealth::Warm(c) => {
            if c.known_total > 0 {
                (format!("预热 \u{00b7} {} 条管线", fmt_num(c.known_total)), GOOD)
            } else {
                (format!("着色器就绪（{}）", fmt_num(c.shaders_count)), GOOD)
            }
        }
    }
}

/// Computes the dropdown popup box anchored neatly to a widget rect.
fn build_dropdown(w: &Widget, s: &State) -> Option<OpenDropdown> {
    let rect = widget_rect(w, s);
    let (items, selected) = values_for(w.what, &s.choices, &s.profiles);
    if items.is_empty() {
        return None;
    }
    let vis = items.len().min(DROP_MAX_VISIBLE);
    let pop_h = vis as i32 * DROP_ITEM_H + DROP_PAD * 2;
    let (anchor_x, anchor_w) = match w.kind {
        Kind::CompactDropdown => (rect[0], rect[2].max(240)),
        Kind::Dropdown => {
            let box_w = if rect[2] >= 600 { 248 } else { 224 };
            (rect[0] + rect[2] - box_w, box_w)
        }
        _ => (rect[0], rect[2]),
    };
    let x = anchor_x.clamp(12, WIDTH - anchor_w - 12);
    // Prefer opening below; if it would overflow the window, open above.
    let below_y = rect[1] + rect[3] + 2;
    let y = if below_y + pop_h <= HEIGHT - 12 {
        below_y
    } else {
        (rect[1] - pop_h - 2).max(TOP_H + 6)
    };
    let scroll = if selected >= vis {
        (selected + 1 - vis).min(items.len().saturating_sub(vis))
    } else {
        0
    };
    Some(OpenDropdown {
        what: w.what,
        popup_rect: [x, y, anchor_w, pop_h],
        items,
        selected,
        hot_item: Some(selected),
        scroll,
    })
}

fn build_modal_cat_dropdown(selected: usize) -> OpenDropdown {
    let items: Vec<String> = overrides::CATEGORIES.iter().map(|c| (*c).to_owned()).collect();
    let vis = items.len().min(DROP_MAX_VISIBLE);
    let pop_h = vis as i32 * DROP_ITEM_H + DROP_PAD * 2;
    OpenDropdown {
        what: What::OverrideCategory,
        popup_rect: [MODAL_CAT_BOX[0], MODAL_CAT_BOX[1] + MODAL_CAT_BOX[3] + 2, MODAL_CAT_BOX[2], pop_h],
        items,
        selected: selected.min(overrides::CATEGORIES.len() - 1),
        hot_item: Some(selected.min(overrides::CATEGORIES.len() - 1)),
        scroll: 0,
    }
}

/// The shapes and text of one painting pass.
struct Canvas {
    graphics: *mut GpGraphics,
    dc: HDC,
}

impl Canvas {
    fn path(&self, at: [i32; 4], radius: i32, f: impl FnOnce(*mut GpPath)) {
        let [x, y, w, h] = at.map(|v| px(v) as f32);
        let r = (px(radius) as f32).min(w / 2.0).min(h / 2.0);
        let mut path = null_mut();
        // SAFETY: a path of ours, closed, used and released.
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut path);
            if r <= 0.5 {
                let rect = RectF { X: x, Y: y, Width: w, Height: h };
                GdipAddPathRectangle(path, rect.X, rect.Y, rect.Width, rect.Height);
            } else {
                let d = r * 2.0;
                GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
                GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
                GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
                GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
                GdipClosePathFigure(path);
            }
            f(path);
            GdipDeletePath(path);
        }
    }

    fn fill_rect_argb(&self, at: [i32; 4], argb: u32) {
        let [x, y, w, h] = at.map(|v| px(v) as f32);
        let mut brush = null_mut();
        // SAFETY: a brush of ours on a live canvas.
        unsafe {
            GdipCreateSolidFill(argb, &mut brush);
            GdipFillRectangle(self.graphics, brush.cast(), x, y, w, h);
            GdipDeleteBrush(brush.cast());
        }
    }

    fn round_argb(&self, at: [i32; 4], radius: i32, argb: u32) {
        self.path(at, radius, |path| {
            let mut brush = null_mut();
            // SAFETY: a brush of ours on a live canvas.
            unsafe {
                GdipCreateSolidFill(argb, &mut brush);
                GdipFillPath(self.graphics, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
        });
    }

    fn stroke_round_argb(&self, at: [i32; 4], radius: i32, width: f32, argb: u32) {
        self.path(at, radius, |path| {
            let mut pen = null_mut();
            // SAFETY: a pen of ours on a live canvas.
            unsafe {
                GdipCreatePen1(argb, width * DPI.load(Ordering::Relaxed) as f32 / 96.0, UnitPixel, &mut pen);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
        });
    }

    fn line_argb(&self, x1: i32, y1: i32, x2: i32, y2: i32, width: f32, argb: u32) {
        let mut pen = null_mut();
        // SAFETY: a pen of ours on a live canvas.
        unsafe {
            GdipCreatePen1(argb, width * DPI.load(Ordering::Relaxed) as f32 / 96.0, UnitPixel, &mut pen);
            GdipDrawLine(self.graphics, pen, px(x1) as f32, px(y1) as f32, px(x2) as f32, px(y2) as f32);
            GdipDeletePen(pen);
        }
    }

    fn gradient_v_argb(&self, at: [i32; 4], top: u32, bottom: u32) {
        let [x, y, w, h] = at.map(|v| px(v) as f32);
        let (from, to) = (PointF { X: x, Y: y - 0.5 }, PointF { X: x, Y: y + h + 0.5 });
        let mut brush = null_mut();
        // SAFETY: a brush of ours on a live canvas.
        unsafe {
            GdipCreateLineBrush(&from, &to, top, bottom, WrapModeTileFlipXY, &mut brush);
            GdipFillRectangle(self.graphics, brush.cast(), x, y, w, h);
            GdipDeleteBrush(brush.cast());
        }
    }

    fn triangle_argb(&self, pts: [(f32, f32); 3], argb: u32) {
        let scale = DPI.load(Ordering::Relaxed) as f32 / 96.0;
        let poly = pts.map(|(x, y)| PointF { X: x * scale, Y: y * scale });
        let mut brush = null_mut();
        // SAFETY: 3-point polygon on a live canvas.
        unsafe {
            GdipCreateSolidFill(argb, &mut brush);
            GdipFillPolygon(self.graphics, brush.cast(), poly.as_ptr(), 3, FillModeAlternate);
            GdipDeleteBrush(brush.cast());
        }
    }

    /// Draws a sharp matte Tactical Slate panel with `1px` architectural hairline border.
    fn slate_panel(&self, at: [i32; 4], fill: u32, border: u32) {
        self.round_argb(at, 2, fill);
        self.stroke_round_argb(at, 2, 1.0, border);
    }

    fn image(&self, bitmap: usize, at: [i32; 4]) {
        if bitmap == 0 {
            return;
        }
        let [x, y, w, h] = at.map(px);
        // SAFETY: valid process-lifetime GpBitmap drawn onto a live GpGraphics.
        unsafe {
            GdipDrawImageRectI(self.graphics, bitmap as *mut GpImage, x, y, w, h);
        }
    }

    fn text(&self, text: &str, at: [i32; 4], size: i32, weight: i32, rgb: u32, format: DRAW_TEXT_FORMAT) {
        let [x, y, w, h] = at.map(px);
        let mut rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let mut line = wide(text);
        line.pop();
        // SAFETY: a font of ours, restored and deleted; `line` has `line.len()` UTF-16 units.
        unsafe {
            let font = CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide("Microsoft YaHei UI").as_ptr());
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, colour(rgb));
            DrawTextW(self.dc, line.as_mut_ptr(), line.len() as i32, &mut rect, format | DT_NOPREFIX);
            SelectObject(self.dc, old);
            DeleteObject(font);
        }
    }
}

const LINE: DRAW_TEXT_FORMAT = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;

fn tab_of(what: What) -> Option<Tab> {
    match what {
        What::TabPlay => Some(Tab::Play),
        What::TabSettings => Some(Tab::Settings),
        What::TabProfiles => Some(Tab::Profiles),
        _ => None,
    }
}

fn sub_of(what: What) -> Option<SettingsSub> {
    match what {
        What::SubDisplay => Some(SettingsSub::Display),
        What::SubUpscaling => Some(SettingsSub::Upscaling),
        What::SubGame => Some(SettingsSub::Game),
        What::SubEngine => Some(SettingsSub::Engine),
        What::SubOverrides => Some(SettingsSub::Overrides),
        _ => None,
    }
}

fn gpu_accent(gpu: Option<&AdapterInfo>) -> (&'static str, u32) {
    match gpu.map(|g| g.vendor) {
        Some(GpuVendor::Nvidia) => ("NVIDIA", NVIDIA_GREEN),
        Some(GpuVendor::Amd) => ("AMD", AMD_RED),
        Some(GpuVendor::Intel) => ("INTEL", INTEL_BLUE),
        _ => ("显卡", SUBTEXT),
    }
}

fn draw_top_bar(c: &Canvas, s: &State) {
    c.fill_rect_argb([0, 0, WIDTH, TOP_H], TOP_BAR_ARGB);
    c.line_argb(0, TOP_H, WIDTH, TOP_H, 1.0, HAIRLINE_ARGB);

    // Top-left 3px amber brand mark + crisp wide-tracked wordmark + version.
    c.fill_rect_argb([18, 15, 3, 16], 0xff00_0000 | ACCENT);
    c.text("REVICTORY", [30, 0, 102, TOP_H], 13, 700, INK, LINE);
    c.text(concat!("v", env!("CARGO_PKG_VERSION")), [130, 1, 52, TOP_H], 10, 600, FAINT, LINE);
    c.line_argb(192, 0, 192, TOP_H, 1.0, HAIRLINE_SOFT_ARGB);

    // Top-right flat hairline-bounded GPU status readout (clickable on multi-GPU PCs).
    if let Some(gpu) = &s.gpu {
        let (vendor_lbl, col) = gpu_accent(Some(gpu));
        let pill_idx = WIDGETS.iter().position(|w| w.what == What::GpuSelect);
        let hot = pill_idx.is_some() && s.hot == pill_idx;
        let multi = s.gpus.len() > 1;
        let cell = [794, 0, 270, TOP_H];
        if hot && multi {
            c.fill_rect_argb(cell, 0xff14171f);
        }
        c.line_argb(cell[0], 0, cell[0], TOP_H, 1.0, HAIRLINE_SOFT_ARGB);
        c.fill_rect_argb([cell[0] + 14, 20, 6, 6], 0xff00_0000 | col);
        let short = gpu.short_name();
        let text = if short.is_empty() {
            vendor_lbl.to_owned()
        } else {
            format!("{vendor_lbl} \u{00b7} {short}")
        };
        let right_pad = if multi { 28 } else { 12 };
        c.text(&text, [cell[0] + 28, 0, cell[2] - 28 - right_pad, TOP_H], 11, 600, if hot && multi { INK } else { SUBTEXT }, LINE);
        if multi {
            c.text("\u{21c4}", [cell[0] + cell[2] - 26, 0, 20, TOP_H], 12, 700, if hot { ACCENT } else { DIM }, LINE | DT_CENTER);
        }
    }

    // Flat architectural top-bar tabs (2px bottom amber underline) & rectangular window controls.
    for (n, w) in WIDGETS.iter().enumerate() {
        if w.scope != Scope::Global {
            continue;
        }
        let hot = s.hot == Some(n);
        match w.kind {
            Kind::Tab => {
                let selected = tab_of(w.what) == Some(s.tab);
                if selected {
                    c.fill_rect_argb(w.at, 0xff14171e);
                    c.fill_rect_argb([w.at[0], w.at[1] + w.at[3] - 2, w.at[2], 2], 0xff00_0000 | ACCENT);
                    c.text(w.label, w.at, 12, 700, INK, LINE | DT_CENTER);
                } else {
                    if hot {
                        c.fill_rect_argb(w.at, 0xff12151c);
                    }
                    c.text(w.label, w.at, 12, 600, if hot { INK } else { DIM }, LINE | DT_CENTER);
                }
                c.line_argb(w.at[0] + w.at[2], 0, w.at[0] + w.at[2], TOP_H, 1.0, HAIRLINE_SOFT_ARGB);
            }
            Kind::WinBtn => {
                c.line_argb(w.at[0], 0, w.at[0], TOP_H, 1.0, HAIRLINE_SOFT_ARGB);
                if hot {
                    let bg = if w.what == What::Close {
                        0xff00_0000 | CLOSE_HOT
                    } else {
                        0xff1b1f27
                    };
                    c.fill_rect_argb(w.at, bg);
                }
                c.text(w.label, w.at, 13, 600, if hot { 0xffffff } else { DIM }, LINE | DT_CENTER);
            }
            _ => {}
        }
    }
}

fn draw_play_button(c: &Canvas, s: &State, idx: usize, w: &Widget) {
    let has_progress = s.progress.is_some();
    let busy = BUSY.load(Ordering::Acquire);
    let exe_ok = Path::new(&s.choices.exe).is_file();
    let on = usable(w.what, &s.choices, s.cache, has_progress);
    let hot = on && s.hot == Some(idx);

    if has_progress {
        let (fill, border, fg) = if hot {
            (0xff00_0000 | CLOSE_HOT, 0xff00_0000 | DANGER_FG, INK)
        } else {
            (0x2800_0000 | CLOSE_HOT, 0xff00_0000 | CLOSE_HOT, DANGER_FG)
        };
        c.slate_panel(w.at, fill, border);
        c.text("取消", w.at, 14, 700, fg, LINE | DT_CENTER);
    } else if !exe_ok && !busy {
        let (fill, border, fg) = if hot {
            (0xff00_0000 | ACCENT_HOT, 0xff00_0000 | ACCENT_HOT, INK_DARK)
        } else {
            (0x2200_0000 | ACCENT, 0xff00_0000 | ACCENT, ACCENT)
        };
        c.slate_panel(w.at, fill, border);
        c.text("定位游戏", w.at, 13, 700, fg, LINE | DT_CENTER);
    } else if on && matches!(s.cache, CacheHealth::Warm(_)) {
        let fill = if hot { ACCENT_HOT } else { ACCENT };
        c.round_argb(w.at, 2, 0xff00_0000 | fill);
        let tx = w.at[0] as f32 + 64.0;
        let ty = w.at[1] as f32 + (w.at[3] as f32) * 0.5;
        c.triangle_argb([(tx, ty - 6.0), (tx, ty + 6.0), (tx + 10.0, ty)], 0xff00_0000 | INK_DARK);
        c.text("开始游戏", [w.at[0] + 16, w.at[1], w.at[2] - 16, w.at[3]], 15, 800, INK_DARK, LINE | DT_CENTER);
    } else if on {
        let (fill, border, fg) = if hot {
            (0xff00_0000 | ACCENT_HOT, 0xff00_0000 | ACCENT_HOT, INK_DARK)
        } else {
            (0x2400_0000 | ACCENT, 0xff00_0000 | ACCENT, ACCENT)
        };
        c.slate_panel(w.at, fill, border);
        c.text("先预热", w.at, 13, 700, fg, LINE | DT_CENTER);
    } else if busy {
        c.slate_panel(w.at, PANEL_BG_ARGB, HAIRLINE_ARGB);
        c.text("处理中…", w.at, 13, 700, FAINT, LINE | DT_CENTER);
    } else {
        c.slate_panel(w.at, PANEL_BG_ARGB, HAIRLINE_ARGB);
        c.text("检查中…", w.at, 13, 700, DIM, LINE | DT_CENTER);
    }
}

fn draw_status_strip(c: &Canvas, s: &State, idx: usize, area: [i32; 4]) {
    if let Some(p) = &s.progress {
        let x = area[0] + 4;
        let w = area[2] - 12;
        let row1_y = area[1] + 5;
        c.fill_rect_argb([x, row1_y + 4, 3, 12], 0xff00_0000 | ACCENT);
        let heading = if p.steps > 1 {
            format!("步骤 {}/{} \u{00b7} {}", p.step, p.steps, p.title.to_ascii_uppercase())
        } else {
            p.title.to_ascii_uppercase()
        };
        c.text(&heading, [x + 12, row1_y, w - 106, 20], 12, 700, INK, LINE);
        let pct_text = (p.done.min(p.total) * 100)
            .checked_div(p.total)
            .map_or_else(|| "处理中".to_owned(), |pct| format!("{pct}%"));
        let pct_col = if p.total > 0 && p.done >= p.total { GOOD } else { ACCENT };
        c.text(&pct_text, [x + w - 92, row1_y, 92, 20], 12, 700, pct_col, LINE | DT_RIGHT);

        let bar = [x, area[1] + 30, w, 6];
        c.fill_rect_argb(bar, 0xff1b1f29);
        let fill_w = if p.total > 0 {
            ((w as f64) * (p.done.min(p.total) as f64 / p.total as f64)).round() as i32
        } else {
            (w / 4).max(40)
        };
        if fill_w > 0 {
            let fill = [bar[0], bar[1], fill_w.clamp(8, w), bar[3]];
            let col = if p.total > 0 && p.done >= p.total { GOOD } else { ACCENT };
            c.fill_rect_argb(fill, 0xff00_0000 | col);
        }
        c.text(&p.detail, [x, area[1] + 41, w, 20], 11, 400, DIM, LINE);
        return;
    }

    let hot = s.hot == Some(idx);
    if hot {
        c.round_argb(area, 2, 0xff12151c);
    }

    let exe_ok = Path::new(&s.choices.exe).is_file();
    let busy = BUSY.load(Ordering::Acquire);
    let is_error = s.status.starts_with("结束于") || s.status.starts_with("未启动");
    let (bar_col, state_label, state_col) = if busy {
        (ACCENT, "处理中", ACCENT)
    } else if !exe_ok {
        (AMBER, "未找到游戏程序", AMBER)
    } else if is_error {
        (DANGER_FG, "上次运行错误", DANGER_FG)
    } else if matches!(s.cache, CacheHealth::Checking) {
        (DIM, "正在检查缓存", SUBTEXT)
    } else if !matches!(s.cache, CacheHealth::Warm(_)) {
        (AMBER, "缓存需要预热", AMBER)
    } else if s.pagefile.needs_attention() {
        (AMBER, "页面文件需处理", AMBER)
    } else {
        (GOOD, "可以启动", INK)
    };

    // Signature 3px vertical status bar.
    c.fill_rect_argb([area[0] + 4, area[1] + 14, 3, 36], 0xff00_0000 | bar_col);
    c.text(state_label, [area[0] + 18, area[1] + 11, 220, 20], 12, 700, state_col, LINE);

    if s.tab != Tab::Play {
        let prof_name = profiles::display_name(&s.choices.save_profile);
        let prof_lbl = if profiles::is_default_name(&s.choices.save_profile) {
            "默认".to_owned()
        } else {
            prof_name.to_ascii_uppercase()
        };
        let tag_lbl = format!("存档：{prof_lbl}");
        let pw = (tag_lbl.len() as i32 * 6 + 18).clamp(84, 190);
        let chip = [area[0] + 226, area[1] + 11, pw, 20];
        c.slate_panel(chip, PANEL_BG_ARGB, BORDER_CRISP_ARGB);
        c.text(&tag_lbl, chip, 10, 700, SUBTEXT, LINE | DT_CENTER);
        let ov_n = s.override_entries.len();
        if ov_n > 0 {
            let ov_lbl = format!("{ov_n} 个覆盖项");
            let ow = (ov_lbl.len() as i32 * 6 + 18).clamp(84, 130);
            let ochip = [chip[0] + chip[2] + 8, area[1] + 11, ow, 20];
            c.slate_panel(ochip, 0x2200_0000 | ACCENT, 0xff664b19);
            c.text(&ov_lbl, ochip, 10, 700, ACCENT, LINE | DT_CENTER);
        }
    }

    // Row 2: concise hover help, live message, or clean telemetry line.
    let has_live_msg = !s.status.is_empty() && s.status != "就绪。" && !s.status.starts_with("选择游戏");
    let hovered_help = s
        .hot
        .map(|i| &WIDGETS[i])
        .filter(|w| !matches!(w.what, What::HomeStatusArea | What::DockStatusArea) && (w.scope == Scope::Global || s.tab == Tab::Play || s.tab == Tab::Profiles))
        .map(|w| w.help);

    let (detail, detail_col): (String, u32) = if let Some(help) = hovered_help {
        (help.to_owned(), SUBTEXT)
    } else if busy {
        (s.status.clone(), ACCENT)
    } else if is_error {
        (s.status.clone(), DANGER_FG)
    } else if has_live_msg {
        (s.status.clone(), GOOD)
    } else if !exe_ok {
        (format!("选择 {TITLE} 后才能启动。"), AMBER)
    } else if matches!(s.cache, CacheHealth::Cold | CacheHealth::NeedsWork(_)) {
        let (msg, col) = cache_summary(s.cache);
        (format!("{msg} \u{00b7} 点击“先预热”或打开设置"), col)
    } else if s.pagefile.health() == PagefileHealth::Low {
        (
            format!("Windows 页面文件为 {}（建议 32 GB 以上）\u{00b7} 点击查看设置帮助", s.pagefile.live_gb_text()),
            AMBER,
        )
    } else if s.pagefile.health() == PagefileHealth::PendingReboot {
        (
            format!("页面文件已设为 {} \u{00b7} 请重启 Windows 后再游戏，设置才会生效", s.pagefile.configured_text()),
            AMBER,
        )
    } else {
        let (cache_lbl, _) = cache_summary(s.cache);
        let overrides = extra(&s.choices.extra).len();
        if overrides > 0 {
            (format!("{cache_lbl} \u{00b7} F1 菜单已同步 \u{00b7} {overrides} 个覆盖项"), DIM)
        } else {
            (format!("{cache_lbl} \u{00b7} F1 菜单与 F3 遥测已同步"), DIM)
        }
    };
    c.text(&detail, [area[0] + 18, area[1] + 34, area[2] - 26, 20], 11, 400, detail_col, LINE);
}

fn draw_play_hub(c: &Canvas, s: &State, a: &Assets) {
    // Balanced cinematic vignette over background.jpg so the centered emblem & skyline pop.
    let strip_y = 478;
    c.fill_rect_argb([0, TOP_H, WIDTH, strip_y - TOP_H], 0x420b0c0f);
    c.gradient_v_argb([0, TOP_H, WIDTH, 68], 0x700b0c0f, 0x000b0c0f);
    c.gradient_v_argb([0, 300, WIDTH, strip_y - 300], 0x000b0c0f, 0xe80b0c0f);

    // Optional compact NVIDIA WIP tactical notice bar centered near top.
    let has_nv_banner = s.choices.nvidia || s.gpu.as_ref().is_some_and(|g| g.vendor.is_nvidia());
    if has_nv_banner {
        let bw = 412;
        let banner = [(WIDTH - bw) / 2, 62, bw, 24];
        c.slate_panel(banner, 0xe412151c, BORDER_CRISP_ARGB);
        c.fill_rect_argb([banner[0], banner[1], 3, banner[3]], 0xff00_0000 | AMBER);
        c.text(
            "NVIDIA 显卡支持开发中  \u{00b7}  自动兼容已启用",
            [banner[0] + 8, banner[1], banner[2] - 12, banner[3]],
            10,
            700,
            AMBER,
            LINE | DT_CENTER,
        );
    }

    // Centered ReVIctory emblem (`assets/logo.png`) + crisp centered subtitle underneath.
    let (draw_w, draw_h) = if a.logo_w > 0 && a.logo_h > 0 {
        let w = 420i32;
        let h = ((a.logo_h as f64 * w as f64) / a.logo_w as f64).round() as i32;
        (w, h)
    } else {
        (420, 246)
    };
    let hero_top = if has_nv_banner { 98 } else { 64 };
    let hero_bot = strip_y - 44;
    let lx = (WIDTH - draw_w) / 2;
    let ly = hero_top + ((hero_bot - hero_top) - draw_h) / 2;
    c.image(a.logo, [lx, ly, draw_w, draw_h]);

    let target_name = if s.choices.series_s { "XBOX SERIES S" } else { "XBOX SERIES X" };
    let subtitle = format!("{target_name}  \u{00b7}  DIRECT3D 12 运行时  \u{00b7}  F1 菜单与 F3 遥测");
    c.text(
        &subtitle,
        [80, ly + draw_h + 14, WIDTH - 160, 20],
        11,
        600,
        SUBTEXT,
        LINE | DT_CENTER,
    );

    // Full-width sharp hairline 4-column telemetry strip (`y = 478..572`, zero floating cards).
    let strip_h = DOCK_Y - strip_y;
    c.fill_rect_argb([0, strip_y, WIDTH, strip_h], 0xf00d0e12);
    c.line_argb(0, strip_y, WIDTH, strip_y, 1.0, 0xff272b34);

    // --- Column 1 (x = 0..336): SAVE PROFILE ---
    let manage_idx = WIDGETS.iter().position(|w| w.what == What::HomeProfileManage);
    let drop_idx = WIDGETS.iter().position(|w| w.what == What::HomeProfile);
    c.text("存档配置档", [22, strip_y + 12, 130, 16], 10, 700, DIM, LINE);
    let prof_meta = match active_profile(&s.choices, &s.profiles) {
        Some(p) if p.files > 0 => format!("{} \u{00b7} {} 个文件", profiles::format_size(p.bytes), p.files),
        _ => "空存档".to_owned(),
    };
    c.text(&prof_meta, [118, strip_y + 12, 128, 16], 10, 600, FAINT, LINE);
    c.text(
        "管理 \u{203a}",
        [244, strip_y + 12, 70, 16],
        11,
        600,
        if s.hot == manage_idx { ACCENT_HOT } else { ACCENT },
        LINE | DT_RIGHT,
    );
    if let Some(di) = drop_idx {
        let dw = &WIDGETS[di];
        let open = s.open_dropdown.as_ref().is_some_and(|d| d.what == What::HomeProfile);
        let hot = s.hot == Some(di) || open;
        c.slate_panel(
            dw.at,
            if hot { PANEL_HOVER_ARGB } else { INPUT_BG_ARGB },
            if open { 0xff00_0000 | ACCENT } else if hot { BORDER_HOT_ARGB } else { BORDER_CRISP_ARGB },
        );
        let (all, at) = values_for(What::HomeProfile, &s.choices, &s.profiles);
        let label = all.get(at).map_or("默认", String::as_str);
        c.text(label, [dw.at[0] + 10, dw.at[1], dw.at[2] - 32, dw.at[3]], 12, 600, INK, LINE);
        c.text(
            if open { "\u{25b4}" } else { "\u{25be}" },
            [dw.at[0] + dw.at[2] - 24, dw.at[1], 18, dw.at[3]],
            12,
            700,
            if hot { ACCENT } else { DIM },
            LINE | DT_CENTER,
        );
    }
    c.line_argb(336, strip_y, 336, DOCK_Y, 1.0, HAIRLINE_ARGB);

    // --- Column 2 (x = 336..682): DISPLAY & UPSCALING ---
    if let Some((n, w)) = WIDGETS.iter().enumerate().find(|(_, w)| w.what == What::HomeDisplayCard) {
        let hot = s.hot == Some(n);
        if hot {
            c.fill_rect_argb([w.at[0] + 1, w.at[1] + 1, w.at[2] - 2, w.at[3] - 2], 0xff14171f);
        }
        c.text("显示与升采样", [w.at[0] + 22, w.at[1] + 14, 190, 16], 10, 700, DIM, LINE);
        c.text("配置 \u{203a}", [w.at[0] + w.at[2] - 94, w.at[1] + 14, 72, 16], 11, 600, if hot { ACCENT } else { FAINT }, LINE | DT_RIGHT);

        let (out_w, out_h) = s.choices.effective_output();
        let (caps, cap_i) = values(What::Cap, &s.choices);
        let cap_lbl = caps.get(cap_i).map_or("30 fps", String::as_str);
        let hdr_tag = if s.choices.hdr && display_hdr().is_some_and(|(on, _)| on) { "  \u{00b7}  HDR10" } else { "" };
        let res_line = if s.choices.ultrawide || victory_loader::resolution::is_non_16_9(out_w, out_h) {
            format!("{out_w}\u{00d7}{out_h} UW  \u{00b7}  {cap_lbl}{hdr_tag}")
        } else {
            format!("{out_w}\u{00d7}{out_h}  \u{00b7}  {cap_lbl}{hdr_tag}")
        };
        c.text(&res_line, [w.at[0] + 22, w.at[1] + 36, w.at[2] - 44, 22], 14, 700, INK, LINE);

        let fsr_on = s.choices.fsr != 0;
        let up_line = if s.choices.series_s && !fsr_on {
            "Xbox Series S 模式".to_owned()
        } else if !fsr_on {
            format!("原生 / 游戏升采样{}", if s.choices.ray_tracing { " \u{00b7} 光线追踪" } else { "" })
        } else {
            let eng = if s.choices.nvidia && s.choices.dlss {
                "DLSS"
            } else if s.choices.fsr4 {
                "FSR 4"
            } else {
                "FSR 3.1"
            };
            let tier = match s.choices.fsr {
                1 => "质量",
                2 => "均衡",
                3 => "性能",
                4 => "超高性能",
                5 => "原生",
                _ => "性能",
            };
            let fg = if s.choices.framegen {
                match s.choices.dlss_fg {
                    2..=6 if s.choices.nvidia => format!(" \u{00b7} 帧生成 {}x", s.choices.dlss_fg),
                    _ if s.choices.framegen_3 => " \u{00b7} 帧生成 3.1".into(),
                    _ => " \u{00b7} 帧生成".into(),
                }
            } else {
                String::new()
            };
            format!("{eng} {tier}{fg}{}", if s.choices.ray_tracing { " \u{00b7} 光追" } else { "" })
        };
        c.text(&up_line, [w.at[0] + 22, w.at[1] + 61, w.at[2] - 44, 18], 11, 400, DIM, LINE);
    }
    c.line_argb(682, strip_y, 682, DOCK_Y, 1.0, HAIRLINE_ARGB);

    // --- Column 3 (x = 682..962): SHADER & PIPELINE CACHE ---
    if let Some((n, w)) = WIDGETS.iter().enumerate().find(|(_, w)| w.what == What::HomeHealthCard) {
        let hot = s.hot == Some(n);
        if hot {
            c.fill_rect_argb([w.at[0] + 1, w.at[1] + 1, w.at[2] - 2, w.at[3] - 2], 0xff14171f);
        }
        let exe_ok = Path::new(&s.choices.exe).is_file();
        let has_warn = !exe_ok || !matches!(s.cache, CacheHealth::Warm(_) | CacheHealth::Checking) || s.pagefile.needs_attention();
        c.text("着色器与缓存", [w.at[0] + 22, w.at[1] + 14, 150, 16], 10, 700, DIM, LINE);
        let action_hint = if !exe_ok {
            "浏览 \u{203a}"
        } else if s.pagefile.needs_attention() && matches!(s.cache, CacheHealth::Warm(_)) {
            "修复 \u{203a}"
        } else {
            "查看 \u{203a}"
        };
        c.text(action_hint, [w.at[0] + w.at[2] - 86, w.at[1] + 14, 64, 16], 11, 600, if has_warn { AMBER } else if hot { GOOD } else { FAINT }, LINE | DT_RIGHT);

        let (headline, hcol) = if !exe_ok {
            ("未找到游戏程序".to_owned(), AMBER)
        } else if !matches!(s.cache, CacheHealth::Warm(_) | CacheHealth::Checking) {
            cache_summary(s.cache)
        } else if s.pagefile.health() == PagefileHealth::Low {
            (format!("页面文件偏低（{}）", s.pagefile.live_gb_text()), AMBER)
        } else if s.pagefile.health() == PagefileHealth::PendingReboot {
            ("重启 Windows 应用页面文件设置".to_owned(), AMBER)
        } else {
            cache_summary(s.cache)
        };
        c.text(&headline, [w.at[0] + 22, w.at[1] + 36, w.at[2] - 40, 22], 14, 700, hcol, LINE);

        let mode_lbl = if s.choices.safe() { "安全模式" } else { "快速渲染器" };
        let sub_line = format!(
            "{mode_lbl}{}{}",
            if s.choices.skip_intro { " \u{00b7} 跳过开场" } else { "" },
            if s.choices.prepare { " \u{00b7} 自动预热" } else { "" }
        );
        c.text(&sub_line, [w.at[0] + 22, w.at[1] + 61, w.at[2] - 40, 18], 11, 400, DIM, LINE);
    }
    c.line_argb(962, strip_y, 962, DOCK_Y, 1.0, HAIRLINE_ARGB);

    // --- Column 4 (x = 962..1152): BUILD TARGET ---
    c.text("目标", [984, strip_y + 14, 146, 16], 10, 700, DIM, LINE);
    let console_lbl = if s.choices.series_s { "Xbox Series S" } else { "Xbox Series X" };
    c.text(console_lbl, [984, strip_y + 36, 146, 22], 14, 700, INK, LINE);
    let extra_tag = if s.choices.borderless { "无边框 \u{00b7} F1" } else { "窗口化 \u{00b7} F1" };
    c.text(extra_tag, [984, strip_y + 61, 146, 18], 11, 400, DIM, LINE);

    // Solid bottom command bar (`y = DOCK_Y..HEIGHT`).
    c.fill_rect_argb([0, DOCK_Y, WIDTH, DOCK_H], DOCK_BAR_ARGB);
    c.line_argb(0, DOCK_Y, WIDTH, DOCK_Y, 1.0, HAIRLINE_ARGB);
    if let Some((n, w)) = WIDGETS.iter().enumerate().find(|(_, w)| w.what == What::HomeStatusArea) {
        draw_status_strip(c, s, n, w.at);
    }
    if let Some((n, w)) = WIDGETS.iter().enumerate().find(|(_, w)| w.what == What::HomePlay) {
        draw_play_button(c, s, n, w);
    }
}

/// What the primary monitor can show in HDR (`victory_gpu::hdr::probe_primary`:
/// Windows HDR on, its luminance), asked at most every 3 s so that painting
/// stays quick and a Win+Alt+B while the launcher is open is seen.
fn display_hdr() -> Option<(bool, [f32; 3])> {
    type Probe = Option<(bool, [f32; 3])>;
    static CACHE: std::sync::Mutex<Option<(std::time::Instant, Probe)>> = std::sync::Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, probe)) = *cache
        && at.elapsed() < std::time::Duration::from_secs(3)
    {
        return probe;
    }
    let probe = victory_gpu::hdr::probe_primary();
    *cache = Some((std::time::Instant::now(), probe));
    probe
}

/// The HDR state a launch would get: a headline, a detail and its colour.
fn hdr_status(c: &Choices) -> (&'static str, String, u32) {
    if !c.hdr {
        return ("关闭", "SDR 输出".into(), DIM);
    }
    let peak = HDR_PEAKS.get(c.hdr_peak).and_then(|(k, _)| k.parse::<f32>().ok());
    match display_hdr() {
        Some((true, lum)) => {
            let nits = peak.unwrap_or(lum[1]);
            ("HDR10", format!("Windows HDR 已开启 \u{00b7} {nits:.0} 尼特"), GOOD)
        }
        Some((false, _)) => ("待命", "Windows HDR 未开启（Win+Alt+B）".into(), AMBER),
        None => ("自动", "跟随 Windows HDR".into(), SUBTEXT),
    }
}

/// Crisp single-line subtitle shown directly beneath wide single-column setting rows.
fn short_row_desc(what: What) -> Option<&'static str> {
    Some(match what {
        What::Resolution => "输出分辨率 — 非 16:9 会自动启用 Hor+ 超宽屏。",
        What::Ultrawide => "为 16:10、21:9 和 32:9 显示器提供真正的 Hor+ 相机透视，画面不拉伸。",
        What::Cap => "目标帧率上限；与游戏内 F1 菜单实时同步。",
        What::Borderless => "无边框全屏窗口，匹配桌面显示。",
        What::Console => "模拟的主机配置（内部渲染分辨率和内存等级）。",
        What::Hdr => "Windows 为显示器开启 HDR 时输出 HDR10，否则为 SDR。",
        What::HdrPeak => "游戏色调映射的亮度上限；仅在显示器上报值不准时才改。",
        What::Fsr => "用 PC 升采样档位（NVIDIA DLSS 或 AMD FSR）替代游戏自带升采样。",
        What::FsrVersion => "当前升采样后端（NVIDIA DLSS via Streamline、AMD FSR 4 或 FSR 3.1）。",
        What::Framegen => "在真实帧之间插入生成帧（需要 PC 升采样）。",
        What::FramegenVersion => "选择 DLSS 帧生成（2x–6x + Reflex）或 AMD FSR 帧生成。",
        What::RayTracing => "启用游戏的光线追踪间接光照（GPU 负载约增加 30%）。",
        What::PcQuality => "调校过的 PC 高画质档位、小物体剔除 1.35、LOD 缩放 0.85。",
        What::PerformanceMode => "调整过的画质设置，几乎不损失画质地提高帧率。",
        What::SkipIntro => "仅跳过 4K 启动开场影片，游戏内过场不受影响。",
        What::Kbm => "完整 PC 键鼠：1:1 原始鼠标镜头、W/S 驾驶与载具自由镜头（F2/` 锁定鼠标）。",
        What::Prompts => "游戏内 HUD 按键图标（自动在游戏中动态切换、Xbox、PlayStation 或键盘）。",
        What::PhoneYoutube => "在游戏内 3D 手机中添加 WebView2 的 YouTube 和 DuckDuckGo 应用。",
        What::Prepare => "启动前自动翻译过期着色器并预热全部已知管线。",
        What::Log => "在 %LOCALAPPDATA%\\revictory\\logs 保存每次运行的诊断日志。",
        What::LogStats => "记录帧节奏（p99/1% low）、超过 50ms 的卡顿尖峰、GPU 计时、显存与内存明细。",
        What::Threads => "按 CPU 核心数缩放的并行命令列表翻译线程预算。",
        What::Inplace => "直接映射虚拟内存窗口，降低 CPU 拷贝开销。",
        _ => return None,
    })
}

fn draw_row_switch(c: &Canvas, w: &Widget, rect: [i32; 4], set: bool, on: bool, hot: bool) {
    let [x, y, wide, h] = rect;
    if hot && on {
        c.fill_rect_argb([x - 8, y, wide + 16, h], PANEL_BG_ARGB);
    }
    c.line_argb(x, y + h, x + wide, y + h, 1.0, HAIRLINE_SOFT_ARGB);

    let fg = if !on { FAINT } else if hot { 0xffffff } else { INK };
    let desc = (h >= 46).then(|| short_row_desc(w.what)).flatten();
    let right_reserve = if w.what == What::Log { 236 } else { 120 };
    if let Some(sub) = desc {
        c.text(w.label, [x + 2, y + 6, wide - right_reserve, 20], 13, 600, fg, LINE);
        c.text(sub, [x + 2, y + 26, wide - right_reserve, 18], 11, 400, if on { DIM } else { FAINT }, LINE);
    } else {
        c.text(w.label, [x + 2, y, wide - 112, h], 13, if hot && on { 600 } else { 400 }, fg, LINE);
    }

    // Sharp rectangular `OFF | ON` segmented toggle (`96 × 26`, 2px corner radius).
    let seg_w = 96;
    let seg_h = 26;
    let seg = [x + wide - seg_w, y + (h - seg_h) / 2, seg_w, seg_h];
    let half = seg_w / 2;
    let border = if !on { HAIRLINE_SOFT_ARGB } else if hot { BORDER_HOT_ARGB } else { BORDER_CRISP_ARGB };
    c.slate_panel(seg, INPUT_BG_ARGB, border);
    if set {
        let on_fill = if on { 0xff00_0000 | ACCENT } else { 0xff3b3526 };
        c.fill_rect_argb([seg[0] + half, seg[1] + 1, half - 1, seg_h - 2], on_fill);
    } else {
        let off_fill = if on { 0xff222733 } else { 0xff161922 };
        c.fill_rect_argb([seg[0] + 1, seg[1] + 1, half - 1, seg_h - 2], off_fill);
    }
    c.line_argb(seg[0] + half, seg[1] + 1, seg[0] + half, seg[1] + seg_h - 1, 1.0, HAIRLINE_ARGB);
    c.text(
        "关",
        [seg[0], seg[1], half, seg_h],
        10,
        700,
        if !on { FAINT } else if !set { INK } else { FAINT },
        LINE | DT_CENTER,
    );
    c.text(
        "开",
        [seg[0] + half, seg[1], half, seg_h],
        10,
        700,
        if !on { FAINT } else if set { INK_DARK } else { FAINT },
        LINE | DT_CENTER,
    );
}

fn draw_row_dropdown(c: &Canvas, w: &Widget, rect: [i32; 4], value: &str, on: bool, hot: bool, open: bool) {
    let [x, y, wide, h] = rect;
    if (hot || open) && on {
        c.fill_rect_argb([x - 8, y, wide + 16, h], PANEL_BG_ARGB);
    }
    c.line_argb(x, y + h, x + wide, y + h, 1.0, HAIRLINE_SOFT_ARGB);

    let box_w = if wide >= 600 { 248 } else { 224 };
    let box_h = 30;
    let fg = if !on { FAINT } else if hot || open { 0xffffff } else { INK };
    let desc = (h >= 46).then(|| short_row_desc(w.what)).flatten();
    if let Some(sub) = desc {
        c.text(w.label, [x + 2, y + 6, wide - box_w - 20, 20], 13, 600, fg, LINE);
        c.text(sub, [x + 2, y + 26, wide - box_w - 20, 18], 11, 400, if on { DIM } else { FAINT }, LINE);
    } else {
        c.text(w.label, [x + 2, y, wide - box_w - 16, h], 13, if (hot || open) && on { 600 } else { 400 }, fg, LINE);
    }

    // Flat rectangular dropdown trigger on the right.
    let bx = [x + wide - box_w, y + (h - box_h) / 2, box_w, box_h];
    let bg = if !on {
        0xff0d0f14
    } else if open || hot {
        PANEL_HOVER_ARGB
    } else {
        INPUT_BG_ARGB
    };
    let border = if !on {
        HAIRLINE_SOFT_ARGB
    } else if open {
        0xff00_0000 | ACCENT
    } else if hot {
        BORDER_HOT_ARGB
    } else {
        BORDER_CRISP_ARGB
    };
    c.slate_panel(bx, bg, border);
    c.text(value, [bx[0] + 10, bx[1], bx[2] - 32, bx[3]], 12, 600, if on { INK } else { FAINT }, LINE);
    c.text(
        if open { "\u{25b4}" } else { "\u{25be}" },
        [bx[0] + bx[2] - 24, bx[1], 18, bx[3]],
        12,
        700,
        if !on { FAINT } else if open || hot { ACCENT } else { DIM },
        LINE | DT_CENTER,
    );
}

fn draw_button(c: &Canvas, w: &Widget, rect: [i32; 4], s: &State, on: bool, hot: bool) {
    let is_primary = matches!(w.what, What::ProfileNew | What::OverrideAdd);
    let is_danger = matches!(w.what, What::ProfileDelete | What::ClearCaches | What::OverrideClearAll);
    let is_active_preset = (w.what == What::PresetFast && !s.choices.safe()) || (w.what == What::Safe && s.choices.safe());
    let needs_action = on
        && ((w.what == What::Shaders && s.cache.needs_shaders())
            || (w.what == What::WarmAll && s.cache.needs_warm())
            || (w.what == What::ToolsPagefile && s.pagefile.needs_attention()));

    if w.what == What::AdvancedToggle {
        let bg = if hot { PANEL_HOVER_ARGB } else if s.advanced_engine { 0xff191e2a } else { PANEL_BG_ARGB };
        let border = if s.advanced_engine { 0xff00_0000 | ACCENT } else if hot { BORDER_HOT_ARGB } else { BORDER_CRISP_ARGB };
        c.slate_panel(rect, bg, border);
        let label = if s.advanced_engine { "高级 \u{25b4}" } else { "高级 \u{25be}" };
        c.text(label, rect, 10, 700, if s.advanced_engine { ACCENT } else if hot { INK } else { SUBTEXT }, LINE | DT_CENTER);
        return;
    }

    if is_primary && on {
        let fill = if hot { ACCENT_HOT } else { ACCENT };
        c.round_argb(rect, 2, 0xff00_0000 | fill);
        c.text(w.label, rect, 11, 700, INK_DARK, LINE | DT_CENTER);
        return;
    }

    let (fill, border, fg) = if !on {
        (0xff0d0f14, HAIRLINE_SOFT_ARGB, FAINT)
    } else if is_danger {
        if hot {
            (0xff00_0000 | CLOSE_HOT, 0xff00_0000 | DANGER_FG, INK)
        } else {
            (0x2200_0000 | CLOSE_HOT, 0xff00_0000 | CLOSE_HOT, DANGER_FG)
        }
    } else if is_active_preset {
        let col = if w.what == What::Safe { AMBER } else { GOOD };
        (if hot { 0x3000_0000 | col } else { 0x1c00_0000 | col }, 0xff00_0000 | col, col)
    } else if needs_action {
        if hot {
            (0xff00_0000 | ACCENT_HOT, 0xff00_0000 | ACCENT_HOT, INK_DARK)
        } else {
            (0x2000_0000 | ACCENT, 0xff00_0000 | ACCENT, ACCENT)
        }
    } else if hot {
        (PANEL_HOVER_ARGB, BORDER_HOT_ARGB, 0xffffff)
    } else {
        (PANEL_BG_ARGB, BORDER_CRISP_ARGB, INK)
    };
    c.slate_panel(rect, fill, border);
    c.text(w.label, rect, 11, 700, fg, LINE | DT_CENTER);
}

fn draw_settings_help(c: &Canvas, s: &State, active_idx: Option<usize>) {
    c.line_argb(20, 298, 206, 298, 1.0, HAIRLINE_ARGB);
    let x = 20;
    let w = 186;
    let y = 312;

    // On the Launch Overrides tab, hovering or editing an override row shows its details in the rail.
    if s.settings_sub == SettingsSub::Overrides {
        let focus_row = s.override_editing.or(match s.override_hot {
            Some(
                OverrideHit::Row(i)
                | OverrideHit::Value(i)
                | OverrideHit::Preset(i, _)
                | OverrideHit::Remove(i),
            ) => Some(i),
            None => None,
        });
        if let Some(row_i) = focus_row
            && let Some((k, v)) = s.override_entries.get(row_i)
        {
            let spec = overrides::lookup(k);
            let body = spec.map_or("自定义 VICTORY_* 环境覆盖项，应用于所有启动器设置。", |sp| sp.desc);
            c.fill_rect_argb([x, y + 3, 2, 12], 0xff00_0000 | ACCENT);
            c.text(k, [x + 8, y, w - 8, 18], 10, 700, ACCENT, LINE);
            c.text(body, [x, y + 26, w, 160], 11, 400, SUBTEXT, DT_WORDBREAK);
            c.line_argb(x, 512, x + w, 512, 1.0, HAIRLINE_SOFT_ARGB);
            c.text("值", [x, 520, w, 16], 10, 700, FAINT, LINE);
            c.text(&format!("{k}={v}"), [x, 536, w, 18], 11, 600, ACCENT, LINE);
            return;
        }
    }

    let Some(wgt) = active_idx.and_then(|i| WIDGETS.get(i)) else {
        return;
    };
    c.fill_rect_argb([x, y + 3, 2, 12], 0xff00_0000 | ACCENT);
    c.text(&wgt.label.to_ascii_uppercase(), [x + 8, y, w - 8, 18], 10, 700, ACCENT, LINE);
    c.text(wgt.help, [x, y + 26, w, 168], 11, 400, SUBTEXT, DT_WORDBREAK);

    // Compact live metadata readout at the bottom of the left rail.
    let (k, v, col) = match wgt.what {
        What::Resolution | What::Ultrawide => {
            let (ow, oh) = s.choices.effective_output();
            ("比例", format!("{} ({:.2}:1)", aspect_label(ow, oh), ow as f64 / oh.max(1) as f64), GOOD)
        }
        What::Fsr | What::FsrVersion | What::Framegen | What::FramegenVersion => {
            if let Some((rw, rh)) = upscaler_render_size(s.choices.fsr, s.choices.effective_output()) {
                ("渲染", format!("{rw}\u{00d7}{rh}"), GOOD)
            } else {
                ("同步", "与 F1 菜单共享".into(), ACCENT)
            }
        }
        What::Hdr | What::HdrPeak => {
            let (v, sub, col) = hdr_status(&s.choices);
            ("HDR", format!("{v} \u{00b7} {sub}"), col)
        }
        What::Threads => {
            let (thin, wide) = thread_counts(s.choices.threads);
            ("线程池", format!("{thin} 精简 \u{00b7} {wide} 宽（{} 线程）", logical_cpus()), GOOD)
        }
        What::Prompts => {
            let (val, col) = match s.choices.prompts {
                0 => ("自动（实时切换）", GOOD),
                2 => ("PlayStation 图标", GOOD),
                3 => ("键盘图标", GOOD),
                _ => ("Xbox 原版图标", DIM),
            };
            ("图标", val.into(), col)
        }
        What::ToolsPagefile => (
            "当前",
            format!("{} / 建议 32 GB+", s.pagefile.live_gb_text()),
            if s.pagefile.needs_attention() { AMBER } else { GOOD },
        ),
        What::OverrideAdd | What::OverrideClearAll => {
            let n = s.override_entries.len();
            ("覆盖项", format!("{n} 个启用"), if n > 0 { ACCENT } else { DIM })
        }
        _ => ("快捷键", "Q/E 切换页签 \u{00b7} Esc 首页".into(), DIM),
    };
    c.line_argb(x, 512, x + w, 512, 1.0, HAIRLINE_SOFT_ARGB);
    c.text(k, [x, 520, w, 16], 10, 700, FAINT, LINE);
    c.text(&v, [x, 536, w, 18], 11, 600, col, LINE);
}

fn override_row_rect(vis_idx: usize) -> [i32; 4] {
    [OV_TABLE_X + 1, OV_TABLE_Y + OV_HEADER_H + vis_idx as i32 * OV_ROW_H, OV_TABLE_W - 2, OV_ROW_H]
}

fn override_val_rect(vis_idx: usize) -> [i32; 4] {
    let r = override_row_rect(vis_idx);
    [OV_COL_VAL_X, r[1] + 8, OV_COL_VAL_W, 30]
}

fn override_del_rect(vis_idx: usize) -> [i32; 4] {
    let r = override_row_rect(vis_idx);
    [OV_COL_DEL_X, r[1] + 9, 28, 28]
}

/// Computes right-aligned quick-value preset chip rects for a visible override row.
fn override_preset_rects(vis_idx: usize, hints: &[&str]) -> Vec<[i32; 4]> {
    if hints.is_empty() {
        return Vec::new();
    }
    let r = override_row_rect(vis_idx);
    let mut widths: Vec<i32> = hints.iter().map(|h| (h.len() as i32 * 7 + 14).clamp(26, 76)).collect();
    let total_w: i32 = widths.iter().sum::<i32>() + (widths.len().saturating_sub(1) as i32) * 4;
    let mut x = OV_COL_DEL_X - 10 - total_w;
    let mut out = Vec::with_capacity(hints.len());
    for w in widths.drain(..) {
        out.push([x, r[1] + 12, w, 22]);
        x += w + 4;
    }
    out
}

fn override_hit_at(s: &State, x: i32, y: i32) -> Option<OverrideHit> {
    if s.tab != Tab::Settings || s.settings_sub != SettingsSub::Overrides || s.override_modal.is_some() {
        return None;
    }
    let vis = s.override_entries.len().saturating_sub(s.override_scroll).min(OV_VISIBLE_ROWS);
    for vis_i in 0..vis {
        let row_i = s.override_scroll + vis_i;
        let r = override_row_rect(vis_i);
        if !(r[0]..r[0] + r[2]).contains(&x) || !(r[1]..r[1] + r[3]).contains(&y) {
            continue;
        }
        let vr = override_val_rect(vis_i);
        if (vr[0]..vr[0] + vr[2]).contains(&x) && (vr[1]..vr[1] + vr[3]).contains(&y) {
            return Some(OverrideHit::Value(row_i));
        }
        let dr = override_del_rect(vis_i);
        if (dr[0]..dr[0] + dr[2]).contains(&x) && (dr[1]..dr[1] + dr[3]).contains(&y) {
            return Some(OverrideHit::Remove(row_i));
        }
        if let Some(spec) = overrides::lookup(&s.override_entries[row_i].0) {
            for (hi, pr) in override_preset_rects(vis_i, spec.hints).into_iter().enumerate() {
                if (pr[0]..pr[0] + pr[2]).contains(&x) && (pr[1]..pr[1] + pr[3]).contains(&y) {
                    return Some(OverrideHit::Preset(row_i, hi));
                }
            }
        }
        return Some(OverrideHit::Row(row_i));
    }
    None
}

fn draw_overrides_tab(c: &Canvas, s: &State) {
    c.text("启动覆盖项", [260, 58, 300, 20], 12, 700, ACCENT, LINE);
    c.text(
        "自定义 VICTORY_* 环境变量，覆盖所有启动器设置。",
        [260, 78, 590, 16],
        11,
        400,
        DIM,
        LINE,
    );
    c.line_argb(260, 98, 1116, 98, 1.0, HAIRLINE_ARGB);

    // Table container & header strip.
    let table = [OV_TABLE_X, OV_TABLE_Y, OV_TABLE_W, OV_TABLE_H];
    c.slate_panel(table, PANEL_BG_ARGB, HAIRLINE_ARGB);
    c.fill_rect_argb([OV_TABLE_X + 1, OV_TABLE_Y + 1, OV_TABLE_W - 2, OV_HEADER_H - 1], SIDEBAR_BG_ARGB);
    c.line_argb(OV_TABLE_X, OV_TABLE_Y + OV_HEADER_H, OV_TABLE_X + OV_TABLE_W, OV_TABLE_Y + OV_HEADER_H, 1.0, HAIRLINE_ARGB);
    c.text("变量", [OV_COL_VAR_X, OV_TABLE_Y, 240, OV_HEADER_H], 10, 700, FAINT, LINE);
    c.text("值", [OV_COL_VAL_X, OV_TABLE_Y, OV_COL_VAL_W, OV_HEADER_H], 10, 700, FAINT, LINE);
    c.text("描述与快捷值", [OV_COL_DESC_X, OV_TABLE_Y, 340, OV_HEADER_H], 10, 700, FAINT, LINE);

    if s.override_entries.is_empty() {
        c.text(
            "尚未添加启动覆盖项",
            [OV_TABLE_X, OV_TABLE_Y + 160, OV_TABLE_W, 24],
            14,
            600,
            SUBTEXT,
            LINE | DT_CENTER,
        );
        c.text(
            "点击上方“+ 添加覆盖项”搜索已知 VICTORY_* 参数，或添加自定义变量。",
            [OV_TABLE_X, OV_TABLE_Y + 188, OV_TABLE_W, 20],
            11,
            400,
            DIM,
            LINE | DT_CENTER,
        );
    } else {
        let vis = s.override_entries.len().saturating_sub(s.override_scroll).min(OV_VISIBLE_ROWS);
        for vis_i in 0..vis {
            let row_i = s.override_scroll + vis_i;
            let (ref key, ref val) = s.override_entries[row_i];
            let r = override_row_rect(vis_i);
            let row_hovered = matches!(
                s.override_hot,
                Some(OverrideHit::Row(i) | OverrideHit::Value(i) | OverrideHit::Preset(i, _) | OverrideHit::Remove(i)) if i == row_i
            );
            let is_editing = s.override_editing == Some(row_i);
            if row_hovered || is_editing {
                c.fill_rect_argb(r, 0xff161b26);
            }
            c.line_argb(r[0], r[1] + r[3], r[0] + r[2], r[1] + r[3], 1.0, HAIRLINE_SOFT_ARGB);

            let spec = overrides::lookup(key);
            // Variable name + category tag
            c.text(key, [OV_COL_VAR_X, r[1] + 7, 250, 18], 12, 700, INK, LINE);
            let cat_lbl = spec.map_or("自定义变量", |sp| sp.category);
            c.text(cat_lbl, [OV_COL_VAR_X, r[1] + 25, 250, 15], 10, 400, FAINT, LINE);

            // Clickable Value box (inline Win32 EDIT overlays this cell while `is_editing`)
            let vr = override_val_rect(vis_i);
            let val_hot = s.override_hot == Some(OverrideHit::Value(row_i));
            let v_border = if is_editing {
                0xff00_0000 | ACCENT
            } else if val_hot {
                BORDER_HOT_ARGB
            } else {
                BORDER_CRISP_ARGB
            };
            c.slate_panel(vr, INPUT_BG_ARGB, v_border);
            if !is_editing {
                let shown_val = if val.is_empty() { "（空）" } else { val.as_str() };
                c.text(
                    shown_val,
                    [vr[0] + 10, vr[1], vr[2] - 18, vr[3]],
                    12,
                    600,
                    if val.is_empty() { FAINT } else { ACCENT },
                    LINE,
                );
            }

            // Description + clickable quick-value preset chips
            let hints = spec.map_or(&[][..], |sp| sp.hints);
            let prects = override_preset_rects(vis_i, hints);
            let desc_right = prects.first().map_or(OV_COL_DEL_X - 10, |p| p[0] - 8);
            let desc_w = (desc_right - OV_COL_DESC_X).max(60);
            let desc = spec.map_or("自定义 VICTORY_* 环境覆盖项。", |sp| sp.desc);
            c.text(desc, [OV_COL_DESC_X, r[1], desc_w, r[3]], 11, 400, SUBTEXT, LINE);
            for (hi, (hint, pr)) in hints.iter().zip(prects).enumerate() {
                let active_h = val == hint;
                let hot_h = s.override_hot == Some(OverrideHit::Preset(row_i, hi));
                let (bg, bd, fg) = if active_h {
                    (0x2600_0000 | ACCENT, 0xff00_0000 | ACCENT, ACCENT)
                } else if hot_h {
                    (PANEL_HOVER_ARGB, BORDER_HOT_ARGB, INK)
                } else {
                    (INPUT_BG_ARGB, HAIRLINE_ARGB, DIM)
                };
                c.slate_panel(pr, bg, bd);
                c.text(hint, pr, 10, 600, fg, LINE | DT_CENTER);
            }

            // Remove `×` button
            let dr = override_del_rect(vis_i);
            let del_hot = s.override_hot == Some(OverrideHit::Remove(row_i));
            if del_hot {
                c.slate_panel(dr, 0x3000_0000 | CLOSE_HOT, 0xff00_0000 | DANGER_FG);
            }
            c.text("\u{2715}", dr, 11, 700, if del_hot { DANGER_FG } else { DIM }, LINE | DT_CENTER);
        }

        // Scrollbar thumb when list exceeds visible rows.
        if s.override_entries.len() > OV_VISIBLE_ROWS {
            let track_x = OV_TABLE_X + OV_TABLE_W - 5;
            let track_y = OV_TABLE_Y + OV_HEADER_H + 4;
            let track_h = OV_ROW_H * OV_VISIBLE_ROWS as i32 - 8;
            let thumb_h = ((track_h as f64 * OV_VISIBLE_ROWS as f64) / s.override_entries.len() as f64)
                .round()
                .max(24.0) as i32;
            let max_s = s.override_entries.len().saturating_sub(OV_VISIBLE_ROWS).max(1);
            let thumb_y = track_y + ((track_h - thumb_h) as f64 * s.override_scroll as f64 / max_s as f64).round() as i32;
            c.fill_rect_argb([track_x, thumb_y, 3, thumb_h], 0xff5a6375);
        }
    }

    // Bottom helper line
    c.text(
        "点击任意“值”框可直接编辑 \u{00b7} 完成后按回车 \u{00b7} 滚轮浏览",
        [OV_TABLE_X, OV_TABLE_Y + OV_TABLE_H + 10, 620, 18],
        11,
        400,
        FAINT,
        LINE,
    );
    let n = s.override_entries.len();
    let count_lbl = format!("{n} 个已启用覆盖项");
    c.text(&count_lbl, [OV_TABLE_X + OV_TABLE_W - 180, OV_TABLE_Y + OV_TABLE_H + 10, 180, 18], 11, 600, DIM, LINE | DT_RIGHT);
}

fn draw_shader_pack_modal(c: &Canvas, modal: &ShaderPackModal) {
    c.fill_rect_argb([0, TOP_H, WIDTH, HEIGHT - TOP_H], 0xc807080b);

    let box_rect = [SP_MODAL_X, SP_MODAL_Y, SP_MODAL_W, SP_MODAL_H];
    c.round_argb([SP_MODAL_X - 2, SP_MODAL_Y + 6, SP_MODAL_W + 4, SP_MODAL_H + 4], 3, 0x90030406);
    c.slate_panel(box_rect, 0xff101319, 0xff00_0000 | ACCENT);

    // Header
    c.fill_rect_argb([SP_MODAL_X + 16, SP_MODAL_Y + 15, 2, 13], 0xff00_0000 | ACCENT);
    c.text("优化着色器包", [SP_MODAL_X + 26, SP_MODAL_Y + 10, 360, 22], 12, 700, INK, LINE);
    if modal.hot_close {
        c.slate_panel(SP_CLOSE_RECT, PANEL_HOVER_ARGB, BORDER_HOT_ARGB);
    }
    c.text("\u{2715}", SP_CLOSE_RECT, 12, 700, if modal.hot_close { INK } else { DIM }, LINE | DT_CENTER);
    c.line_argb(SP_MODAL_X, SP_MODAL_Y + 42, SP_MODAL_X + SP_MODAL_W, SP_MODAL_Y + 42, 1.0, HAIRLINE_ARGB);

    // Body copy
    let pad_x = SP_MODAL_X + 22;
    let text_w = SP_MODAL_W - 44;
    let (headline, detail, footnote) = if let Some(rel) = &modal.available_update {
        let size_note = if rel.size_bytes > 0 {
            format!("，约 {:.0} MB", rel.size_bytes as f64 / (1024.0 * 1024.0))
        } else {
            String::new()
        };
        let cur_note = match &modal.installed_tag {
            Some(cur) => format!("已安装：{cur}，{} 个着色器", fmt_num(modal.installed_count)),
            None => format!("已安装 {} 个着色器", fmt_num(modal.installed_count)),
        };
        (
            format!("发现着色器包更新（{}）", rel.display_tag()),
            format!(
                "GitHub 上有更新的优化 DXIL 着色器包（{}{size_note}；{cur_note}）。现在更新着色器包吗？",
                rel.display_tag(),
            ),
            "之后也可随时在 设置 \u{2192} 引擎与缓存 中更新。".to_owned(),
        )
    } else if modal.installed_count == 0 {
        (
            "下载优化着色器包以提升性能？".to_owned(),
            "从 GitHub 下载预优化的 DXIL 着色器（约 77 MB）到 victory.exe 旁的 shader-replace\\ 目录，以提升游戏中的 GPU 帧率。".to_owned(),
            if modal.first_launch {
                "之后可随时在 设置 \u{2192} 引擎与缓存 中下载或更新此包。".to_owned()
            } else {
                format!("安装目录：{}", shader_pack::target_dir().display())
            },
        )
    } else {
        let ver_note = match &modal.installed_tag {
            Some(cur) => format!("{cur}，"),
            None => String::new(),
        };
        (
            format!(
                "已安装优化着色器包（{ver_note}{} 个着色器）。",
                fmt_num(modal.installed_count)
            ),
            "从 GitHub Releases 下载最新的 shader-replace.zip，以更新或修复已安装的优化着色器？".to_owned(),
            format!("安装目录：{}", shader_pack::target_dir().display()),
        )
    };
    c.text(&headline, [pad_x, SP_MODAL_Y + 58, text_w, 24], 14, 700, INK, LINE);
    c.text(&detail, [pad_x, SP_MODAL_Y + 90, text_w, 60], 12, 400, SUBTEXT, DT_WORDBREAK | DT_NOPREFIX);
    c.text(&footnote, [pad_x, SP_MODAL_Y + 156, text_w, 34], 11, 400, DIM, DT_WORDBREAK | DT_NOPREFIX);

    c.line_argb(
        SP_MODAL_X,
        SP_MODAL_Y + SP_MODAL_H - 68,
        SP_MODAL_X + SP_MODAL_W,
        SP_MODAL_Y + SP_MODAL_H - 68,
        1.0,
        HAIRLINE_ARGB,
    );

    // Secondary button ("NOT NOW" / "CANCEL")
    let cancel_bg = if modal.hot_cancel { PANEL_HOVER_ARGB } else { SIDEBAR_BG_ARGB };
    let cancel_border = if modal.hot_cancel { BORDER_HOT_ARGB } else { BORDER_CRISP_ARGB };
    c.slate_panel(SP_CANCEL_RECT, cancel_bg, cancel_border);
    let cancel_label = if modal.first_launch || modal.available_update.is_some() {
        "暂不"
    } else {
        "取消"
    };
    c.text(cancel_label, SP_CANCEL_RECT, 11, 700, if modal.hot_cancel { INK } else { SUBTEXT }, LINE | DT_CENTER);

    // Primary button ("DOWNLOAD & INSTALL" / "UPDATE PACK")
    let confirm_bg = if modal.hot_confirm { 0xff00_0000 | ACCENT_HOT } else { 0xff00_0000 | ACCENT };
    c.slate_panel(SP_CONFIRM_RECT, confirm_bg, 0xff00_0000 | ACCENT_HOT);
    let confirm_label = if modal.installed_count == 0 {
        "下载并安装"
    } else {
        "更新着色器包"
    };
    c.text(confirm_label, SP_CONFIRM_RECT, 11, 700, 0x0b0d11, LINE | DT_CENTER);
}

fn draw_override_modal(c: &Canvas, s: &State, modal: &OverrideModal) {
    // Dim backdrop over the launcher stage (leaves top bar clickable only to dismiss).
    c.fill_rect_argb([0, TOP_H, WIDTH, HEIGHT - TOP_H], 0xc807080b);

    let box_rect = [MODAL_X, MODAL_Y, MODAL_W, MODAL_H];
    c.round_argb([MODAL_X - 2, MODAL_Y + 6, MODAL_W + 4, MODAL_H + 4], 3, 0x90030406);
    c.slate_panel(box_rect, 0xff101319, 0xff00_0000 | ACCENT);

    // Header
    c.fill_rect_argb([MODAL_X + 16, MODAL_Y + 15, 2, 13], 0xff00_0000 | ACCENT);
    c.text("添加启动覆盖项", [MODAL_X + 26, MODAL_Y + 10, 320, 22], 12, 700, INK, LINE);
    if modal.hot_close {
        c.slate_panel(MODAL_CLOSE_RECT, PANEL_HOVER_ARGB, BORDER_HOT_ARGB);
    }
    c.text("\u{2715}", MODAL_CLOSE_RECT, 12, 700, if modal.hot_close { INK } else { DIM }, LINE | DT_CENTER);
    c.line_argb(MODAL_X, MODAL_Y + 42, MODAL_X + MODAL_W, MODAL_Y + 42, 1.0, HAIRLINE_ARGB);

    // Search + Category strip
    c.fill_rect_argb([MODAL_X + 1, MODAL_Y + 43, MODAL_W - 2, 48], SIDEBAR_BG_ARGB);
    c.slate_panel(MODAL_SEARCH_BOX, INPUT_BG_ARGB, BORDER_CRISP_ARGB);

    let cat_open = s.open_dropdown.as_ref().is_some_and(|d| d.what == What::OverrideCategory);
    let cat_border = if cat_open {
        0xff00_0000 | ACCENT
    } else if modal.hot_cat {
        BORDER_HOT_ARGB
    } else {
        BORDER_CRISP_ARGB
    };
    c.slate_panel(MODAL_CAT_BOX, if cat_open || modal.hot_cat { PANEL_HOVER_ARGB } else { INPUT_BG_ARGB }, cat_border);
    let cat_lbl = overrides::CATEGORIES.get(modal.category).copied().unwrap_or("全部分类");
    c.text(cat_lbl, [MODAL_CAT_BOX[0] + 10, MODAL_CAT_BOX[1], MODAL_CAT_BOX[2] - 28, MODAL_CAT_BOX[3]], 12, 600, INK, LINE);
    c.text(
        if cat_open { "\u{25b4}" } else { "\u{25be}" },
        [MODAL_CAT_BOX[0] + MODAL_CAT_BOX[2] - 22, MODAL_CAT_BOX[1], 16, MODAL_CAT_BOX[3]],
        12,
        700,
        if cat_open || modal.hot_cat { ACCENT } else { DIM },
        LINE | DT_CENTER,
    );
    c.line_argb(MODAL_X, MODAL_Y + 91, MODAL_X + MODAL_W, MODAL_Y + 91, 1.0, HAIRLINE_ARGB);

    // Catalog list rows
    let rows = modal.rows();
    let vis = rows.len().saturating_sub(modal.scroll).min(MODAL_VISIBLE_ROWS);
    if rows.is_empty() {
        c.text(
            "未找到匹配的参数。输入任意 VICTORY_* 名称可添加自定义覆盖项。",
            [MODAL_X + 20, MODAL_LIST_Y + 120, MODAL_W - 40, 24],
            12,
            400,
            DIM,
            LINE | DT_CENTER,
        );
    } else {
        for vis_i in 0..vis {
            let idx = modal.scroll + vis_i;
            let ry = MODAL_LIST_Y + vis_i as i32 * MODAL_ROW_H;
            let row_rect = [MODAL_X + 2, ry, MODAL_W - 4, MODAL_ROW_H];
            let hot = modal.hot_row == Some(idx);
            if hot {
                c.fill_rect_argb(row_rect, 0xff181e2b);
            }
            c.line_argb(MODAL_X + 2, ry + MODAL_ROW_H, MODAL_X + MODAL_W - 2, ry + MODAL_ROW_H, 1.0, HAIRLINE_SOFT_ARGB);

            match &rows[idx] {
                ModalRow::Custom(name) => {
                    c.text(name, [MODAL_X + 16, ry + 5, 290, 18], 12, 700, ACCENT, LINE);
                    let badge = [MODAL_X + 312, ry + 6, 108, 17];
                    c.slate_panel(badge, 0x2400_0000 | ACCENT, 0xff664b19);
                    c.text("自定义参数", badge, 9, 700, ACCENT, LINE | DT_CENTER);
                    c.text(
                        "添加自定义环境覆盖项，并在列表中编辑它的值。",
                        [MODAL_X + 16, ry + 24, MODAL_W - 120, 16],
                        11,
                        400,
                        DIM,
                        LINE,
                    );
                    let pill = [MODAL_X + MODAL_W - 84, ry + 11, 66, 22];
                    c.round_argb(pill, 2, 0xff00_0000 | ACCENT);
                    c.text("+ 添加", pill, 10, 700, INK_DARK, LINE | DT_CENTER);
                }
                ModalRow::Catalog(spec) => {
                    let added = s.override_entries.iter().any(|(k, _)| k.eq_ignore_ascii_case(spec.key));
                    c.text(spec.key, [MODAL_X + 16, ry + 5, 250, 18], 12, 700, if added { GOOD } else { INK }, LINE);
                    let cat_w = (spec.category.len() as i32 * 6 + 14).clamp(76, 134);
                    let cat_badge = [MODAL_X + 272, ry + 6, cat_w, 17];
                    c.slate_panel(cat_badge, PANEL_BG_ARGB, HAIRLINE_ARGB);
                    c.text(spec.category, cat_badge, 9, 600, DIM, LINE | DT_CENTER);
                    if !spec.default.is_empty() {
                        c.text(
                            &format!("默认：{}", spec.default),
                            [cat_badge[0] + cat_badge[2] + 8, ry + 6, 150, 17],
                            10,
                            400,
                            FAINT,
                            LINE,
                        );
                    }
                    c.text(spec.desc, [MODAL_X + 16, ry + 24, MODAL_W - 112, 16], 11, 400, SUBTEXT, LINE);
                    let pill = [MODAL_X + MODAL_W - 88, ry + 11, 70, 22];
                    if added {
                        c.slate_panel(pill, 0x2000_0000 | GOOD, 0xff2c6b46);
                        c.text("已添加", pill, 9, 700, GOOD, LINE | DT_CENTER);
                    } else {
                        c.slate_panel(pill, if hot { 0xff00_0000 | ACCENT } else { PANEL_BG_ARGB }, if hot { 0xff00_0000 | ACCENT } else { BORDER_CRISP_ARGB });
                        c.text("+ 添加", pill, 10, 700, if hot { INK_DARK } else { SUBTEXT }, LINE | DT_CENTER);
                    }
                }
            }
        }

        if rows.len() > MODAL_VISIBLE_ROWS {
            let track_x = MODAL_X + MODAL_W - 6;
            let track_y = MODAL_LIST_Y + 4;
            let track_h = MODAL_ROW_H * MODAL_VISIBLE_ROWS as i32 - 8;
            let thumb_h = ((track_h as f64 * MODAL_VISIBLE_ROWS as f64) / rows.len() as f64).round().max(22.0) as i32;
            let max_s = modal.max_scroll(rows.len()).max(1);
            let thumb_y = track_y + ((track_h - thumb_h) as f64 * modal.scroll as f64 / max_s as f64).round() as i32;
            c.fill_rect_argb([track_x, thumb_y, 3, thumb_h], 0xff5a6375);
        }
    }

    // Footer strip
    let foot_y = MODAL_Y + MODAL_H - 36;
    c.fill_rect_argb([MODAL_X + 1, foot_y, MODAL_W - 2, 35], SIDEBAR_BG_ARGB);
    c.line_argb(MODAL_X, foot_y, MODAL_X + MODAL_W, foot_y, 1.0, HAIRLINE_ARGB);
    let catalog_matches = overrides::filter_catalog(&modal.query, modal.category).len();
    c.text(
        &format!("显示 {catalog_matches} / {} 个已知参数", overrides::CATALOG.len()),
        [MODAL_X + 16, foot_y, 280, 35],
        11,
        400,
        DIM,
        LINE,
    );
    c.text(
        "点击任意条目即可添加 \u{00b7} Esc 关闭",
        [MODAL_X + MODAL_W - 280, foot_y, 264, 35],
        11,
        400,
        FAINT,
        LINE | DT_RIGHT,
    );
}

fn draw_settings(c: &Canvas, s: &State) {
    // Solid matte Tactical Slate stage + darker left navigation rail.
    c.fill_rect_argb([0, TOP_H, WIDTH, DOCK_Y - TOP_H], STAGE_BG_ARGB);
    c.fill_rect_argb([0, TOP_H, 226, DOCK_Y - TOP_H], SIDEBAR_BG_ARGB);
    c.line_argb(226, TOP_H, 226, DOCK_Y, 1.0, HAIRLINE_ARGB);

    c.text("配置", [20, 62, 186, 16], 10, 700, FAINT, LINE);

    // Right-hand structured AAA video-menu content per sub-tab.
    match s.settings_sub {
        SettingsSub::Display => {
            c.text("显示与输出", [260, 62, 360, 22], 12, 700, ACCENT, LINE);
            c.text("输出分辨率、Hor+ 超宽屏补丁、帧率控制与 HDR10", [520, 62, 596, 22], 11, 400, DIM, LINE | DT_RIGHT);
            c.line_argb(260, 94, 1116, 94, 1.0, HAIRLINE_ARGB);

            // Clean 4-column live output summary strip at bottom of Display pane.
            let info_box = [260, 448, 856, 112];
            c.slate_panel(info_box, PANEL_BG_ARGB, HAIRLINE_ARGB);
            c.fill_rect_argb([info_box[0], info_box[1], 2, info_box[3]], 0xff00_0000 | ACCENT);
            c.text("当前输出摘要", [info_box[0] + 16, info_box[1] + 12, 300, 16], 10, 700, DIM, LINE);
            c.line_argb(info_box[0] + 16, info_box[1] + 34, info_box[0] + info_box[2] - 16, info_box[1] + 34, 1.0, HAIRLINE_SOFT_ARGB);

            let (out_w, out_h) = s.choices.effective_output();
            let non_16_9 = victory_loader::resolution::is_non_16_9(out_w, out_h);
            let uw_on = s.choices.ultrawide || non_16_9;
            let render_str = if let Some((rw, rh)) = upscaler_render_size(s.choices.fsr, (out_w, out_h)) {
                format!("{rw}\u{00d7}{rh}")
            } else {
                "原生 / 动态".into()
            };
            let (hdr_v, hdr_sub, hdr_col) = hdr_status(&s.choices);
            let cols = [
                ("输出", format!("{out_w}\u{00d7}{out_h}"), aspect_label(out_w, out_h), INK),
                (
                    "HOR+ 补丁",
                    if uw_on { "启用".into() } else { "关闭".into() },
                    if non_16_9 { "自动启用" } else if uw_on { "手动覆盖" } else { "16:9 原生" },
                    if uw_on { GOOD } else { DIM },
                ),
                ("渲染目标", render_str, if s.choices.fsr != 0 { "升采样输入" } else { "由游戏控制" }, GOOD),
                ("HDR", hdr_v.into(), hdr_sub.as_str(), hdr_col),
            ];
            let col_w = info_box[2] / 4;
            for (i, (k, v, sub, col)) in cols.into_iter().enumerate() {
                let cx = info_box[0] + i as i32 * col_w;
                if i > 0 {
                    c.line_argb(cx, info_box[1] + 44, cx, info_box[1] + info_box[3] - 14, 1.0, HAIRLINE_SOFT_ARGB);
                }
                c.text(k, [cx + 16, info_box[1] + 44, col_w - 24, 16], 10, 700, FAINT, LINE);
                c.text(&v, [cx + 16, info_box[1] + 64, col_w - 24, 22], 14, 700, col, LINE);
                c.text(sub, [cx + 16, info_box[1] + 88, col_w - 24, 16], 11, 400, DIM, LINE);
            }
        }
        SettingsSub::Upscaling => {
            c.text("升采样与画质", [260, 62, 360, 22], 12, 700, ACCENT, LINE);
            c.text("NVIDIA DLSS / AMD FSR、帧生成、光线追踪、性能模式与高画质预设", [520, 62, 596, 22], 11, 400, DIM, LINE | DT_RIGHT);
            c.line_argb(260, 94, 1116, 94, 1.0, HAIRLINE_ARGB);

            let sync_box = [260, 466, 856, 84];
            c.slate_panel(sync_box, PANEL_BG_ARGB, HAIRLINE_ARGB);
            c.fill_rect_argb([sync_box[0], sync_box[1], 2, sync_box[3]], 0xff00_0000 | ACCENT);
            c.text("游戏内 F1 菜单同步", [sync_box[0] + 16, sync_box[1] + 14, 300, 16], 10, 700, ACCENT, LINE);
            let sync_note = if s.choices.dlss {
                "NVIDIA DLSS（Streamline 2.14）已启用。帧率上限、升采样档位和帧生成会与游戏内 F1 抽屉保持同步。"
            } else {
                "升采样档位、FSR 3.1 / FSR 4 版本、帧生成和帧率上限会与游戏内 F1 抽屉实时同步。"
            };
            c.text(sync_note, [sync_box[0] + 16, sync_box[1] + 36, sync_box[2] - 32, 38], 12, 400, SUBTEXT, DT_WORDBREAK);
        }
        SettingsSub::Game => {
            c.text("游戏与启动", [260, 62, 340, 22], 12, 700, ACCENT, LINE);
            c.text("游戏可执行文件、启动行为、手柄提示与运行日志", [520, 62, 596, 22], 11, 400, DIM, LINE | DT_RIGHT);
            c.line_argb(260, 94, 1116, 94, 1.0, HAIRLINE_ARGB);

            // Clean single-column Game Executable row (label + inline Verified badge + EDIT + Browse).
            c.text("游戏可执行文件", [262, 106, 130, 18], 13, 600, INK, LINE);
            let found = Path::new(&s.choices.exe).is_file();
            let (st_lbl, st_col) = if found { ("已验证", GOOD) } else { ("未选择", AMBER) };
            let badge = [392, 106, if found { 68 } else { 92 }, 18];
            c.slate_panel(badge, 0x1e00_0000 | st_col, 0xff00_0000 | st_col);
            c.text(st_lbl, badge, 9, 700, st_col, LINE | DT_CENTER);
            c.slate_panel([260, 130, 728, 32], INPUT_BG_ARGB, BORDER_CRISP_ARGB);
            c.line_argb(260, 172, 1116, 172, 1.0, HAIRLINE_SOFT_ARGB);

            // Slim bottom ReVIctory Updates strip.
            let upd_box = [260, 504, 856, 54];
            c.slate_panel(upd_box, PANEL_BG_ARGB, HAIRLINE_ARGB);
            c.fill_rect_argb([upd_box[0] + 16, upd_box[1] + 24, 6, 6], 0xff00_0000 | GOOD);
            c.text(
                concat!("ReVIctory 启动器  v", env!("CARGO_PKG_VERSION")),
                [upd_box[0] + 32, upd_box[1] + 9, 320, 18],
                12,
                700,
                INK,
                LINE,
            );
            c.text(
                "在 GitHub Releases 查看更新的运行时或启动器构建。",
                [upd_box[0] + 32, upd_box[1] + 29, 600, 16],
                11,
                400,
                DIM,
                LINE,
            );
        }
        SettingsSub::Engine => {
            c.text("引擎与缓存", [260, 62, 340, 22], 12, 700, ACCENT, LINE);
            c.text("渲染器配置、工作线程、页面文件健康与着色器缓存", [500, 62, 616, 22], 11, 400, DIM, LINE | DT_RIGHT);
            c.line_argb(260, 94, 1116, 94, 1.0, HAIRLINE_ARGB);

            // Row 1: Renderer profile header (buttons sit on the right: Fast / Safe / Defaults / Flags).
            c.text("渲染器配置", [262, 111, 300, 20], 13, 600, INK, LINE);
            c.text(
                "快速渲染器、流式加载上限、软件页表与 GPU 优化。",
                [262, 132, 456, 18],
                11,
                400,
                DIM,
                LINE,
            );
            c.line_argb(260, 158, 1116, 158, 1.0, HAIRLINE_SOFT_ARGB);

            // Optional expandable 2x2 Individual Renderer Flags drawer.
            if s.advanced_engine {
                let drawer = [260, 162, 856, 86];
                c.slate_panel(drawer, PANEL_BG_ARGB, HAIRLINE_ARGB);
                c.fill_rect_argb([drawer[0], drawer[1], 2, drawer[3]], 0xff00_0000 | ACCENT);
            }

            // Row 4: Windows pagefile single-column row (shifts down smoothly when flags drawer is open).
            let pf_y = if s.advanced_engine { 354 } else { 272 };
            let pf_h = if s.advanced_engine { 48 } else { 54 };
            let pf_warn = s.pagefile.needs_attention();
            let (pf_tag, pf_col) = match s.pagefile.health() {
                PagefileHealth::Ok => ("正常 \u{00b7} 32 GB+", GOOD),
                PagefileHealth::PendingReboot => ("需要重启", AMBER),
                PagefileHealth::Low => ("低于 32 GB", AMBER),
            };
            c.text("Windows 页面文件", [262, pf_y + 7, 134, 20], 13, 600, INK, LINE);
            let pbadge = [398, pf_y + 8, 92, 18];
            c.slate_panel(pbadge, 0x1e00_0000 | pf_col, 0xff00_0000 | pf_col);
            c.text(pf_tag, pbadge, 9, 700, pf_col, LINE | DT_CENTER);
            let pf_detail = format!(
                "活动 {} \u{00b7} 内存 {} \u{00b7} 可用 {}（{}）",
                s.pagefile.live_gb_text(),
                pagefile::fmt_gb(s.pagefile.phys_mb),
                pagefile::fmt_gb(s.pagefile.free_mb),
                s.pagefile.drive
            );
            c.text(&pf_detail, [262, pf_y + 27, 680, 18], 11, 400, if pf_warn { AMBER } else { DIM }, LINE);
            c.line_argb(260, pf_y + pf_h, 1116, pf_y + pf_h, 1.0, HAIRLINE_SOFT_ARGB);

            // Optional compact NVIDIA notice line when flags drawer is collapsed.
            if !s.advanced_engine && (s.choices.nvidia || s.gpu.as_ref().is_some_and(|g| g.vendor.is_nvidia())) {
                let nv = [260, 342, 856, 52];
                c.slate_panel(nv, PANEL_BG_ARGB, 0xff664b19);
                c.fill_rect_argb([nv[0], nv[1], 2, nv[3]], 0xff00_0000 | AMBER);
                c.text("NVIDIA 兼容模式", [nv[0] + 14, nv[1] + 8, 260, 16], 10, 700, AMBER, LINE);
                c.text(
                    "在 NVIDIA 显卡上自动启用。支持仍在开发中，可能有画面或稳定性 BUG。",
                    [nv[0] + 14, nv[1] + 26, nv[2] - 28, 18],
                    11,
                    400,
                    SUBTEXT,
                    LINE,
                );
            }

            // Unified bottom Shaders & Pipeline Cache strip.
            let cache_box = [260, 412, 856, 132];
            let (sh_val, sh_sub, sh_col, pl_val, pl_sub, pl_col, strip_col): (String, &str, u32, String, String, u32, u32) = match s.cache {
                CacheHealth::Checking => (
                    "检查中…".into(),
                    "正在检查缓存指纹",
                    SUBTEXT,
                    "检查中…".into(),
                    "正在统计已记录管线".into(),
                    SUBTEXT,
                    DIM,
                ),
                CacheHealth::Cold => (
                    "未翻译".into(),
                    "请先运行“翻译着色器”",
                    AMBER,
                    "尚无记录".into(),
                    "运行一次，或使用“预热全部管线”".into(),
                    DIM,
                    AMBER,
                ),
                CacheHealth::NeedsWork(cnt) | CacheHealth::Warm(cnt) => {
                    let (sv, ss, sc) = if cnt.shaders_fresh {
                        (format!("{} 个着色器已是最新", fmt_num(cnt.shaders_count)), "与当前渲染器设置一致", GOOD)
                    } else if cnt.shaders_any {
                        ("需要重建".into(), "上次构建后渲染器设置已改变", AMBER)
                    } else {
                        ("未翻译".into(), "请先运行“翻译着色器”", AMBER)
                    };
                    let (pv, ps, pc) = if cnt.known_total == 0 {
                        ("尚无记录".into(), "运行一次，或使用“预热全部管线”".into(), DIM)
                    } else if cnt.known_missing > 0 {
                        (format!("{} 条待预热", fmt_num(cnt.known_missing)), format!("共记录 {} 条已知管线", fmt_num(cnt.known_total)), AMBER)
                    } else {
                        (format!("{}/{} 已预热", fmt_num(cnt.known_total), fmt_num(cnt.known_total)), "可以无卡顿启动".into(), GOOD)
                    };
                    let sc_bar = if matches!(s.cache, CacheHealth::Warm(_)) { GOOD } else { AMBER };
                    (sv, ss, sc, pv, ps, pc, sc_bar)
                }
            };
            c.slate_panel(cache_box, PANEL_BG_ARGB, HAIRLINE_ARGB);
            c.fill_rect_argb([cache_box[0], cache_box[1], 2, cache_box[3]], 0xff00_0000 | strip_col);

            // Top half: 2 side-by-side status columns.
            c.text("已翻译着色器", [cache_box[0] + 18, cache_box[1] + 14, 380, 15], 10, 700, FAINT, LINE);
            c.text(&sh_val, [cache_box[0] + 18, cache_box[1] + 33, 390, 22], 14, 700, sh_col, LINE);
            c.text(sh_sub, [cache_box[0] + 18, cache_box[1] + 55, 390, 16], 11, 400, DIM, LINE);

            let mid_x = cache_box[0] + 428;
            c.line_argb(mid_x, cache_box[1] + 16, mid_x, cache_box[1] + 74, 1.0, HAIRLINE_SOFT_ARGB);

            c.text("已知管线", [mid_x + 20, cache_box[1] + 14, 380, 15], 10, 700, FAINT, LINE);
            c.text(&pl_val, [mid_x + 20, cache_box[1] + 33, 390, 22], 14, 700, pl_col, LINE);
            c.text(&pl_sub, [mid_x + 20, cache_box[1] + 55, 390, 16], 11, 400, DIM, LINE);

            c.line_argb(cache_box[0] + 16, cache_box[1] + 78, cache_box[0] + cache_box[2] - 16, cache_box[1] + 78, 1.0, HAIRLINE_SOFT_ARGB);
        }
        SettingsSub::Overrides => {
            draw_overrides_tab(c, s);
        }
    }

    // Determine active widget for contextual help in the left rail.
    let active_idx = s
        .hot
        .filter(|&i| WIDGETS[i].scope == Scope::Settings(s.settings_sub))
        .or_else(|| s.selected.filter(|&i| WIDGETS[i].scope == Scope::Settings(s.settings_sub)))
        .or_else(|| first_inspectable(s.settings_sub));

    // Draw sub-nav items & visible controls on the active settings sub-tab (buttons last so
    // inline row buttons like `OPEN FOLDER` paint cleanly on top of row hover backgrounds).
    let mut choices_copy = s.choices.clone();
    let has_progress = s.progress.is_some();
    for pass_buttons in [false, true] {
        for (n, w) in WIDGETS.iter().enumerate() {
            if !widget_visible(w, s) {
                continue;
            }
            if !matches!(w.scope, Scope::Tab(Tab::Settings) | Scope::Settings(_)) {
                continue;
            }
            if (w.kind == Kind::Button) != pass_buttons {
                continue;
            }
            let rect = widget_rect(w, s);
            let on = usable(w.what, &s.choices, s.cache, has_progress);
            let hot = s.hot == Some(n);
            match w.kind {
                Kind::SubTab => {
                    let selected = sub_of(w.what) == Some(s.settings_sub);
                    if selected {
                        c.fill_rect_argb(rect, 0xff151922);
                        c.fill_rect_argb([rect[0], rect[1], 2, rect[3]], 0xff00_0000 | ACCENT);
                        c.text(w.label, [rect[0] + 20, rect[1], rect[2] - 36, rect[3]], 13, 600, INK, LINE);
                    } else {
                        if hot {
                            c.fill_rect_argb(rect, 0xff12151c);
                        }
                        c.text(w.label, [rect[0] + 20, rect[1], rect[2] - 36, rect[3]], 13, 400, if hot { INK } else { SUBTEXT }, LINE);
                    }
                    if w.what == What::SubOverrides && !s.override_entries.is_empty() {
                        c.fill_rect_argb([rect[0] + rect[2] - 20, rect[1] + rect[3] / 2 - 3, 6, 6], 0xff00_0000 | ACCENT);
                    }
                }
                Kind::Switch => {
                    let set = switch_of(w.what, &mut choices_copy).is_some_and(|b| *b);
                    draw_row_switch(c, w, rect, set, on, hot);
                }
                Kind::Dropdown => {
                    let (all, at) = values_for(w.what, &s.choices, &s.profiles);
                    let val = all.get(at).map_or("", String::as_str);
                    let open = s.open_dropdown.as_ref().is_some_and(|d| d.what == w.what);
                    draw_row_dropdown(c, w, rect, val, on, hot, open);
                }
                Kind::Button => draw_button(c, w, rect, s, on, hot),
                _ => {}
            }
        }
    }

    draw_settings_help(c, s, active_idx);
}

fn profile_row_rect(visible_idx: usize) -> [i32; 4] {
    [PROF_LIST_X, PROF_LIST_Y + visible_idx as i32 * (PROF_ROW_H + PROF_ROW_GAP), PROF_LIST_W, PROF_ROW_H]
}

fn profile_row_at(s: &State, x: i32, y: i32) -> Option<usize> {
    if s.tab != Tab::Profiles || s.profiles.is_empty() {
        return None;
    }
    let count = s.profiles.len().saturating_sub(s.profile_scroll).min(PROF_VISIBLE_ROWS);
    for vis in 0..count {
        let [rx, ry, rw, rh] = profile_row_rect(vis);
        if (rx..rx + rw).contains(&x) && (ry..ry + rh).contains(&y) {
            return Some(s.profile_scroll + vis);
        }
    }
    None
}

fn draw_profiles(c: &Canvas, s: &State) {
    c.fill_rect_argb([0, TOP_H, WIDTH, DOCK_Y - TOP_H], STAGE_BG_ARGB);

    c.text("存档配置档", [76, 66, 360, 22], 13, 700, ACCENT, LINE);
    c.text(
        "相互隔离的存档文件夹，适合不同周目或测试 \u{00b7} 也可在游戏内用账号选择器（Y）切换",
        [76, 90, 780, 18],
        12,
        400,
        DIM,
        LINE,
    );
    c.line_argb(76, 114, 1076, 114, 1.0, HAIRLINE_ARGB);

    // Scrollable sharp profile rows.
    let active_name = profiles::display_name(&s.choices.save_profile);
    let visible = s.profiles.len().saturating_sub(s.profile_scroll).min(PROF_VISIBLE_ROWS);
    for vis in 0..visible {
        let idx = s.profile_scroll + vis;
        let p = &s.profiles[idx];
        let is_active = p.name.eq_ignore_ascii_case(&active_name);
        let hot = s.hot_profile_row == Some(idx);
        let r = profile_row_rect(vis);
        let bg = if is_active {
            0xff161a24
        } else if hot {
            PANEL_HOVER_ARGB
        } else {
            PANEL_BG_ARGB
        };
        let border = if is_active {
            BORDER_HOT_ARGB
        } else if hot {
            BORDER_CRISP_ARGB
        } else {
            HAIRLINE_ARGB
        };
        c.slate_panel(r, bg, border);
        if is_active {
            c.fill_rect_argb([r[0], r[1], 3, r[3]], 0xff00_0000 | ACCENT);
        }

        // Sharp rectangular initial badge.
        let row_name = if p.is_default { "默认" } else { p.name.as_str() };
        let av = [r[0] + 14, r[1] + 10, 36, 36];
        c.slate_panel(av, if is_active { 0xff00_0000 | ACCENT } else { INPUT_BG_ARGB }, if is_active { 0xff00_0000 | ACCENT } else { BORDER_CRISP_ARGB });
        let initial = row_name.chars().next().unwrap_or('P').to_ascii_uppercase().to_string();
        c.text(&initial, av, 14, 700, if is_active { INK_DARK } else { INK }, LINE | DT_CENTER);

        // Name + sharp status tags.
        c.text(row_name, [r[0] + 64, r[1] + 9, 320, 20], 14, 700, INK, LINE);
        let mut bx = r[0] + 64 + (row_name.chars().count() as i32 * 14 + 16).min(240);
        if is_active {
            let chip = [bx, r[1] + 10, 62, 18];
            c.slate_panel(chip, 0x2000_0000 | GOOD, 0xff00_0000 | GOOD);
            c.text("当前", chip, 9, 700, GOOD, LINE | DT_CENTER);
            bx += 70;
        }
        if p.is_default {
            let chip = [bx, r[1] + 10, 76, 18];
            c.slate_panel(chip, INPUT_BG_ARGB, BORDER_CRISP_ARGB);
            c.text("受保护", chip, 9, 600, DIM, LINE | DT_CENTER);
        }

        // Subtitle with gamertag + save count/size.
        let save_desc = if p.files == 0 {
            "空（新游戏）".to_owned()
        } else {
            format!("{} \u{00b7} {} 个文件", profiles::format_size(p.bytes), p.files)
        };
        let sub = format!("游戏内：{} \u{00b7} {save_desc}", p.gamertag);
        c.text(&sub, [r[0] + 64, r[1] + 31, 600, 18], 11, 400, SUBTEXT, LINE);

        // Right-side indicator.
        c.text(
            if is_active { "已选择" } else { "点击切换" },
            [r[0] + r[2] - 150, r[1], 134, r[3]],
            10,
            700,
            if is_active { ACCENT } else if hot { INK } else { FAINT },
            LINE | DT_RIGHT,
        );
    }

    if s.profiles.len() > PROF_VISIBLE_ROWS {
        let hint = format!(
            "显示第 {}-{} 个配置档，共 {} 个（滚轮浏览）",
            s.profile_scroll + 1,
            (s.profile_scroll + visible).min(s.profiles.len()),
            s.profiles.len()
        );
        c.text(&hint, [76, 446, 1000, 18], 11, 400, DIM, LINE | DT_CENTER);
    }

    // Bottom selected profile action bar.
    let bar = [76, 480, 1000, 62];
    c.slate_panel(bar, SIDEBAR_BG_ARGB, HAIRLINE_ARGB);
    if let Some(p) = active_profile(&s.choices, &s.profiles) {
        let selected_name = if p.is_default { "默认" } else { p.name.as_str() };
        c.text(&format!("已选择：{selected_name}"), [bar[0] + 18, bar[1] + 11, 420, 18], 13, 700, INK, LINE);
        let storage = if p.is_default {
            "旧版 saves/ 文件夹（受保护）"
        } else {
            "独立 save-profiles/ 文件夹"
        };
        c.text(storage, [bar[0] + 18, bar[1] + 33, 420, 16], 11, 400, DIM, LINE);
    }

    // Draw Profile action buttons.
    let has_progress = s.progress.is_some();
    for (n, w) in WIDGETS.iter().enumerate() {
        if w.scope != Scope::Tab(Tab::Profiles) {
            continue;
        }
        let on = usable(w.what, &s.choices, s.cache, has_progress);
        draw_button(c, w, w.at, s, on, s.hot == Some(n));
    }
}

fn draw_bottom_dock(c: &Canvas, s: &State) {
    c.fill_rect_argb([0, DOCK_Y, WIDTH, DOCK_H], DOCK_BAR_ARGB);
    c.line_argb(0, DOCK_Y, WIDTH, DOCK_Y, 1.0, HAIRLINE_ARGB);

    if let Some((n, w)) = WIDGETS.iter().enumerate().find(|(_, w)| w.what == What::DockStatusArea) {
        draw_status_strip(c, s, n, w.at);
    }
    if let Some((n, w)) = WIDGETS.iter().enumerate().find(|(_, w)| w.what == What::DockPlay) {
        draw_play_button(c, s, n, w);
    }
}

fn draw_dropdown_popup(c: &Canvas, d: &OpenDropdown) {
    // Crisp Tactical Slate dropdown menu with subtle drop shadow & 1px amber border.
    let shadow = [d.popup_rect[0] - 1, d.popup_rect[1] + 3, d.popup_rect[2] + 2, d.popup_rect[3] + 3];
    c.round_argb(shadow, 2, 0x80050608);
    c.slate_panel(d.popup_rect, DROPDOWN_BG_ARGB, 0xff00_0000 | ACCENT);

    let vis = d.visible_count();
    for row_i in 0..vis {
        let idx = d.scroll + row_i;
        let Some(label) = d.items.get(idx) else { break };
        let item_rect = [
            d.popup_rect[0] + 4,
            d.popup_rect[1] + DROP_PAD + row_i as i32 * DROP_ITEM_H,
            d.popup_rect[2] - 8,
            DROP_ITEM_H - 2,
        ];
        let is_sel = idx == d.selected;
        let is_hot = d.hot_item == Some(idx);
        if is_hot {
            c.fill_rect_argb(item_rect, 0xff1e2432);
        } else if is_sel {
            c.fill_rect_argb(item_rect, 0xff171b24);
        }
        if is_sel {
            c.fill_rect_argb([item_rect[0], item_rect[1] + 3, 2, item_rect[3] - 6], 0xff00_0000 | ACCENT);
        }
        let fg = if is_hot || is_sel { INK } else { SUBTEXT };
        c.text(label, [item_rect[0] + 12, item_rect[1], item_rect[2] - 20, item_rect[3]], 12, if is_sel { 700 } else { 400 }, fg, LINE);
    }

    // Minimal rectangular scrollbar thumb when list exceeds visible height.
    if d.items.len() > vis {
        let track_x = d.popup_rect[0] + d.popup_rect[2] - 4;
        let track_y = d.popup_rect[1] + DROP_PAD;
        let track_h = d.popup_rect[3] - DROP_PAD * 2;
        let thumb_h = ((track_h as f64 * vis as f64) / d.items.len() as f64).round().max(18.0) as i32;
        let max_s = d.max_scroll().max(1);
        let thumb_y = track_y + ((track_h - thumb_h) as f64 * d.scroll as f64 / max_s as f64).round() as i32;
        c.fill_rect_argb([track_x, thumb_y, 2, thumb_h], 0xff5a6375);
    }
}

fn draw(c: &Canvas, s: &State) {
    let a = assets();
    if s.tab == Tab::Play && a.background != 0 {
        c.image(a.background, [0, 0, WIDTH, HEIGHT]);
    } else {
        c.fill_rect_argb([0, 0, WIDTH, HEIGHT], 0xff00_0000 | STAGE_RGB);
    }

    match s.tab {
        Tab::Play => draw_play_hub(c, s, a),
        Tab::Settings => {
            draw_settings(c, s);
            draw_bottom_dock(c, s);
        }
        Tab::Profiles => {
            draw_profiles(c, s);
            draw_bottom_dock(c, s);
        }
    }

    draw_top_bar(c, s);

    if let Some(modal) = &s.override_modal {
        draw_override_modal(c, s, modal);
    }

    if let Some(modal) = &s.shader_pack_modal {
        draw_shader_pack_modal(c, modal);
    }

    if let Some(drop) = &s.open_dropdown {
        draw_dropdown_popup(c, drop);
    }

    // Crisp 1px outer border around the frameless window.
    c.stroke_round_argb([0, 0, WIDTH - 1, HEIGHT - 1], 0, 1.0, 0xff292d36);
}

fn paint(window: HWND) {
    let mut p = PAINTSTRUCT::default();
    // SAFETY: one off-screen painting of our window, blitted once to prevent flicker.
    unsafe {
        let dc = BeginPaint(window, &mut p);
        let (w, h) = (px(WIDTH), px(HEIGHT));
        let memory = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, w, h);
        let old = SelectObject(memory, bitmap);
        let night = CreateSolidBrush(colour(NIGHT_RGB));
        FillRect(memory, &RECT { left: 0, top: 0, right: w, bottom: h }, night);
        DeleteObject(night);
        SetBkMode(memory, TRANSPARENT as i32);
        let mut graphics = null_mut();
        if GdipCreateFromHDC(memory, &mut graphics) == Ok {
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
            let canvas = Canvas { graphics, dc: memory };
            with(|s| draw(&canvas, s));
            GdipDeleteGraphics(graphics);
        }
        BitBlt(dc, 0, 0, w, h, memory, 0, 0, SRCCOPY);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(window, &p);
    }
}

fn again(window: HWND) {
    // SAFETY: our window.
    unsafe { InvalidateRect(window, null(), 0) };
}

fn sync_edits(window: HWND, tab: Tab, sub: SettingsSub) {
    let (modal_open, editing_rect) = with(|s| {
        let modal_open = s.override_modal.is_some() || s.shader_pack_modal.is_some();
        let editing_rect = if !modal_open && tab == Tab::Settings && sub == SettingsSub::Overrides {
            s.override_editing.and_then(|row_i| {
                let vis_i = row_i.checked_sub(s.override_scroll)?;
                (vis_i < OV_VISIBLE_ROWS).then(|| override_val_rect(vis_i))
            })
        } else {
            None
        };
        (modal_open, editing_rect)
    })
    .unwrap_or((false, None));

    // SAFETY: child EDIT controls of our window; only shown on the active tab/cell/modal that hosts them.
    unsafe {
        let exe = GetDlgItem(window, EXE);
        if !exe.is_null() {
            ShowWindow(exe, if !modal_open && tab == Tab::Settings && sub == SettingsSub::Game { SW_SHOW } else { SW_HIDE });
        }
        let val_edit = GetDlgItem(window, OVERRIDE_VAL_EDIT);
        if !val_edit.is_null() {
            if let Some(vr) = editing_rect {
                MoveWindow(val_edit, px(vr[0] + 8), px(vr[1] + 6), px(vr[2] - 16), px(18), 1);
                ShowWindow(val_edit, SW_SHOW);
            } else {
                ShowWindow(val_edit, SW_HIDE);
            }
        }
        let search_edit = GetDlgItem(window, OVERRIDE_SEARCH_EDIT);
        if !search_edit.is_null() {
            if modal_open {
                MoveWindow(
                    search_edit,
                    px(MODAL_SEARCH_BOX[0] + 10),
                    px(MODAL_SEARCH_BOX[1] + 8),
                    px(MODAL_SEARCH_BOX[2] - 20),
                    px(18),
                    1,
                );
                ShowWindow(search_edit, SW_SHOW);
            } else {
                ShowWindow(search_edit, SW_HIDE);
            }
        }
    }
}

fn commit_override_edit(window: HWND) {
    let was_editing = with(|s| s.override_editing).flatten();
    let Some(row_i) = was_editing else {
        return;
    };
    let typed = text(window, OVERRIDE_VAL_EDIT).trim().replace([';', '\r', '\n'], " ");
    let changed = with(|s| {
        s.override_editing = None;
        if let Some((_, val)) = s.override_entries.get_mut(row_i) {
            let diff = *val != typed;
            *val = typed;
            s.choices.extra = overrides::format_extra(&s.override_entries);
            return diff;
        }
        false
    })
    .unwrap_or(false);
    if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
        sync_edits(window, tab, sub);
    }
    if changed {
        let _ = keep(&chosen(window));
        refresh_cache(window);
    }
    again(window);
}

fn begin_override_edit(window: HWND, row_i: usize) {
    commit_override_edit(window);
    let val = with(|s| {
        if row_i >= s.override_entries.len() {
            return None;
        }
        if row_i < s.override_scroll {
            s.override_scroll = row_i;
        } else if row_i >= s.override_scroll + OV_VISIBLE_ROWS {
            s.override_scroll = row_i + 1 - OV_VISIBLE_ROWS;
        }
        s.override_editing = Some(row_i);
        Some(s.override_entries[row_i].1.clone())
    })
    .flatten();
    let Some(val) = val else { return };
    set_text(window, OVERRIDE_VAL_EDIT, &val);
    if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
        sync_edits(window, tab, sub);
    }
    // SAFETY: focus inline value EDIT and select its text so the user can type immediately.
    unsafe {
        let edit = GetDlgItem(window, OVERRIDE_VAL_EDIT);
        if !edit.is_null() {
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
        }
    }
    again(window);
}

fn open_shader_pack_modal(
    window: HWND,
    first_launch: bool,
    available_update: Option<ShaderPackRelease>,
) {
    commit_override_edit(window);
    let installed_count = shader_pack::installed_count();
    let installed_tag = shader_pack::installed_version().map(|v| v.display_tag());
    with(|s| {
        s.open_dropdown = None;
        s.override_modal = None;
        s.shader_pack_modal = Some(ShaderPackModal {
            installed_count,
            installed_tag,
            available_update,
            first_launch,
            hot_close: false,
            hot_confirm: false,
            hot_cancel: false,
        });
    });
    if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
        sync_edits(window, tab, sub);
    }
    again(window);
}

fn close_shader_pack_modal(window: HWND, mark_dismissed: bool) {
    let mut should_save = false;
    let closed = with(|s| {
        let was = s.shader_pack_modal.take();
        if let Some(modal) = &was
            && mark_dismissed
        {
            if !s.choices.shader_pack_prompted {
                s.choices.shader_pack_prompted = true;
                should_save = true;
            }
            if let Some(rel) = &modal.available_update {
                let id = rel.version_id();
                if s.choices.shader_pack_dismissed != id {
                    s.choices.shader_pack_dismissed = id;
                    should_save = true;
                }
            }
        }
        was.is_some()
    })
    .unwrap_or(false);
    if should_save {
        let _ = keep(&chosen(window));
    }
    if closed {
        if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
            sync_edits(window, tab, sub);
        }
        again(window);
    }
}

fn start_shader_pack_install(window: HWND) {
    let release = with(|s| {
        s.shader_pack_modal
            .as_mut()
            .and_then(|m| m.available_update.take())
    })
    .flatten();
    close_shader_pack_modal(window, true);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    CANCELLED.store(false, Ordering::Release);
    let label = match &release {
        Some(r) => format!("正在下载优化着色器包 {}（约 77 MB）…", r.display_tag()),
        None => "正在下载优化着色器包（约 77 MB）…".to_owned(),
    };
    status(window, &label);
    again(window);
    let hwnd = window as usize;
    std::thread::spawn(move || {
        let res = shader_pack::download_and_install(hwnd as HWND, release)
            .map_err(|e| format!("{e:#}"));
        progress(hwnd as HWND, None);
        *SHADER_PACK_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        // SAFETY: posts completion back to our launcher window.
        unsafe { PostMessageW(hwnd as HWND, SHADER_PACK_DONE, 0, 0) };
    });
}

fn start_shader_pack_update_check(window: HWND) {
    if SHADER_PACK_CHECKING.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(installed) = shader_pack::installed_version() else {
        SHADER_PACK_CHECKING.store(false, Ordering::Release);
        return;
    };
    let dismissed = with(|s| s.choices.shader_pack_dismissed.clone()).unwrap_or_default();
    let hwnd = window as usize;
    std::thread::spawn(move || {
        let found = match shader_pack::fetch_latest_release() {
            Result::Ok(latest) => {
                if shader_pack::is_update_available(&installed, &latest)
                    && latest.version_id() != dismissed
                {
                    Some(latest)
                } else {
                    None
                }
            }
            Err(err) => {
                tracing::debug!(%err, "shader_pack: background update check skipped");
                None
            }
        };
        SHADER_PACK_CHECKING.store(false, Ordering::Release);
        if let Some(rel) = found {
            *SHADER_PACK_UPDATE_RESULT
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(rel);
            // SAFETY: notifies launcher window that a newer shader pack release is available.
            unsafe { PostMessageW(hwnd as HWND, SHADER_PACK_UPDATE, 0, 0) };
        }
    });
}

fn open_override_modal(window: HWND) {
    commit_override_edit(window);
    with(|s| {
        s.open_dropdown = None;
        s.override_hot = None;
        s.override_modal = Some(OverrideModal::default());
    });
    set_text(window, OVERRIDE_SEARCH_EDIT, "");
    if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
        sync_edits(window, tab, sub);
    }
    // SAFETY: focus modal search box immediately so the user can start typing.
    unsafe {
        let search = GetDlgItem(window, OVERRIDE_SEARCH_EDIT);
        if !search.is_null() {
            SetFocus(search);
        }
    }
    again(window);
}

fn close_override_modal(window: HWND) {
    let closed = with(|s| {
        let was = s.override_modal.take().is_some();
        if s.open_dropdown.as_ref().is_some_and(|d| d.what == What::OverrideCategory) {
            s.open_dropdown = None;
        }
        was
    })
    .unwrap_or(false);
    if closed {
        if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
            sync_edits(window, tab, sub);
        }
        // SAFETY: return focus to launcher window.
        unsafe { SetFocus(window) };
        again(window);
    }
}

fn add_override_entry(window: HWND, key: String, default_val: String) {
    close_override_modal(window);
    let idx = with(|s| {
        if let Some(pos) = s.override_entries.iter().position(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            pos
        } else {
            s.override_entries.push((key.clone(), default_val));
            s.choices.extra = overrides::format_extra(&s.override_entries);
            s.status = format!("已添加启动覆盖项：{key}");
            s.override_entries.len() - 1
        }
    });
    if let Some(row_i) = idx {
        let _ = keep(&chosen(window));
        refresh_cache(window);
        begin_override_edit(window, row_i);
    }
}

fn remove_override_entry(window: HWND, row_i: usize) {
    commit_override_edit(window);
    let removed = with(|s| {
        if row_i >= s.override_entries.len() {
            return None;
        }
        let (k, _) = s.override_entries.remove(row_i);
        let max_s = s.override_entries.len().saturating_sub(OV_VISIBLE_ROWS);
        s.override_scroll = s.override_scroll.min(max_s);
        s.override_hot = None;
        s.choices.extra = overrides::format_extra(&s.override_entries);
        s.status = format!("已移除启动覆盖项：{k}");
        Some(k)
    })
    .flatten();
    if removed.is_some() {
        let _ = keep(&chosen(window));
        refresh_cache(window);
        again(window);
    }
}

fn switch_tab(window: HWND, tab: Tab) {
    commit_override_edit(window);
    close_override_modal(window);
    let sub = with(|s| {
        if s.tab == tab {
            return None;
        }
        s.tab = tab;
        s.hot = None;
        s.hot_profile_row = None;
        s.override_hot = None;
        s.open_dropdown = None;
        if tab == Tab::Settings {
            s.selected = first_inspectable(s.settings_sub);
        }
        Some(s.settings_sub)
    })
    .flatten();
    if let Some(sub) = sub {
        sync_edits(window, tab, sub);
        // SAFETY: return focus to main window so Q/E/Enter/Esc keep working cleanly.
        unsafe { SetFocus(window) };
        again(window);
    }
}

fn switch_settings_sub(window: HWND, sub: SettingsSub) {
    commit_override_edit(window);
    close_override_modal(window);
    let changed = with(|s| {
        if s.tab == Tab::Settings && s.settings_sub == sub {
            return false;
        }
        s.tab = Tab::Settings;
        s.settings_sub = sub;
        s.hot = None;
        s.override_hot = None;
        s.open_dropdown = None;
        s.selected = first_inspectable(sub);
        true
    })
    .unwrap_or(false);
    if changed {
        sync_edits(window, Tab::Settings, sub);
        // SAFETY: keep keyboard shortcuts active.
        unsafe { SetFocus(window) };
        again(window);
    }
}

fn text(window: HWND, id: i32) -> String {
    let mut buffer = vec![0u16; 4096];
    // SAFETY: a control of our window, and the buffer's length.
    let n = unsafe { GetWindowTextW(GetDlgItem(window, id), buffer.as_mut_ptr(), buffer.len() as i32) };
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}

fn set_text(window: HWND, id: i32, text: &str) {
    SYNCING_EDIT.store(true, Ordering::Release);
    // SAFETY: a control of our window, a NUL-terminated text.
    unsafe { SetWindowTextW(GetDlgItem(window, id), wide(text).as_ptr()) };
    SYNCING_EDIT.store(false, Ordering::Release);
}

pub(super) fn status(window: HWND, text: &str) {
    with(|s| s.status = text.to_owned());
    again(window);
}

pub(super) fn progress(window: HWND, p: Option<Progress>) {
    with(|s| s.progress = p);
    again(window);
}

pub(super) fn cache_updated(window: HWND, health: CacheHealth) {
    with(|s| s.cache = health);
    again(window);
}

fn refresh_cache(window: HWND) {
    with(|s| s.cache = CacheHealth::Checking);
    again(window);
    probe_cache(window, chosen(window));
}

pub(super) fn say(window: HWND, text: &str) {
    // SAFETY: NUL-terminated texts.
    unsafe { MessageBoxW(window, wide(text).as_ptr(), wide("ReVIctory").as_ptr(), MB_OK | MB_ICONWARNING) };
}

pub(super) fn hide(window: HWND) {
    // SAFETY: our window.
    unsafe { ShowWindow(window, SW_HIDE) };
}

pub(super) fn done(window: HWND, code: u32, job: Job) {
    // SAFETY: a message to our window (gone: not delivered).
    unsafe { PostMessageW(window, DONE, code as WPARAM, job as LPARAM) };
}

fn chosen(window: HWND) -> Choices {
    let exe = text(window, EXE);
    let editing_val = with(|s| s.override_editing).flatten().map(|i| (i, text(window, OVERRIDE_VAL_EDIT)));
    with(|s| {
        s.choices.exe = exe.trim().trim_matches('"').to_owned();
        if let Some((row_i, v)) = editing_val
            && let Some((_, slot)) = s.override_entries.get_mut(row_i)
        {
            *slot = v.trim().replace([';', '\r', '\n'], " ");
        }
        s.choices.extra = overrides::format_extra(&s.override_entries);
        s.choices.clone()
    })
    .unwrap_or_default()
}

fn show(window: HWND, c: Choices) {
    set_text(window, EXE, &c.exe);
    let entries = overrides::parse_extra(&c.extra);
    with(|s| {
        s.override_entries = entries;
        s.override_scroll = 0;
        s.override_editing = None;
        s.override_hot = None;
        s.override_modal = None;
        s.choices = c;
    });
    if let Some((tab, sub)) = with(|s| (s.tab, s.settings_sub)) {
        sync_edits(window, tab, sub);
    }
    again(window);
}

fn browse(window: HWND) {
    let mut file = vec![0u16; 1024];
    let filter = wide(&format!("The game ({TITLE})\0{TITLE}\0Programs\0*.exe\0"));
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: window,
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: a filled description whose buffers outlive the call.
    if unsafe { GetOpenFileNameW(&mut dialog) } != 0 {
        let n = file.iter().position(|&c| c == 0).unwrap_or(0);
        let picked = String::from_utf16_lossy(&file[..n]);
        set_text(window, EXE, &picked);
        with(|s| {
            s.choices.exe = picked;
            if s.status.starts_with("选择游戏") {
                s.status = "就绪。".to_owned();
            }
        });
        refresh_profiles(window);
        refresh_cache(window);
        again(window);
    }
}

/// The visible widget at `(x, y)` (96-DPI logical coordinates) for `s`.
fn under(s: &State, x: i32, y: i32) -> Option<usize> {
    WIDGETS.iter().position(|w| {
        if !widget_visible(w, s) {
            return false;
        }
        let r = widget_rect(w, s);
        (r[0]..r[0] + r[2]).contains(&x) && (r[1]..r[1] + r[3]).contains(&y)
    })
}

fn open_pagefile_helper(window: HWND) {
    let info = with(|s| {
        s.pagefile = pagefile::probe();
        s.pagefile.clone()
    });
    let Some(info) = info else { return };
    let msg = pagefile::assist(window, &info);
    let refreshed = pagefile::probe();
    with(|s| {
        s.pagefile = refreshed;
        if let Some(m) = msg {
            s.status = m;
        }
    });
    again(window);
}

fn start_agility_install(window: HWND) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    status(
        window,
        &format!("正在下载 D3D12 Agility SDK {}（约 34 MB）…", agility::SDK_VERSION),
    );
    let hwnd = window as usize;
    std::thread::spawn(move || {
        let res = agility::download_and_install();
        *AGILITY_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
        // SAFETY: posts completion back to our launcher window.
        unsafe { PostMessageW(hwnd as HWND, AGILITY_DONE, 0, 0) };
    });
}

fn apply_dropdown_choice(window: HWND, what: What, idx: usize) {
    if what == What::OverrideCategory {
        with(|s| {
            s.open_dropdown = None;
            if let Some(modal) = &mut s.override_modal {
                modal.category = idx.min(overrides::CATEGORIES.len() - 1);
                modal.scroll = 0;
                modal.hot_row = None;
            }
        });
        again(window);
        return;
    }
    let save_now = with(|s| {
        choose_for(what, idx, &mut s.choices, &s.profiles);
        s.open_dropdown = None;
        if what == What::HomeProfile {
            let active = if profiles::is_default_name(&s.choices.save_profile) {
                "默认".to_owned()
            } else {
                profiles::display_name(&s.choices.save_profile)
            };
            s.status = format!("当前存档配置档：{active}");
            Some(s.choices.clone())
        } else {
            None
        }
    })
    .flatten();
    if let Some(c) = save_now {
        let _ = keep(&c);
    }
    again(window);
}

fn pressed(window: HWND, n: usize, back: bool) {
    let w = &WIDGETS[n];
    if !with(|s| usable(w.what, &s.choices, s.cache, s.progress.is_some())).unwrap_or(false) {
        return;
    }
    match w.kind {
        Kind::Tab => {
            if let Some(tab) = tab_of(w.what) {
                switch_tab(window, tab);
            }
            return;
        }
        Kind::SubTab => {
            if let Some(sub) = sub_of(w.what) {
                switch_settings_sub(window, sub);
            }
            return;
        }
        Kind::GpuPill => {
            let switched = with(|s| {
                s.open_dropdown = None;
                if s.gpus.len() < 2 {
                    return None;
                }
                let cur = s
                    .gpu
                    .as_ref()
                    .and_then(|g| {
                        s.gpus
                            .iter()
                            .position(|a| a.name == g.name && a.vendor_id == g.vendor_id && a.device_id == g.device_id)
                    })
                    .unwrap_or(0);
                let len = s.gpus.len();
                let next_i = if back { (cur + len - 1) % len } else { (cur + 1) % len };
                let next = s.gpus[next_i].clone();
                s.gpu = Some(next.clone());
                s.choices.adapter = next.name.clone();
                s.choices.apply_vendor_defaults(next.vendor);
                let vram_gb = (next.vram_mb + 512) / 1024;
                s.status = if vram_gb > 0 {
                    format!("已选择显卡：{}（{vram_gb} GB）\u{2014} 已应用厂商默认设置。", next.name)
                } else {
                    format!("已选择显卡：{} \u{2014} 已应用厂商默认设置。", next.name)
                };
                Some(s.choices.clone())
            })
            .flatten();
            if let Some(c) = switched {
                let _ = keep(&c);
                refresh_cache(window);
                again(window);
            }
            return;
        }
        Kind::WinBtn => {
            // SAFETY: our own window.
            unsafe {
                match w.what {
                    What::Minimize => {
                        ShowWindow(window, SW_MINIMIZE);
                    }
                    What::Close => {
                        PostMessageW(window, WM_CLOSE, 0, 0);
                    }
                    _ => {}
                }
            }
            return;
        }
        Kind::HomeCardLink => {
            switch_tab(window, Tab::Profiles);
            return;
        }
        Kind::HomeCard => {
            match w.what {
                What::HomeDisplayCard => switch_settings_sub(window, SettingsSub::Display),
                What::HomeHealthCard => {
                    let missing = with(|s| !Path::new(&s.choices.exe).is_file()).unwrap_or(false);
                    if missing {
                        browse(window);
                    } else if with(|s| matches!(s.cache, CacheHealth::Warm(_)) && s.pagefile.needs_attention()).unwrap_or(false) {
                        open_pagefile_helper(window);
                    } else {
                        switch_settings_sub(window, SettingsSub::Engine);
                    }
                }
                _ => {}
            }
            return;
        }
        Kind::BottomLink => {
            if with(|s| s.progress.is_some()).unwrap_or(false) {
                return;
            }
            let missing = with(|s| !Path::new(&s.choices.exe).is_file()).unwrap_or(false);
            if missing {
                browse(window);
            } else if with(|s| matches!(s.cache, CacheHealth::Warm(_)) && s.pagefile.needs_attention()).unwrap_or(false) {
                open_pagefile_helper(window);
            } else {
                switch_settings_sub(window, SettingsSub::Engine);
            }
            return;
        }
        Kind::Dropdown | Kind::CompactDropdown => {
            if back {
                // Right-click quick-steps backward.
                let next_idx = with(|s| {
                    let (all, at) = values_for(w.what, &s.choices, &s.profiles);
                    let len = all.len().max(1);
                    (at + len - 1) % len
                })
                .unwrap_or(0);
                apply_dropdown_choice(window, w.what, next_idx);
                return;
            }
            with(|s| {
                s.selected = Some(n);
                if s.open_dropdown.as_ref().is_some_and(|d| d.what == w.what) {
                    s.open_dropdown = None;
                } else {
                    s.open_dropdown = build_dropdown(w, s);
                }
            });
            again(window);
            return;
        }
        Kind::Switch => {
            with(|s| {
                s.selected = Some(n);
                s.open_dropdown = None;
                if let Some(b) = switch_of(w.what, &mut s.choices) {
                    *b = !*b;
                }
                if w.what == What::LogStats && s.choices.log_stats {
                    s.choices.log = true;
                }
            });
            if matches!(w.what, What::Fast | What::GpuOpt) {
                refresh_cache(window);
            }
        }
        Kind::Button => {
            with(|s| s.open_dropdown = None);
            act(window, w.what);
        }
    }
    again(window);
}

fn open_folder_in_explorer(window: HWND, dir: &Path, label: &str) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        say(window, &format!("无法创建{label}文件夹 {}：{e:#}", dir.display()));
        return;
    }
    let path = dir.to_string_lossy().replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let verb = wide("open");
    let target = wide(path);
    // SAFETY: STA COM init + standard Win32 ShellExecuteW on an existing directory.
    let rc = unsafe {
        let _ = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        ShellExecuteW(window, verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize
    };
    if rc > 32 {
        status(window, &format!("已打开{label}文件夹：{path}"));
        return;
    }
    match std::process::Command::new("explorer.exe").arg(path).spawn() {
        Result::Ok(_) => status(window, &format!("已打开{label}文件夹：{path}")),
        Err(e) => say(window, &format!("无法打开{label}文件夹（{path}）：ShellExecuteW={rc}，explorer={e}")),
    }
}

/// "The game has ended." with the last run's fps summary read back from its
/// play log, when "Write a log" was on and the log has windows of play.
fn ended_with_summary() -> String {
    let summary = home()
        .ok()
        .and_then(|h| super::last_run::newest_play_log(&h.join("logs")))
        .and_then(|log| super::last_run::summarize_file(&log))
        // Fewer windows (about a minute of play) are too little to judge by.
        .filter(|s| s.windows >= 12);
    match summary {
        Some(s) => format!("游戏已结束。{}", s.line()),
        None => "游戏已结束。".to_owned(),
    }
}

fn open_logs_folder(window: HWND) {
    let logs = match home() {
        Result::Ok(h) => h.join("日志"),
        Err(e) => {
            say(window, &format!("找不到日志文件夹：{e:#}"));
            return;
        }
    };
    open_folder_in_explorer(window, &logs, "日志");
}

fn refresh_profiles(window: HWND) {
    let exe = with(|s| s.choices.exe.clone()).unwrap_or_default();
    let (title_dir, list) = load_save_profiles(&exe);
    with(|s| {
        s.title_data_dir = title_dir;
        if !profiles::is_default_name(&s.choices.save_profile)
            && !list.iter().any(|p| p.name.eq_ignore_ascii_case(&s.choices.save_profile))
        {
            s.choices.save_profile.clear();
        }
        s.profiles = list;
        let max_s = s.profiles.len().saturating_sub(PROF_VISIBLE_ROWS);
        s.profile_scroll = s.profile_scroll.min(max_s);
    });
    again(window);
}

fn require_title_data_dir(window: HWND) -> Option<PathBuf> {
    refresh_profiles(window);
    let dir = with(|s| s.title_data_dir.clone()).flatten();
    if dir.is_none() {
        say(
            window,
            &format!("请先定位 {TITLE}，ReVIctory 才能知道要管理哪个游戏的存档文件夹。"),
        );
    }
    dir
}

fn create_save_profile(window: HWND, duplicate: bool) {
    let Some(title_dir) = require_title_data_dir(window) else { return };
    let (existing, active_name) = with(|s| {
        let names = s.profiles.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        let active = profiles::display_name(&s.choices.save_profile);
        (names, active)
    })
    .unwrap_or_else(|| (Vec::new(), profiles::DEFAULT_NAME.to_owned()));

    let (title, subtitle, initial, copy_label, copy_default) = if duplicate {
        let suggested = {
            let base = if active_name.len() + 5 <= profiles::MAX_NAME_LEN {
                format!("{active_name} Copy")
            } else {
                "配置档副本".to_owned()
            };
            if existing.iter().any(|p| p.eq_ignore_ascii_case(&base)) {
                String::new()
            } else {
                base
            }
        };
        (
            "复制存档配置档",
            format!("把“{active_name}”的全部存档复制到新配置档："),
            suggested,
            None,
            true,
        )
    } else {
        (
            "新建存档配置档",
            "创建独立存档配置档（默认档存档保持不变）：".to_owned(),
            String::new(),
            Some(format!("复制当前存档（来自“{active_name}”）")),
            false,
        )
    };

    let Some(res) = profile_dialog::prompt(
        window,
        title,
        &subtitle,
        &initial,
        existing,
        copy_label.as_deref(),
        copy_default,
        "创建",
    ) else {
        return;
    };

    let copy_from = (duplicate || res.copy_current).then_some(active_name.as_str());
    match profiles::create(&title_dir, &res.name, copy_from) {
        Result::Ok(created) => {
            let saved = with(|s| {
                s.choices.save_profile = created.name.clone();
                s.status = if copy_from.is_some() {
                    format!("已创建“{}”（复制自“{active_name}”）。", created.name)
                } else {
                    format!("已创建空存档配置档“{}”。", created.name)
                };
                s.choices.clone()
            });
            refresh_profiles(window);
            if let Some(c) = saved {
                let _ = keep(&c);
            }
        }
        Err(e) => say(window, &e),
    }
}

fn rename_save_profile(window: HWND) {
    let Some(title_dir) = require_title_data_dir(window) else { return };
    let (active_name, existing) = with(|s| {
        let active = profiles::display_name(&s.choices.save_profile);
        let others: Vec<String> = s
            .profiles
            .iter()
            .filter(|p| !p.name.eq_ignore_ascii_case(&active))
            .map(|p| p.name.clone())
            .collect();
        (active, others)
    })
    .unwrap_or_else(|| (profiles::DEFAULT_NAME.to_owned(), Vec::new()));

    if profiles::is_default_name(&active_name) {
        say(window, "默认配置档受保护，无法重命名。");
        return;
    }

    let subtitle = format!("输入存档配置档“{active_name}”的新名称：");
    let Some(res) = profile_dialog::prompt(
        window,
        "重命名存档配置档",
        &subtitle,
        &active_name,
        existing,
        None,
        false,
        "重命名",
    ) else {
        return;
    };

    if res.name == active_name {
        return;
    }

    match profiles::rename(&title_dir, &active_name, &res.name) {
        Result::Ok(renamed) => {
            let saved = with(|s| {
                s.choices.save_profile = renamed.name.clone();
                s.status = format!("已将存档配置档“{active_name}”重命名为“{}”。", renamed.name);
                s.choices.clone()
            });
            refresh_profiles(window);
            if let Some(c) = saved {
                let _ = keep(&c);
            }
        }
        Err(e) => say(window, &e),
    }
}

fn delete_save_profile(window: HWND) {
    let Some(title_dir) = require_title_data_dir(window) else { return };
    let (active_name, detail) = with(|s| {
        let name = profiles::display_name(&s.choices.save_profile);
        let detail = active_profile(&s.choices, &s.profiles).map(|p| {
            if p.files == 0 {
                "空".to_owned()
            } else {
                format!("{}，{} 个文件", profiles::format_size(p.bytes), p.files)
            }
        });
        (name, detail.unwrap_or_default())
    })
    .unwrap_or_else(|| (profiles::DEFAULT_NAME.to_owned(), String::new()));

    if profiles::is_default_name(&active_name) {
        say(window, "默认配置档受保护，无法删除。");
        return;
    }

    let prompt = format!(
        "确定永久删除存档配置档“{active_name}”（{detail}）吗？\n\n\
         默认存档及其它配置档不会受到影响。"
    );
    // SAFETY: standard Win32 Yes/No confirmation box over our window.
    let answer = unsafe {
        MessageBoxW(
            window,
            wide(&prompt).as_ptr(),
            wide("删除存档配置档").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    if answer != IDYES {
        return;
    }

    match profiles::delete(&title_dir, &active_name) {
        Result::Ok(()) => {
            let saved = with(|s| {
                s.choices.save_profile.clear();
                s.status = format!("已删除存档配置档“{active_name}”，已切换到默认档。");
                s.choices.clone()
            });
            refresh_profiles(window);
            if let Some(c) = saved {
                let _ = keep(&c);
            }
        }
        Err(e) => say(window, &e),
    }
}

fn open_profile_folder(window: HWND) {
    let Some(title_dir) = require_title_data_dir(window) else { return };
    let active = with(|s| s.choices.save_profile.clone()).unwrap_or_default();
    let dir = profiles::saves_dir_for(&title_dir, &active);
    let label = format!("{} 存档配置档", profiles::display_name(&active));
    open_folder_in_explorer(window, &dir, &label);
}

/// Deletes the rebuilt-on-demand caches (`shaders`, `pipelines`, `images`) on a
/// background worker thread; saves, settings and profiles are untouched.
fn clear_caches(window: HWND) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    status(window, "正在清理缓存…");
    again(window);
    let hwnd = window as usize;
    std::thread::spawn(move || {
        let report = clear_caches_worker();
        *CACHE_CLEAR_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(report);
        // SAFETY: posting our completion message back to our own launcher window.
        unsafe { PostMessageW(hwnd as HWND, CACHE_CLEAR_DONE, 0, 0) };
    });
}

fn clear_caches_worker() -> CacheClearReport {
    let cfg = match victory_core::Config::load() {
        Result::Ok(cfg) => cfg,
        Result::Err(error) => {
            return CacheClearReport {
                freed_bytes: 0,
                failed: Vec::new(),
                config_error: Some(format!("{error:#}")),
            };
        }
    };
    let mut freed_bytes = 0u64;
    let mut failed = Vec::new();
    for sub in ["shaders", "pipelines", "images"] {
        let dir = cfg.cache_dir.join(sub);
        if let Result::Err(error) = victory_core::ensure_outside_repo(&dir) {
            tracing::warn!(%error, sub, "refusing to clear cache folder inside repo");
            failed.push(sub);
            continue;
        }
        if !dir.exists() {
            continue;
        }
        let before = tree_bytes(&dir);
        match std::fs::remove_dir_all(&dir) {
            Result::Ok(()) => freed_bytes = freed_bytes.saturating_add(before),
            Result::Err(error) => {
                tracing::warn!(%error, sub, "cache folder not fully removed");
                let after = tree_bytes(&dir);
                freed_bytes = freed_bytes.saturating_add(before.saturating_sub(after));
                failed.push(sub);
            }
        }
    }
    CacheClearReport { freed_bytes, failed, config_error: None }
}

/// Bytes of every file under `dir`.
fn tree_bytes(dir: &Path) -> u64 {
    let Result::Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Result::Ok(kind) if kind.is_dir() => total += tree_bytes(&path),
            Result::Ok(kind) if kind.is_file() => total += entry.metadata().map(|meta| meta.len()).unwrap_or(0),
            _ => {}
        }
    }
    total
}

/// Extracts a plain JSON string property (`"name":"value"` or `"name": "value"`).
fn json_string_field(text: &str, name: &str) -> Option<String> {
    let key = format!("\"{name}\"");
    let mut rest = text;
    while let Some(pos) = rest.find(&key) {
        let after_key = &rest[pos + key.len()..];
        let trimmed = after_key.trim_start();
        if let Some(after_colon) = trimmed.strip_prefix(':') {
            let value_start = after_colon.trim_start();
            if let Some(inner) = value_start.strip_prefix('"') {
                return inner.split('"').next().map(str::to_owned);
            }
        }
        rest = after_key;
    }
    None
}

/// Ensures any release URL passed to `ShellExecuteW` stays on this repo's
/// HTTPS GitHub releases path without whitespace or control characters.
fn safe_release_url(url: &str) -> String {
    if url.starts_with(RELEASES_PREFIX)
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        url.to_owned()
    } else {
        RELEASES_FALLBACK.to_owned()
    }
}

/// `GET` the newest release: `(tag, release page)`.
fn latest_release() -> Result<(String, String), String> {
    use windows_sys::Win32::Networking::WinHttp::*;
    // SAFETY: handles are checked before use, buffers are sized accurately, and every string is NUL-terminated.
    unsafe {
        let agent = wide("ReVIctory");
        let session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
        if session.is_null() {
            return Result::Err(std::io::Error::last_os_error().to_string());
        }
        WinHttpSetTimeouts(session, 5_000, 5_000, 10_000, 10_000);
        let host = wide("api.github.com");
        let connect = WinHttpConnect(session, host.as_ptr(), 443, 0);
        if connect.is_null() {
            let err = std::io::Error::last_os_error().to_string();
            WinHttpCloseHandle(session);
            return Result::Err(err);
        }
        let verb = wide("GET");
        let path = wide("/repos/ReTerryDavis/ReVIctory/releases/latest");
        let request = WinHttpOpenRequest(connect, verb.as_ptr(), path.as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
        if request.is_null() {
            let err = std::io::Error::last_os_error().to_string();
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Result::Err(err);
        }
        let answer = (|| {
            if WinHttpSendRequest(request, null(), 0, null(), 0, 0, 0) == 0 {
                return Result::Err(std::io::Error::last_os_error().to_string());
            }
            if WinHttpReceiveResponse(request, null_mut()) == 0 {
                return Result::Err(std::io::Error::last_os_error().to_string());
            }
            let mut status_code = 0u32;
            let mut status_len = size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status_code as *mut u32).cast(),
                &mut status_len,
                null_mut(),
            ) == 0
            {
                return Result::Err(std::io::Error::last_os_error().to_string());
            }
            if status_code != 200 {
                return Result::Err(format!("GitHub 返回 HTTP {status_code}"));
            }
            let mut body: Vec<u8> = Vec::new();
            loop {
                let mut available = 0u32;
                if WinHttpQueryDataAvailable(request, &mut available) == 0 {
                    return Result::Err(std::io::Error::last_os_error().to_string());
                }
                if available == 0 {
                    break;
                }
                let remaining = MAX_RELEASE_BODY_BYTES.saturating_sub(body.len());
                if remaining == 0 {
                    break;
                }
                let to_read = (available as usize).min(remaining);
                let mut chunk = vec![0u8; to_read];
                let mut read = 0u32;
                if WinHttpReadData(request, chunk.as_mut_ptr().cast(), to_read as u32, &mut read) == 0 {
                    return Result::Err(std::io::Error::last_os_error().to_string());
                }
                if read == 0 {
                    break;
                }
                chunk.truncate(read as usize);
                body.extend_from_slice(&chunk);
            }
            let text = String::from_utf8_lossy(&body);
            match (json_string_field(&text, "tag_name"), json_string_field(&text, "html_url")) {
                (Some(tag), Some(url)) if !tag.is_empty() => Result::Ok((tag, safe_release_url(&url))),
                _ => Result::Err("发布页面返回内容缺少版本号或链接".to_owned()),
            }
        })();
        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        answer
    }
}

/// Parses a semver-like version string into `(normalized_core_parts, prerelease)`.
fn parse_version(version: &str) -> Option<(Vec<u32>, Option<&str>)> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next()?;
    let (core, prerelease) = match without_build.split_once('-') {
        Some((c, pre)) if !pre.is_empty() => (c, Some(pre)),
        Some((c, _)) => (c, None),
        None => (without_build, None),
    };
    let mut parts = Vec::new();
    for seg in core.split('.') {
        if seg.is_empty() {
            return None;
        }
        parts.push(seg.parse::<u32>().ok()?);
    }
    if parts.is_empty() {
        return None;
    }
    while parts.len() > 1 && parts.last() == Some(&0) {
        parts.pop();
    }
    Some((parts, prerelease))
}

/// Whether `tag` ("v0.5.1") is a newer version than `current` ("0.5.0").
fn newer_release(tag: &str, current: &str) -> bool {
    let (Some((tag_core, tag_pre)), Some((cur_core, cur_pre))) =
        (parse_version(tag), parse_version(current))
    else {
        return false;
    };
    if tag_core != cur_core {
        return tag_core > cur_core;
    }
    match (tag_pre, cur_pre) {
        (None, Some(_)) => true,
        (Some(_), None) | (None, None) => false,
        (Some(a), Some(b)) => a > b,
    }
}

/// Asks GitHub for the newest release on a worker thread, then marshals the
/// result back onto the UI thread (`UPDATE_DONE`) to display dialogs safely.
fn check_updates(window: HWND) {
    if UPDATE_CHECKING.swap(true, Ordering::AcqRel) {
        return;
    }
    status(window, "正在检查 GitHub 更新…");
    again(window);
    let hwnd = window as usize;
    std::thread::spawn(move || {
        let result = latest_release();
        *UPDATE_RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
        // SAFETY: posting our completion message back to our own launcher window.
        unsafe { PostMessageW(hwnd as HWND, UPDATE_DONE, 0, 0) };
    });
}
fn act(window: HWND, what: What) {
    let jobs = match what {
        What::Browse => return browse(window),
        What::ProfileNew => {
            create_save_profile(window, false);
            return;
        }
        What::ProfileDuplicate => {
            create_save_profile(window, true);
            return;
        }
        What::ProfileRename => {
            rename_save_profile(window);
            return;
        }
        What::ProfileDelete => {
            delete_save_profile(window);
            return;
        }
        What::ProfileFolder => {
            open_profile_folder(window);
            return;
        }
        What::AdvancedToggle => {
            with(|s| s.advanced_engine = !s.advanced_engine);
            again(window);
            return;
        }
        What::PresetFast => {
            with(|s| {
                let c = &mut s.choices;
                (c.fast, c.stream, c.soft, c.gpu_opt) = (true, true, true, true);
                s.status = "已应用“快速（推荐）”渲染器预设。".to_owned();
            });
            refresh_cache(window);
            return;
        }
        What::Defaults => {
            let cur = chosen(window);
            let vendor = with(|s| s.gpu.as_ref().map(|g| g.vendor)).flatten();
            show(
                window,
                Choices {
                    exe: cur.exe,
                    adapter: cur.adapter,
                    save_profile: cur.save_profile,
                    prompts: cur.prompts,
                    shader_pack_prompted: cur.shader_pack_prompted,
                    shader_pack_dismissed: cur.shader_pack_dismissed,
                    ..Choices::default_for(vendor)
                },
            );
            refresh_cache(window);
            return;
        }
        What::Safe => {
            with(|s| {
                let c = &mut s.choices;
                (c.fast, c.stream, c.soft, c.gpu_opt, c.pc_quality, c.performance_mode, c.inplace) =
                    (false, false, false, false, false, false, 0);
                s.status = "已应用安全模式预设。".to_owned();
            });
            refresh_cache(window);
            return;
        }
        What::ToolsLogs => {
            open_logs_folder(window);
            return;
        }
        What::ToolsPagefile => {
            open_pagefile_helper(window);
            return;
        }
        What::ClearCaches => {
            if BUSY.load(Ordering::Acquire) {
                return;
            }
            // SAFETY: standard Win32 Yes/No confirmation box over our window.
            let go = unsafe {
                MessageBoxW(
                    window,
                    wide("确定删除已翻译着色器、已编译管线和缓存图片吗？\n\n存档、设置和配置档会保留。下次启动会重新翻译着色器并编译管线，可能需要数分钟。").as_ptr(),
                    wide("ReVIctory - 清理缓存").as_ptr(),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                )
            } == IDYES;
            if !go {
                return;
            }
            clear_caches(window);
            return;
        }
        What::CheckUpdates => {
            check_updates(window);
            return;
        }
        What::OverrideAdd => {
            open_override_modal(window);
            return;
        }
        What::OverrideClearAll => {
            commit_override_edit(window);
            let had = with(|s| {
                let any = !s.override_entries.is_empty();
                s.override_entries.clear();
                s.override_scroll = 0;
                s.override_hot = None;
                s.choices.extra.clear();
                if any {
                    s.status = "已清除全部启动覆盖项。".to_owned();
                }
                any
            })
            .unwrap_or(false);
            if had {
                let _ = keep(&chosen(window));
                refresh_cache(window);
                again(window);
            }
            return;
        }
        What::Shaders => vec![Job::Shaders],
        What::WarmAll => vec![Job::WarmAll],
        What::ShaderPack => {
            if !BUSY.load(Ordering::Acquire) {
                open_shader_pack_modal(window, false, None);
            }
            return;
        }
        w if is_play(w) && with(|s| s.progress.is_some()).unwrap_or(false) => {
            cancel();
            status(window, "正在取消…");
            return;
        }
        w if is_play(w) => {
            let exe_ok = with(|s| Path::new(&s.choices.exe).is_file()).unwrap_or(false);
            if !exe_ok {
                browse(window);
                return;
            }
            let (cache, prepare) = with(|s| (s.cache, s.choices.prepare)).unwrap_or((CacheHealth::Checking, false));
            match cache {
                CacheHealth::Checking => return,
                CacheHealth::Cold | CacheHealth::NeedsWork(_) => warm_jobs_for(cache),
                CacheHealth::Warm(_) if prepare => vec![Job::Shaders, Job::WarmAll, Job::Play],
                CacheHealth::Warm(_) => vec![Job::Play],
            }
        }
        _ => return,
    };
    let c = chosen(window);
    if !Path::new(&c.exe).is_file() {
        return say(window, &format!("请先选择游戏的 {TITLE}（或把本程序放进它的文件夹）。"));
    }
    if let Err(e) = keep(&c) {
        say(window, &format!("设置无法保存：{e:#}"));
    }
    if jobs.iter().any(|j| matches!(j, Job::WarmAll | Job::Play)) && agility::needs_install() {
        match agility::prompt_before_launch(window) {
            PromptChoice::Install => {
                start_agility_install(window);
                return;
            }
            PromptChoice::SkipAndLaunch => {}
            PromptChoice::Cancel => return,
        }
    }
    start(window, jobs, c);
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let place = || {
        let dpi = DPI.load(Ordering::Relaxed) as i32;
        let [x, y] = [l & 0xffff, l >> 16 & 0xffff].map(|v| i32::from(v as u16 as i16) * 96 / dpi);
        (x, y)
    };
    match message {
        WM_PAINT => {
            paint(window);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let (x, y) = place();
            let changed = with(|s| {
                if let Some(drop) = &mut s.open_dropdown {
                    let next_hot = drop.item_at(x, y);
                    let diff = drop.hot_item != next_hot;
                    drop.hot_item = next_hot;
                    return diff;
                }
                if let Some(modal) = &mut s.shader_pack_modal {
                    let hit = |r: [i32; 4]| (r[0]..r[0] + r[2]).contains(&x) && (r[1]..r[1] + r[3]).contains(&y);
                    let next_close = hit(SP_CLOSE_RECT);
                    let next_confirm = hit(SP_CONFIRM_RECT);
                    let next_cancel = hit(SP_CANCEL_RECT);
                    let diff = modal.hot_close != next_close
                        || modal.hot_confirm != next_confirm
                        || modal.hot_cancel != next_cancel;
                    modal.hot_close = next_close;
                    modal.hot_confirm = next_confirm;
                    modal.hot_cancel = next_cancel;
                    return diff;
                }
                if let Some(modal) = &mut s.override_modal {
                    let total = modal.rows().len();
                    let next_row = modal.row_at(x, y, total);
                    let next_close = (MODAL_CLOSE_RECT[0]..MODAL_CLOSE_RECT[0] + MODAL_CLOSE_RECT[2]).contains(&x)
                        && (MODAL_CLOSE_RECT[1]..MODAL_CLOSE_RECT[1] + MODAL_CLOSE_RECT[3]).contains(&y);
                    let next_cat = (MODAL_CAT_BOX[0]..MODAL_CAT_BOX[0] + MODAL_CAT_BOX[2]).contains(&x)
                        && (MODAL_CAT_BOX[1]..MODAL_CAT_BOX[1] + MODAL_CAT_BOX[3]).contains(&y);
                    let diff = modal.hot_row != next_row || modal.hot_close != next_close || modal.hot_cat != next_cat;
                    modal.hot_row = next_row;
                    modal.hot_close = next_close;
                    modal.hot_cat = next_cat;
                    return diff;
                }
                let now = under(s, x, y);
                let prev = std::mem::replace(&mut s.hot, now);
                if let Some(i) = now
                    && WIDGETS[i].scope == Scope::Settings(s.settings_sub)
                    && matches!(WIDGETS[i].kind, Kind::Dropdown | Kind::Switch | Kind::Button)
                {
                    s.selected = Some(i);
                }
                let prof_hot = profile_row_at(s, x, y);
                let prev_prof = std::mem::replace(&mut s.hot_profile_row, prof_hot);
                let ov_hot = override_hit_at(s, x, y);
                let prev_ov = std::mem::replace(&mut s.override_hot, ov_hot);
                prev != now || prev_prof != prof_hot || prev_ov != ov_hot
            })
            .unwrap_or(false);
            if changed {
                again(window);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: a filled description of our window.
            unsafe { TrackMouseEvent(&mut track) };
            0
        }
        MOUSE_LEAVE => {
            with(|s| {
                s.hot = None;
                s.hot_profile_row = None;
                s.override_hot = None;
                if let Some(modal) = &mut s.override_modal {
                    modal.hot_row = None;
                    modal.hot_close = false;
                    modal.hot_cat = false;
                }
                if let Some(modal) = &mut s.shader_pack_modal {
                    modal.hot_close = false;
                    modal.hot_confirm = false;
                    modal.hot_cancel = false;
                }
                if let Some(drop) = &mut s.open_dropdown {
                    drop.hot_item = None;
                }
            });
            again(window);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((w >> 16) as u16 as i16) as i32;
            let step: i32 = if delta > 0 { -1 } else { 1 };
            let mut scrolled_overrides = false;
            let changed = with(|s| {
                if let Some(drop) = &mut s.open_dropdown {
                    let max_s = drop.max_scroll();
                    if max_s == 0 {
                        return false;
                    }
                    let next = (drop.scroll as i32 + step).clamp(0, max_s as i32) as usize;
                    let diff = next != drop.scroll;
                    drop.scroll = next;
                    return diff;
                }
                if s.shader_pack_modal.is_some() {
                    return false;
                }
                if let Some(modal) = &mut s.override_modal {
                    let max_s = modal.max_scroll(modal.rows().len());
                    if max_s == 0 {
                        return false;
                    }
                    let next = (modal.scroll as i32 + step).clamp(0, max_s as i32) as usize;
                    let diff = next != modal.scroll;
                    modal.scroll = next;
                    return diff;
                }
                if s.tab == Tab::Settings
                    && s.settings_sub == SettingsSub::Overrides
                    && s.override_entries.len() > OV_VISIBLE_ROWS
                {
                    let max_s = s.override_entries.len().saturating_sub(OV_VISIBLE_ROWS);
                    let next = (s.override_scroll as i32 + step).clamp(0, max_s as i32) as usize;
                    let diff = next != s.override_scroll;
                    s.override_scroll = next;
                    scrolled_overrides = diff;
                    return diff;
                }
                if s.tab == Tab::Profiles && s.profiles.len() > PROF_VISIBLE_ROWS {
                    let max_s = s.profiles.len().saturating_sub(PROF_VISIBLE_ROWS);
                    let next = (s.profile_scroll as i32 + step).clamp(0, max_s as i32) as usize;
                    let diff = next != s.profile_scroll;
                    s.profile_scroll = next;
                    return diff;
                }
                false
            })
            .unwrap_or(false);
            if scrolled_overrides {
                commit_override_edit(window);
            }
            if changed {
                again(window);
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
            let (x, y) = place();
            let back = message == WM_RBUTTONDOWN;

            // If a dropdown popup is open, handle clicks inside it or dismiss it first.
            let drop_hit = with(|s| {
                let drop = s.open_dropdown.as_ref()?;
                if let Some(idx) = drop.item_at(x, y) {
                    Some(Result::Ok((drop.what, idx)))
                } else if drop.contains(x, y) {
                    Some(Err(true))
                } else {
                    s.open_dropdown = None;
                    Some(Err(false))
                }
            })
            .flatten();

            if let Some(res) = drop_hit {
                match res {
                    Result::Ok((what, idx)) => {
                        if !back {
                            apply_dropdown_choice(window, what, idx);
                        }
                        return 0;
                    }
                    Err(true) => return 0,
                    Err(false) => {
                        again(window);
                        return 0;
                    }
                }
            }

            // If the Optimized Shader Pack modal is open, it owns clicks on the stage.
            enum SpClick {
                Confirm,
                Dismiss,
                Inside,
            }
            let sp_click = with(|s| {
                s.shader_pack_modal.as_ref()?;
                let hit = |r: [i32; 4]| (r[0]..r[0] + r[2]).contains(&x) && (r[1]..r[1] + r[3]).contains(&y);
                if hit(SP_CONFIRM_RECT) {
                    Some(SpClick::Confirm)
                } else if hit(SP_CLOSE_RECT) || hit(SP_CANCEL_RECT) || !ShaderPackModal::contains(x, y) {
                    Some(SpClick::Dismiss)
                } else {
                    Some(SpClick::Inside)
                }
            })
            .flatten();

            if let Some(sc) = sp_click {
                if !back {
                    match sc {
                        SpClick::Confirm => start_shader_pack_install(window),
                        SpClick::Dismiss => close_shader_pack_modal(window, true),
                        SpClick::Inside => {}
                    }
                }
                return 0;
            }

            // If the `+ Add Override` modal is open, it owns clicks on the stage.
            enum ModalClick {
                Close,
                CatDropdown(usize),
                Pick(String, String),
                Inside,
            }
            let modal_click = with(|s| {
                let modal = s.override_modal.as_ref()?;
                if (MODAL_CLOSE_RECT[0]..MODAL_CLOSE_RECT[0] + MODAL_CLOSE_RECT[2]).contains(&x)
                    && (MODAL_CLOSE_RECT[1]..MODAL_CLOSE_RECT[1] + MODAL_CLOSE_RECT[3]).contains(&y)
                {
                    return Some(ModalClick::Close);
                }
                if !OverrideModal::contains(x, y) {
                    return Some(ModalClick::Close);
                }
                if (MODAL_CAT_BOX[0]..MODAL_CAT_BOX[0] + MODAL_CAT_BOX[2]).contains(&x)
                    && (MODAL_CAT_BOX[1]..MODAL_CAT_BOX[1] + MODAL_CAT_BOX[3]).contains(&y)
                {
                    return Some(ModalClick::CatDropdown(modal.category));
                }
                let rows = modal.rows();
                if let Some(idx) = modal.row_at(x, y, rows.len()) {
                    return match &rows[idx] {
                        ModalRow::Custom(k) => Some(ModalClick::Pick(k.clone(), "1".to_owned())),
                        ModalRow::Catalog(spec) => Some(ModalClick::Pick(spec.key.to_owned(), spec.default.to_owned())),
                    };
                }
                Some(ModalClick::Inside)
            })
            .flatten();

            if let Some(mc) = modal_click {
                if !back {
                    match mc {
                        ModalClick::Close => close_override_modal(window),
                        ModalClick::CatDropdown(cur) => {
                            with(|s| s.open_dropdown = Some(build_modal_cat_dropdown(cur)));
                            again(window);
                        }
                        ModalClick::Pick(k, v) => add_override_entry(window, k, v),
                        ModalClick::Inside => {}
                    }
                }
                return 0;
            }

            // Check Launch Overrides table hits BEFORE committing/clearing focus.
            if !back
                && let Some(ov_hit) = with(|s| override_hit_at(s, x, y)).flatten()
            {
                match ov_hit {
                    OverrideHit::Value(row_i) => {
                        begin_override_edit(window, row_i);
                        return 0;
                    }
                    OverrideHit::Preset(row_i, hi) => {
                        commit_override_edit(window);
                        let updated = with(|s| {
                            if let Some((key, val)) = s.override_entries.get_mut(row_i)
                                && let Some(spec) = overrides::lookup(key)
                                && let Some(&hint) = spec.hints.get(hi)
                            {
                                *val = hint.to_owned();
                                s.choices.extra = overrides::format_extra(&s.override_entries);
                                return true;
                            }
                            false
                        })
                        .unwrap_or(false);
                        if updated {
                            let _ = keep(&chosen(window));
                            refresh_cache(window);
                            again(window);
                        }
                        return 0;
                    }
                    OverrideHit::Remove(row_i) => {
                        remove_override_entry(window, row_i);
                        return 0;
                    }
                    OverrideHit::Row(_) => {
                        commit_override_edit(window);
                        // SAFETY: our window.
                        unsafe { SetFocus(window) };
                        return 0;
                    }
                }
            }

            commit_override_edit(window);
            // SAFETY: our window.
            unsafe { SetFocus(window) };

            // Check profile list row click on Tab::Profiles.
            if !back
                && !BUSY.load(Ordering::Acquire)
                && let Some(row_idx) = with(|s| profile_row_at(s, x, y)).flatten()
            {
                let saved = with(|s| {
                    if let Some(p) = s.profiles.get(row_idx) {
                        s.choices.save_profile = if p.is_default { String::new() } else { p.name.clone() };
                        s.status = format!("当前存档配置档：{}", p.name);
                        return Some(s.choices.clone());
                    }
                    None
                })
                .flatten();
                if let Some(c) = saved {
                    let _ = keep(&c);
                }
                again(window);
                return 0;
            }

            let hit = with(|s| under(s, x, y)).flatten();
            if let Some(n) = hit {
                if !back || matches!(WIDGETS[n].kind, Kind::Dropdown | Kind::CompactDropdown | Kind::GpuPill) {
                    pressed(window, n, back);
                }
            } else if message == WM_LBUTTONDOWN && y < TOP_H {
                // Drag the frameless launcher by any empty region of the top bar.
                // SAFETY: standard Win32 title-bar drag initiation for our window.
                unsafe {
                    ReleaseCapture();
                    SendMessageW(window, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
                }
            }
            0
        }
        WM_SETCURSOR if (l & 0xffff) as u32 == HTCLIENT => {
            if w as HWND != window {
                // SAFETY: let child EDIT controls keep their I-beam cursor.
                return unsafe { DefWindowProcW(window, message, w, l) };
            }
            let mut at = POINT::default();
            // SAFETY: pointer position in our window's client space.
            let cursor_kind = unsafe {
                GetCursorPos(&mut at);
                ScreenToClient(window, &mut at);
                let dpi = DPI.load(Ordering::Relaxed) as i32;
                let (cx, cy) = (at.x * 96 / dpi, at.y * 96 / dpi);
                with(|s| {
                    if let Some(drop) = &s.open_dropdown {
                        return if drop.item_at(cx, cy).is_some() { 1 } else { 0 };
                    }
                    if s.shader_pack_modal.is_some() {
                        let hit = |r: [i32; 4]| (r[0]..r[0] + r[2]).contains(&cx) && (r[1]..r[1] + r[3]).contains(&cy);
                        return if hit(SP_CLOSE_RECT) || hit(SP_CONFIRM_RECT) || hit(SP_CANCEL_RECT) {
                            1
                        } else {
                            0
                        };
                    }
                    if let Some(modal) = &s.override_modal {
                        let on_close = (MODAL_CLOSE_RECT[0]..MODAL_CLOSE_RECT[0] + MODAL_CLOSE_RECT[2]).contains(&cx)
                            && (MODAL_CLOSE_RECT[1]..MODAL_CLOSE_RECT[1] + MODAL_CLOSE_RECT[3]).contains(&cy);
                        let on_cat = (MODAL_CAT_BOX[0]..MODAL_CAT_BOX[0] + MODAL_CAT_BOX[2]).contains(&cx)
                            && (MODAL_CAT_BOX[1]..MODAL_CAT_BOX[1] + MODAL_CAT_BOX[3]).contains(&cy);
                        let on_row = modal.row_at(cx, cy, modal.rows().len()).is_some();
                        return if on_close || on_cat || on_row { 1 } else { 0 };
                    }
                    if let Some(hit) = override_hit_at(s, cx, cy) {
                        return match hit {
                            OverrideHit::Value(_) => 2, // I-beam on clickable Value box
                            OverrideHit::Preset(_, _) | OverrideHit::Remove(_) => 1,
                            OverrideHit::Row(_) => 0,
                        };
                    }
                    if profile_row_at(s, cx, cy).is_some() && !BUSY.load(Ordering::Acquire) {
                        return 1;
                    }
                    let on_w = under(s, cx, cy).is_some_and(|n| {
                        let w = &WIDGETS[n];
                        if matches!(w.what, What::HomeStatusArea | What::DockStatusArea) && s.progress.is_some() {
                            return false;
                        }
                        if w.what == What::GpuSelect && s.gpus.len() < 2 {
                            return false;
                        }
                        usable(w.what, &s.choices, s.cache, s.progress.is_some())
                    });
                    if on_w { 1 } else { 0 }
                })
                .unwrap_or(0)
            };
            let idc = match cursor_kind {
                1 => IDC_HAND,
                2 => IDC_IBEAM,
                _ => IDC_ARROW,
            };
            // SAFETY: a standard system cursor.
            unsafe { SetCursor(LoadCursorW(null_mut(), idc)) };
            1
        }
        WM_CTLCOLOREDIT => {
            static BRUSH: OnceLock<usize> = OnceLock::new();
            // SAFETY: the edit's own device context; a brush for the process's life.
            unsafe {
                let is_val = l as HWND == GetDlgItem(window, OVERRIDE_VAL_EDIT);
                SetTextColor(w as HDC, colour(if is_val { ACCENT } else { INK }));
                SetBkColor(w as HDC, colour(FIELD_RGB));
                *BRUSH.get_or_init(|| CreateSolidBrush(colour(FIELD_RGB)) as usize) as LRESULT
            }
        }
        WM_COMMAND if (w >> 16) as u32 == EN_CHANGE => {
            if SYNCING_EDIT.load(Ordering::Acquire) {
                return 0;
            }
            let id = (w & 0xffff) as i32;
            if id == EXE {
                let exe = text(window, EXE);
                with(|s| s.choices.exe = exe.trim().trim_matches('"').to_owned());
                refresh_profiles(window);
            } else if id == OVERRIDE_VAL_EDIT {
                let val = text(window, OVERRIDE_VAL_EDIT).replace([';', '\r', '\n'], " ");
                with(|s| {
                    if let Some(row_i) = s.override_editing
                        && let Some((_, slot)) = s.override_entries.get_mut(row_i)
                    {
                        *slot = val;
                        s.choices.extra = overrides::format_extra(&s.override_entries);
                    }
                });
            } else if id == OVERRIDE_SEARCH_EDIT {
                let q = text(window, OVERRIDE_SEARCH_EDIT);
                with(|s| {
                    if let Some(modal) = &mut s.override_modal {
                        modal.query = q;
                        modal.scroll = 0;
                        modal.hot_row = None;
                    }
                });
                again(window);
            }
            0
        }
        WM_KEYDOWN if w == usize::from(VK_RETURN) => {
            if with(|s| s.shader_pack_modal.is_some()).unwrap_or(false) {
                start_shader_pack_install(window);
                return 0;
            }
            if with(|s| s.override_editing.is_some()).unwrap_or(false) {
                commit_override_edit(window);
                // SAFETY: return focus to launcher window after committing inline value.
                unsafe { SetFocus(window) };
                return 0;
            }
            if let Some((k, v)) = with(|s| {
                let modal = s.override_modal.as_ref()?;
                let rows = modal.rows();
                match rows.first()? {
                    ModalRow::Custom(k) => Some((k.clone(), "1".to_owned())),
                    ModalRow::Catalog(spec) => Some((spec.key.to_owned(), spec.default.to_owned())),
                }
            })
            .flatten()
            {
                add_override_entry(window, k, v);
                return 0;
            }
            if !BUSY.load(Ordering::Acquire) {
                act(window, What::HomePlay);
            }
            0
        }
        WM_KEYDOWN if w == usize::from(VK_ESCAPE) => {
            let closed_drop = with(|s| s.open_dropdown.take().is_some()).unwrap_or(false);
            if closed_drop {
                again(window);
                return 0;
            }
            if with(|s| s.shader_pack_modal.is_some()).unwrap_or(false) {
                close_shader_pack_modal(window, true);
                return 0;
            }
            if with(|s| s.override_modal.is_some()).unwrap_or(false) {
                close_override_modal(window);
                return 0;
            }
            if with(|s| s.override_editing.is_some()).unwrap_or(false) {
                commit_override_edit(window);
                // SAFETY: return focus to launcher window.
                unsafe { SetFocus(window) };
                return 0;
            }
            let on_play = with(|s| s.tab == Tab::Play).unwrap_or(true);
            if on_play {
                // SAFETY: a message to our window.
                unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
            } else {
                switch_tab(window, Tab::Play);
            }
            0
        }
        WM_KEYDOWN if w == usize::from(b'Q') || w == usize::from(b'E') => {
            if let Some(cur) = with(|s| s.tab) {
                switch_tab(window, if w == usize::from(b'Q') { cur.prev() } else { cur.next() });
            }
            0
        }
        AGILITY_CHECK => {
            if !BUSY.load(Ordering::Acquire)
                && agility::needs_install()
                && agility::prompt_on_startup(window)
            {
                start_agility_install(window);
            } else {
                // SAFETY: posts first-launch shader pack offer after Agility check.
                unsafe { PostMessageW(window, SHADER_PACK_CHECK, 0, 0) };
            }
            0
        }
        AGILITY_DONE => {
            BUSY.store(false, Ordering::Release);
            let mut ok = false;
            if let Some(result) = AGILITY_RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() {
                if result.is_ok() {
                    ok = true;
                    status(
                        window,
                        &format!("D3D12 Agility SDK {} 已安装，可以启动。", agility::SDK_VERSION),
                    );
                } else {
                    status(window, "D3D12 Agility SDK 安装失败。");
                }
                again(window);
                agility::notify_result(window, &result);
            }
            if ok {
                // SAFETY: offer optimized shader pack once Agility finishes installing.
                unsafe { PostMessageW(window, SHADER_PACK_CHECK, 0, 0) };
            }
            0
        }
        SHADER_PACK_CHECK => {
            if !BUSY.load(Ordering::Acquire) {
                if shader_pack::is_installed() {
                    start_shader_pack_update_check(window);
                } else {
                    let should_offer = with(|s| {
                        !s.choices.shader_pack_prompted && s.shader_pack_modal.is_none()
                    })
                    .unwrap_or(false);
                    if should_offer {
                        open_shader_pack_modal(window, true, None);
                    }
                }
            }
            0
        }
        SHADER_PACK_UPDATE => {
            if let Some(rel) = SHADER_PACK_UPDATE_RESULT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let can_prompt = !BUSY.load(Ordering::Acquire)
                    && with(|s| s.shader_pack_modal.is_none() && s.override_modal.is_none())
                        .unwrap_or(false)
                    && shader_pack::is_installed();
                if can_prompt {
                    open_shader_pack_modal(window, false, Some(rel));
                }
            }
            0
        }
        SHADER_PACK_DONE => {
            BUSY.store(false, Ordering::Release);
            if let Some(result) = SHADER_PACK_RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() {
                match result {
                    Result::Ok(stats) => {
                        let cleared = with(|s| {
                            if !s.choices.shader_pack_dismissed.is_empty() {
                                s.choices.shader_pack_dismissed.clear();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                        if cleared {
                            let _ = keep(&chosen(window));
                        }
                        let ver = if stats.tag.is_empty() {
                            String::new()
                        } else {
                            format!(" {}", stats.tag)
                        };
                        status(
                            window,
                            &format!(
                                "已安装优化着色器包{ver}（{} 个着色器，{:.1} MB）。点击“先预热”开始编译。",
                                fmt_num(stats.written),
                                stats.bytes as f64 / (1024.0 * 1024.0),
                            ),
                        );
                        refresh_cache(window);
                    }
                    Err(err) if err.eq_ignore_ascii_case("cancelled") => {
                        status(window, "着色器包下载已取消。");
                    }
                    Err(err) => {
                        status(window, "优化着色器包下载失败。");
                        say(
                            window,
                            &format!(
                                "无法下载优化着色器包：\n{err}\n\n\
                                 可随时在 设置 \u{2192} 引擎与缓存 \u{2192} 着色器包 中重试，\
                                 或手动解压：\n{}\n到：\n{}",
                                shader_pack::DOWNLOAD_URL,
                                shader_pack::target_dir().display(),
                            ),
                        );
                    }
                }
                again(window);
            }
            0
        }
        CACHE_CLEAR_DONE => {
            BUSY.store(false, Ordering::Release);
            if let Some(report) = CACHE_CLEAR_RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() {
                if let Some(error) = report.config_error {
                    status(window, "无法清理缓存。");
                    say(window, &format!("无法加载缓存配置：{error}"));
                } else if !report.failed.is_empty() {
                    let names = report.failed.join(", ");
                    status(
                        window,
                        &format!(
                            "已部分清理缓存（释放 {} MiB）；无法删除：{names}。",
                            report.freed_bytes >> 20
                        ),
                    );
                    say(
                        window,
                        &format!(
                            "部分缓存文件夹无法删除（{names}）。\n\n\
                             请关闭正在使用它们的游戏或程序后重试。"
                        ),
                    );
                } else {
                    status(
                        window,
                        &format!(
                            "缓存已清理（{} MiB）；下次启动会重新构建。",
                            report.freed_bytes >> 20
                        ),
                    );
                }
            }
            refresh_cache(window);
            again(window);
            0
        }
        UPDATE_DONE => {
            UPDATE_CHECKING.store(false, Ordering::Release);
            again(window);
            let Some(result) = UPDATE_RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() else {
                return 0;
            };
            // SAFETY: standard Win32 window state queries on the UI thread.
            let visible = unsafe { IsWindow(window) != 0 && IsWindowVisible(window) != 0 };
            let title = wide("ReVIctory - 更新");
            match result {
                Result::Err(error) => {
                    status(window, "无法检查更新。");
                    if visible {
                        let text = wide(&format!("无法检查更新：\n{error}"));
                        // SAFETY: our window and NUL-terminated strings on the UI thread.
                        unsafe { MessageBoxW(window, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING) };
                    }
                }
                Result::Ok((tag, url)) if newer_release(&tag, env!("CARGO_PKG_VERSION")) => {
                    status(window, &format!("有可用更新：{tag}。"));
                    if visible {
                        let text = wide(&format!(
                            "发现新版本：{tag}（当前构建为 v{}）。\n\n要打开它的发布页面吗？",
                            env!("CARGO_PKG_VERSION")
                        ));
                        // SAFETY: our window and NUL-terminated strings on the UI thread.
                        let answer = unsafe {
                            MessageBoxW(window, text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONINFORMATION)
                        };
                        if answer == IDYES {
                            let url = safe_release_url(&url);
                            let operation = wide("open");
                            // SAFETY: STA COM init + validated HTTPS GitHub releases URL on the UI thread.
                            unsafe {
                                let _ = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
                                ShellExecuteW(
                                    window,
                                    operation.as_ptr(),
                                    wide(&url).as_ptr(),
                                    null(),
                                    null(),
                                    SW_SHOWNORMAL,
                                );
                            }
                        }
                    }
                }
                Result::Ok(_) => {
                    status(window, &format!("已是最新版本（v{}）。", env!("CARGO_PKG_VERSION")));
                    if visible {
                        let text = wide(&format!("当前构建已是最新版本（v{}）。", env!("CARGO_PKG_VERSION")));
                        // SAFETY: our window and NUL-terminated strings on the UI thread.
                        unsafe { MessageBoxW(window, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION) };
                    }
                }
            }
            0
        }
        DONE => {
            let (code, play) = (w as u32, l == Job::Play as LPARAM);
            show(window, kept());
            refresh_profiles(window);
            refresh_cache(window);
            // SAFETY: our window.
            unsafe {
                ShowWindow(window, SW_SHOW);
                SetForegroundWindow(window);
            }
            match code {
                0 if play => status(window, &ended_with_summary()),
                0 => status(window, "完成。"),
                CANCELLED_CODE => status(window, "已取消。"),
                u32::MAX => status(window, "未启动。"),
                _ => status(window, &format!("以 {code:#010X} 结束。请查看日志：launcher-output.txt 和最新的运行日志。")),
            }
            0
        }
        WM_CLOSE => {
            if BUSY.load(Ordering::Acquire) {
                let msg = if with(|s| s.progress.is_some()).unwrap_or(false) {
                    "着色器或管线构建正在进行。请先点击“取消”，或等待完成。"
                } else {
                    "请等待当前任务结束（或关闭它的窗口）。"
                };
                say(window, msg);
                return 0;
            }
            let _ = keep(&chosen(window));
            // SAFETY: our window.
            unsafe { DestroyWindow(window) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: as the system called us.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// The editable child controls (shown only on the settings sub-tab/cell/modal that owns them).
fn edits(window: HWND) {
    for (id, [x, y, w, h], size, face, hint) in [
        (EXE, [270, 137, 708, 18], 13, "Segoe UI", "game_scarlett_master.exe"),
        (OVERRIDE_VAL_EDIT, [0, 0, 150, 18], 12, "Consolas", "值"),
        (
            OVERRIDE_SEARCH_EDIT,
            [MODAL_SEARCH_BOX[0] + 10, MODAL_SEARCH_BOX[1] + 8, MODAL_SEARCH_BOX[2] - 20, 18],
            12,
            "Segoe UI",
            "搜索 VICTORY_* 名称、描述，或输入自定义变量…",
        ),
    ] {
        // SAFETY: a control in our window, with a font for the process's life.
        unsafe {
            let edit = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide("").as_ptr(),
                WS_CHILD | WS_TABSTOP | ES_AUTOHSCROLL as u32,
                px(x),
                px(y),
                px(w),
                px(h),
                window,
                id as usize as _,
                GetModuleHandleW(null()),
                null(),
            );
            let font = CreateFontW(-px(size), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
            SendMessageW(edit, WM_SETFONT, font as usize, 1);
            SendMessageW(edit, EM_SETCUEBANNER, 1, wide(hint).as_ptr() as isize);
            EnableWindow(edit, 1);
        }
    }
}

/// Shows the launcher until it is closed.
pub(super) fn run() -> Result<()> {
    let mut processes = [0u32; 4];
    let mut token = 0;
    let startup = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    // SAFETY: a buffer of that length. Started from Explorer the console is
    // ours alone, and not needed. GDI+ for the life of the process.
    unsafe {
        if GetConsoleProcessList(processes.as_mut_ptr(), processes.len() as u32) == 1 {
            FreeConsole();
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        DPI.store(GetDpiForSystem().max(96), Ordering::Relaxed);
        anyhow::ensure!(GdiplusStartup(&mut token, &startup, null_mut()) == Ok, "GDI+ 无法启动");
    }
    let mut first = kept();
    let (title_data_dir, profiles) = load_save_profiles(&first.exe);
    if !profiles::is_default_name(&first.save_profile)
        && !profiles.iter().any(|p| p.name.eq_ignore_ascii_case(&first.save_profile))
    {
        first.save_profile.clear();
    }
    let gpus = detected_gpus().to_vec();
    let gpu = selected_gpu(&first.adapter);
    let pf = pagefile::probe();
    let ready = if first.exe.is_empty() { "请选择游戏程序以开始。" } else { "就绪。" };
    let initial_overrides = overrides::parse_extra(&first.extra);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State {
        choices: first.clone(),
        tab: Tab::Play,
        settings_sub: SettingsSub::Display,
        advanced_engine: false,
        hot: None,
        hot_profile_row: None,
        profile_scroll: 0,
        override_entries: initial_overrides,
        override_scroll: 0,
        override_editing: None,
        override_hot: None,
        override_modal: None,
        shader_pack_modal: None,
        open_dropdown: None,
        selected: first_inspectable(SettingsSub::Display),
        status: ready.to_owned(),
        cache: CacheHealth::Checking,
        progress: None,
        gpu,
        gpus,
        pagefile: pf,
        title_data_dir,
        profiles,
    });
    let class = wide(super::LAUNCHER_CLASS);
    // SAFETY: a window class and frameless launcher window; messages are handled on this thread.
    unsafe {
        let instance = GetModuleHandleW(null());
        let icon_big = LoadImageW(
            instance,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
            LR_DEFAULTCOLOR,
        );
        let icon_small = LoadImageW(
            instance,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        );
        let description = WNDCLASSW {
            style: CS_DBLCLKS | CS_DROPSHADOW,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hIcon: icon_big,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        anyhow::ensure!(RegisterClassW(&description) != 0, "the launcher's window class was refused");
        let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU | WS_CLIPCHILDREN;
        let (w, h) = (px(WIDTH), px(HEIGHT));
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;
        let name = wide("ReVIctory");
        let window = CreateWindowExW(0, class.as_ptr(), name.as_ptr(), style, x, y, w, h, null_mut(), null_mut(), instance, null());
        anyhow::ensure!(!window.is_null(), "the launcher's window could not be made");
        if !icon_big.is_null() {
            SendMessageW(window, WM_SETICON, ICON_BIG as WPARAM, icon_big as LPARAM);
        }
        if !icon_small.is_null() {
            SendMessageW(window, WM_SETICON, ICON_SMALL as WPARAM, icon_small as LPARAM);
        }
        let corner_round = 3i32; // DWMWCP_ROUNDSMALL (crisp sharp corners)
        let border = colour(0x292d36);
        DwmSetWindowAttribute(window, 33, (&raw const corner_round).cast(), 4);
        DwmSetWindowAttribute(window, 34, (&raw const border).cast(), 4);
        edits(window);
        sync_edits(window, Tab::Play, SettingsSub::Display);
        show(window, first);
        refresh_cache(window);
        ShowWindow(window, SW_SHOW);
        PostMessageW(window, AGILITY_CHECK, 0, 0);
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if message.message == WM_KEYDOWN
                && message.hwnd != window
                && (message.wParam == usize::from(VK_RETURN) || message.wParam == usize::from(VK_ESCAPE))
            {
                SendMessageW(window, WM_KEYDOWN, message.wParam, message.lParam);
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Result::Ok(())
}

#[cfg(test)]
impl State {
    fn clone_for_test(&self) -> Self {
        Self {
            choices: self.choices.clone(),
            tab: self.tab,
            settings_sub: self.settings_sub,
            advanced_engine: self.advanced_engine,
            hot: self.hot,
            hot_profile_row: self.hot_profile_row,
            profile_scroll: self.profile_scroll,
            override_entries: self.override_entries.clone(),
            override_scroll: self.override_scroll,
            override_editing: self.override_editing,
            override_hot: self.override_hot,
            override_modal: self.override_modal.clone(),
            shader_pack_modal: self.shader_pack_modal.clone(),
            open_dropdown: self.open_dropdown.clone(),
            selected: self.selected,
            status: self.status.clone(),
            cache: self.cache,
            progress: self.progress.clone(),
            gpu: self.gpu.clone(),
            gpus: self.gpus.clone(),
            pagefile: self.pagefile.clone(),
            title_data_dir: self.title_data_dir.clone(),
            profiles: self.profiles.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state(tab: Tab, sub: SettingsSub, advanced_engine: bool) -> State {
        let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let low_pf = PagefileInfo {
            live_mb: 8_192,
            phys_mb: 32_768,
            configured_initial_mb: 0,
            configured_max_mb: 0,
            system_managed: true,
            drive: "C:".into(),
            free_mb: 120_000,
        };
        State {
            choices: Choices { exe, ..Choices::default() },
            tab,
            settings_sub: sub,
            advanced_engine,
            hot: None,
            hot_profile_row: None,
            profile_scroll: 0,
            override_entries: Vec::new(),
            override_scroll: 0,
            override_editing: None,
            override_hot: None,
            override_modal: None,
            shader_pack_modal: None,
            open_dropdown: None,
            selected: first_inspectable(sub),
            status: "就绪。".into(),
            cache: CacheHealth::Checking,
            progress: None,
            gpu: Some(AdapterInfo {
                vendor: GpuVendor::Nvidia,
                vendor_id: 0x10de,
                device_id: 0x2783,
                name: "NVIDIA GeForce RTX 4070 SUPER".into(),
                vram_mb: 12288,
            }),
            gpus: Vec::new(),
            pagefile: low_pf,
            title_data_dir: None,
            profiles: Vec::new(),
        }
    }

    #[test]
    fn nothing_lies_over_anything_else_or_outside() {
        let views = [
            (Tab::Play, SettingsSub::Display, false),
            (Tab::Settings, SettingsSub::Display, false),
            (Tab::Settings, SettingsSub::Upscaling, false),
            (Tab::Settings, SettingsSub::Game, false),
            (Tab::Settings, SettingsSub::Engine, false),
            (Tab::Settings, SettingsSub::Engine, true),
            (Tab::Settings, SettingsSub::Overrides, false),
            (Tab::Profiles, SettingsSub::Display, false),
        ];
        for (tab, sub, adv) in views {
            let state = test_state(tab, sub, adv);
            let visible: Vec<(usize, &Widget)> = WIDGETS.iter().enumerate().filter(|(_, w)| widget_visible(w, &state)).collect();
            for (pos, &(n, a)) in visible.iter().enumerate() {
                let [x, y, w, h] = widget_rect(a, &state);
                assert!(x >= 0 && y >= 0 && x + w <= WIDTH && y + h <= HEIGHT, "{tab:?}/{sub:?} {:?}", a.what);
                for &(_, b) in &visible[pos + 1..] {
                    // `ToolsLogs` ("OPEN FOLDER") is intentionally nested inside the `Log` row.
                    if matches!((a.what, b.what), (What::ToolsLogs, What::Log) | (What::Log, What::ToolsLogs)) {
                        continue;
                    }
                    let [bx, by, bw, bh] = widget_rect(b, &state);
                    let apart = x + w <= bx || bx + bw <= x || y + h <= by || by + bh <= y;
                    assert!(apart, "{tab:?}/{sub:?}: {:?} and {:?}", a.what, b.what);
                }
                assert_eq!(under(&state, x + w / 2, y + h / 2), Some(n), "{tab:?}/{sub:?} {:?}", a.what);
            }
        }
    }

    #[test]
    fn override_table_hit_testing_matches_cells() {
        let mut st = test_state(Tab::Settings, SettingsSub::Overrides, false);
        st.override_entries = vec![
            ("VICTORY_VIGNETTE".into(), "0".into()),
            ("VICTORY_LOD_SCALE".into(), "0.75".into()),
        ];
        let row0_y = OV_TABLE_Y + OV_HEADER_H + OV_ROW_H / 2;
        assert_eq!(override_hit_at(&st, OV_TABLE_X + 30, row0_y), Some(OverrideHit::Row(0)));
        assert_eq!(override_hit_at(&st, OV_COL_VAL_X + 40, row0_y), Some(OverrideHit::Value(0)));
        assert_eq!(override_hit_at(&st, OV_COL_DEL_X + 12, row0_y), Some(OverrideHit::Remove(0)));
        // Preset chips sit on the right side of the Description & Quick Values column.
        let hints = overrides::lookup("VICTORY_VIGNETTE").unwrap().hints;
        let prects = override_preset_rects(0, hints);
        assert_eq!(prects.len(), 2);
        assert_eq!(
            override_hit_at(&st, prects[0][0] + prects[0][2] / 2, prects[0][1] + prects[0][3] / 2),
            Some(OverrideHit::Preset(0, 0))
        );
        assert_eq!(
            override_hit_at(&st, prects[1][0] + prects[1][2] / 2, prects[1][1] + prects[1][3] / 2),
            Some(OverrideHit::Preset(0, 1))
        );
    }

    #[test]
    fn values_are_gone_through() {
        let mut c = Choices::default();
        for what in [
            What::Fsr,
            What::FsrVersion,
            What::FramegenVersion,
            What::Resolution,
            What::Cap,
            What::Console,
            What::HdrPeak,
            What::Inplace,
            What::Threads,
            What::Prompts,
        ] {
            let all = values(what, &c).0.len();
            for at in 0..all {
                choose(what, at, &mut c);
                assert_eq!(values(what, &c).1, at, "{what:?}");
            }
        }
        // Reset console back to Series X before testing 3440x1440 ultrawide
        // (the loop above ends on Series S, which caps output at 1920x1080).
        choose(What::Console, 0, &mut c);
        let uw_idx = OUTPUT_RESOLUTIONS.iter().position(|(k, _)| *k == "3440x1440").unwrap();
        choose(What::Resolution, uw_idx, &mut c);
        assert!(c.ultrawide);
        choose(What::Resolution, 0, &mut c);
        assert!(!c.ultrawide);
        c.output = "3000x2000".into();
        assert_eq!(values(What::Resolution, &c).0.last().unwrap(), "3000x2000（自定义）");
        c.cap = "20.000".into();
        assert_eq!(values(What::Cap, &c).0.last().unwrap(), "50 fps");
        // AMD / non-NVIDIA hides NVIDIA DLSS and DLSS FG options; NVIDIA exposes both.
        let amd = Choices::default_for(Some(GpuVendor::Amd));
        assert_eq!(values(What::FsrVersion, &amd).0, vec!["FSR 4", "FSR 3.1"]);
        assert_eq!(values(What::FramegenVersion, &amd).0, vec!["FSR 4", "FSR 3.1"]);
        let nv = Choices::default_for(Some(GpuVendor::Nvidia));
        assert_eq!(values(What::FsrVersion, &nv).0, vec!["FSR 4", "FSR 3.1", "NVIDIA DLSS"]);
        assert_eq!(
            values(What::FramegenVersion, &nv).0,
            vec![
                "FSR 4",
                "FSR 3.1",
                "DLSS FG (2x)",
                "DLSS FG (3x)",
                "DLSS FG (4x)",
                "DLSS FG (5x)",
                "DLSS FG (6x)"
            ]
        );
        // Ultra Performance tier renders at 1/3 scale.
        assert_eq!(upscaler_render_size(4, (3840, 2160)), Some((1280, 720)));
        assert_eq!(upscaler_render_size(4, (5120, 2160)), Some((1706, 720)));
    }

    #[test]
    fn cache_summary_warns_when_no_pipeline_is_recorded() {
        let partial = CacheHealth::NeedsWork(crate::launcher::CacheCounts {
            shaders_fresh: true,
            shaders_any: true,
            shaders_count: 25_985,
            known_total: 83_702,
            known_missing: 80_874,
        });
        let (msg, col) = cache_summary(partial);
        assert!(msg.contains("条管线需要预热"), "{msg}");
        assert_eq!(col, AMBER);
        let warmed_all = CacheHealth::Warm(crate::launcher::CacheCounts {
            shaders_fresh: true,
            shaders_any: true,
            shaders_count: 25_985,
            known_total: 84_000,
            known_missing: 0,
        });
        assert_eq!(cache_summary(warmed_all).1, GOOD);
        let no_known = CacheHealth::Warm(crate::launcher::CacheCounts {
            shaders_fresh: true,
            shaders_any: true,
            shaders_count: 25_985,
            known_total: 0,
            known_missing: 0,
        });
        assert_eq!(cache_summary(no_known).1, GOOD);
    }

    #[test]
    fn play_requires_warm_cache_unless_cancelling() {
        let c = Choices::default();
        let warm = CacheHealth::Warm(crate::launcher::CacheCounts {
            shaders_fresh: true,
            shaders_any: true,
            shaders_count: 15_000,
            known_total: 84_000,
            known_missing: 0,
        });
        let warm_only = CacheHealth::NeedsWork(crate::launcher::CacheCounts {
            shaders_fresh: true,
            shaders_any: true,
            shaders_count: 15_000,
            known_total: 84_000,
            known_missing: 82_020,
        });
        let stale_both = CacheHealth::NeedsWork(crate::launcher::CacheCounts {
            shaders_fresh: false,
            shaders_any: true,
            shaders_count: 0,
            known_total: 84_000,
            known_missing: 84_000,
        });
        assert!(!usable(What::HomePlay, &c, CacheHealth::Checking, false));
        assert!(usable(What::HomePlay, &c, CacheHealth::Cold, false));
        assert!(usable(What::HomePlay, &c, warm_only, false));
        assert!(usable(What::HomePlay, &c, warm, false));
        assert!(usable(What::DockPlay, &c, CacheHealth::Checking, true));
        assert_eq!(warm_jobs_for(CacheHealth::Cold), vec![Job::Shaders, Job::WarmAll]);
        assert_eq!(warm_jobs_for(stale_both), vec![Job::Shaders, Job::WarmAll]);
        assert_eq!(warm_jobs_for(warm_only), vec![Job::WarmAll]);
        assert!(warm_jobs_for(warm).is_empty());
    }

    #[test]
    fn embedded_assets_decode_and_tabs_render() {
        let mut token = 0;
        let startup = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        // SAFETY: initialize GDI+ for headless bitmap verification.
        unsafe {
            assert_eq!(GdiplusStartup(&mut token, &startup, null_mut()), Ok);
        }
        let a = assets();
        assert_ne!(a.background, 0, "embedded background JPEG did not decode");
        assert_ne!(a.logo, 0, "embedded ReVIctory logo PNG did not decode");
        assert!(a.logo_w > 200 && a.logo_h > 100);

        let dump_dir = std::env::var_os("VICTORY_LAUNCHER_SHOTS").map(std::path::PathBuf::from);
        let sample = Choices {
            exe: r"C:\Games\Title\title.exe".into(),
            fsr: 1,
            fsr4: true,
            framegen: true,
            output: "3440x1440".into(),
            ultrawide: true,
            cap: "16.667".into(),
            ..Choices::default()
        };
        let amd_gpu = Some(AdapterInfo {
            vendor: GpuVendor::Amd,
            vendor_id: 0x1002,
            device_id: 0,
            name: "AMD Radeon RX 9070 XT".into(),
            vram_mb: 16384,
        });
        let nv_gpu = Some(AdapterInfo {
            vendor: GpuVendor::Nvidia,
            vendor_id: 0x10de,
            device_id: 0,
            name: "NVIDIA GeForce RTX 4080".into(),
            vram_mb: 16384,
        });
        let pf_ok = PagefileInfo {
            live_mb: 32_768,
            phys_mb: 32_768,
            configured_initial_mb: 32_768,
            configured_max_mb: 49_152,
            system_managed: false,
            drive: "C:".into(),
            free_mb: 120_000,
        };
        let sample_profiles = vec![
            ProfileInfo {
                name: "Default".into(),
                gamertag: "Player".into(),
                is_default: true,
                saves_dir: PathBuf::from(r"C:\Data\7952987A\saves"),
                bytes: 14_800_000,
                files: 18,
                modified_secs: None,
            },
            ProfileInfo {
                name: "Freeroam".into(),
                gamertag: "Freeroam".into(),
                is_default: false,
                saves_dir: PathBuf::from(r"C:\Data\7952987A\save-profiles\Freeroam"),
                bytes: 8_100_000,
                files: 6,
                modified_secs: None,
            },
        ];

        let warm_cache = CacheHealth::Warm(crate::launcher::CacheCounts {
            shaders_fresh: true,
            shaders_any: true,
            shaders_count: 15_000,
            known_total: 84_000,
            known_missing: 0,
        });

        let sample_overrides = vec![
            ("VICTORY_LOD_SCALE".to_string(), "0.75".to_string()),
            ("VICTORY_VIGNETTE".to_string(), "0".to_string()),
            ("VICTORY_PIPELINE_WAIT_MS".to_string(), "10".to_string()),
        ];

        let mut scenarios: Vec<(&str, State)> = vec![
            (
                "play",
                State {
                    choices: sample.clone(),
                    tab: Tab::Play,
                    settings_sub: SettingsSub::Display,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: None,
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap(), nv_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "settings_display",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Display,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: sample_overrides.clone(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: first_inspectable(SettingsSub::Display),
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "settings_upscaling",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Upscaling,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: first_inspectable(SettingsSub::Upscaling),
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "settings_game",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Game,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: first_inspectable(SettingsSub::Game),
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "settings_engine_collapsed",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Engine,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: first_inspectable(SettingsSub::Engine),
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "settings_engine",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Engine,
                    advanced_engine: true,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: first_inspectable(SettingsSub::Engine),
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: nv_gpu.clone(),
                    gpus: vec![nv_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "settings_overrides",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Overrides,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: sample_overrides.clone(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: Some(OverrideHit::Row(0)),
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: None,
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "override_modal_open",
                State {
                    choices: sample.clone(),
                    tab: Tab::Settings,
                    settings_sub: SettingsSub::Overrides,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: sample_overrides,
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: Some(OverrideModal::default()),
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: None,
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "shader_pack_modal_open",
                State {
                    choices: sample.clone(),
                    tab: Tab::Play,
                    settings_sub: SettingsSub::Display,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: Some(ShaderPackModal {
                        installed_count: 0,
                        installed_tag: None,
                        available_update: None,
                        first_launch: true,
                        hot_close: false,
                        hot_confirm: true,
                        hot_cancel: false,
                    }),
                    open_dropdown: None,
                    selected: None,
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu.clone(),
                    gpus: vec![amd_gpu.clone().unwrap()],
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "profiles",
                State {
                    choices: sample.clone(),
                    tab: Tab::Profiles,
                    settings_sub: SettingsSub::Display,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: None,
                    status: "就绪。".into(),
                    cache: warm_cache,
                    progress: None,
                    gpu: amd_gpu,
                    gpus: Vec::new(),
                    pagefile: pf_ok.clone(),
                    title_data_dir: Some(PathBuf::from(r"C:\Data\7952987A")),
                    profiles: sample_profiles.clone(),
                },
            ),
            (
                "progress",
                State {
                    choices: sample,
                    tab: Tab::Play,
                    settings_sub: SettingsSub::Display,
                    advanced_engine: false,
                    hot: None,
                    hot_profile_row: None,
                    profile_scroll: 0,
                    override_entries: Vec::new(),
                    override_scroll: 0,
                    override_editing: None,
                    override_hot: None,
                    override_modal: None,
                    shader_pack_modal: None,
                    open_dropdown: None,
                    selected: None,
                    status: "正在预热全部已知管线…".into(),
                    cache: CacheHealth::Checking,
                    progress: Some(Progress {
                        step: 2,
                        steps: 2,
                        title: "正在预热全部已知管线".into(),
                        done: 1_280,
                        total: 2_000,
                        detail: "1,280 / 2,000 \u{00b7} 420 已缓存，860 已编译 \u{00b7} 14 秒".into(),
                    }),
                    gpu: nv_gpu,
                    gpus: Vec::new(),
                    pagefile: pf_ok,
                    title_data_dir: None,
                    profiles: sample_profiles,
                },
            ),
        ];

        // Also render an open resolution dropdown popup to verify dropdown rendering.
        let mut drop_state = scenarios[1].1.clone_for_test();
        let res_w = WIDGETS.iter().find(|w| w.what == What::Resolution).unwrap();
        drop_state.open_dropdown = build_dropdown(res_w, &drop_state);
        assert!(drop_state.open_dropdown.is_some());
        scenarios.push(("dropdown_open", drop_state));

        for (name, st) in scenarios {
            // SAFETY: headless 32-bit DIB render via exact `draw()` path.
            unsafe {
                let screen = GetDC(null_mut());
                let dc = CreateCompatibleDC(screen);
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: WIDTH,
                        biHeight: -HEIGHT,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut c_void = null_mut();
                let dib = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                assert!(!dib.is_null() && !bits.is_null());
                let old = SelectObject(dc, dib);
                SetBkMode(dc, TRANSPARENT as i32);
                let mut graphics = null_mut();
                assert_eq!(GdipCreateFromHDC(dc, &mut graphics), Ok);
                GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
                GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
                let canvas = Canvas { graphics, dc };
                draw(&canvas, &st);
                GdipDeleteGraphics(graphics);
                GdiFlush();
                if let Some(dir) = &dump_dir {
                    let _ = std::fs::create_dir_all(dir);
                    let len = (WIDTH * HEIGHT * 4) as usize;
                    let raw = std::slice::from_raw_parts(bits as *const u8, len);
                    let _ = std::fs::write(dir.join(format!("{name}.bgra")), raw);
                }
                SelectObject(dc, old);
                DeleteObject(dib);
                DeleteDC(dc);
                ReleaseDC(null_mut(), screen);
            }
        }
    }

    #[test]
    fn newer_release_handles_semver_trailing_zeros_and_prereleases() {
        assert!(newer_release("v0.5.1", "0.5.0"));
        assert!(newer_release("v0.10.0", "0.5.9"));
        assert!(!newer_release("v0.5.0", "0.5.0"));
        assert!(!newer_release("v0.5.0.0", "0.5.0"));
        assert!(!newer_release("v0.5", "0.5.0"));
        assert!(!newer_release("v0.5.0-rc1", "0.5.0"));
        assert!(newer_release("v0.5.0", "0.5.0-rc1"));
        assert!(newer_release("v0.5.1-rc1", "0.5.0"));
        assert!(newer_release("v0.5.0-rc2", "0.5.0-rc1"));
        assert!(!newer_release("not-a-version", "0.5.0"));
    }

    #[test]
    fn safe_release_url_restricts_to_repo_releases() {
        let valid = "https://github.com/ReTerryDavis/ReVIctory/releases/tag/v0.5.1";
        assert_eq!(safe_release_url(valid), valid);
        assert_eq!(safe_release_url("cmd.exe"), RELEASES_FALLBACK);
        assert_eq!(safe_release_url("file:///C:/Windows/System32/calc.exe"), RELEASES_FALLBACK);
        assert_eq!(safe_release_url("https://evil.example/releases/tag/v1.0.0"), RELEASES_FALLBACK);
        assert_eq!(
            safe_release_url("https://github.com/ReTerryDavis/ReVIctory/releases/tag/v1.0.0 foo"),
            RELEASES_FALLBACK
        );
    }

    #[test]
    fn json_string_field_extracts_tag_and_url() {
        let sample = r#"{"tag_name": "v0.6.0", "html_url":"https://github.com/ReTerryDavis/ReVIctory/releases/tag/v0.6.0"}"#;
        assert_eq!(json_string_field(sample, "tag_name").as_deref(), Some("v0.6.0"));
        assert_eq!(
            json_string_field(sample, "html_url").as_deref(),
            Some("https://github.com/ReTerryDavis/ReVIctory/releases/tag/v0.6.0")
        );
        assert_eq!(json_string_field(sample, "missing"), None);
    }
}
