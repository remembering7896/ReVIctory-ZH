//! Known `VICTORY_*` launch override catalog and `Choices::extra` parser/serializer
//! for the launcher's Launch Overrides editor and searchable picker.

/// Metadata for a known `VICTORY_*` environment variable override.
#[derive(Clone, Copy, Debug)]
pub(super) struct OverrideSpec {
    pub key: &'static str,
    pub default: &'static str,
    pub category: &'static str,
    pub desc: &'static str,
    pub hints: &'static [&'static str],
}

/// Filter categories shown in the `+ Add Override` picker dropdown.
pub(super) const CATEGORIES: [&str; 7] = [
    "全部分类",
    "显示与相机",
    "画质与光照",
    "性能与 GPU",
    "内存与流式",
    "玩法与界面",
    "诊断",
];

/// Curated catalog of real `VICTORY_*` overrides supported by ReVIctory.
pub(super) const CATALOG: &[OverrideSpec] = &[
    // --- Display & Camera ---
    OverrideSpec {
        key: "VICTORY_WINDOW_MAX",
        default: "2560x1440",
        category: "显示与相机",
        desc: "限制窗口客户区尺寸，不改内部渲染目标。",
        hints: &["1920x1080", "2560x1440"],
    },
    OverrideSpec {
        key: "VICTORY_FRAME_INTERVAL_MS",
        default: "16.667",
        category: "显示与相机",
        desc: "精确帧间隔（毫秒；0 = 不限制，16.667 = 60 帧）。",
        hints: &["0", "16.667", "8.333"],
    },
    OverrideSpec {
        key: "VICTORY_ULTRAWIDE",
        default: "1",
        category: "显示与相机",
        desc: "强制 Hor+ 超宽屏比例补丁（0 或 1）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_BORDERLESS",
        default: "1",
        category: "显示与相机",
        desc: "以无边框全屏铺在主显示器上启动。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_OUTPUT",
        default: "3440x1440",
        category: "显示与相机",
        desc: "显式覆盖输出分辨率（宽x高 或 native）。",
        hints: &["native", "2560x1440", "3440x1440"],
    },
    OverrideSpec {
        key: "VICTORY_HDR10",
        default: "auto",
        category: "显示与相机",
        desc: "Windows 为显示器开启 HDR 时输出 HDR10（auto/1），否则从不（0）。由启动器的 HDR10 输出开关设置。",
        hints: &["0", "auto"],
    },
    OverrideSpec {
        key: "VICTORY_HDR_MAX_NITS",
        default: "1000",
        category: "显示与相机",
        desc: "游戏色调映射的峰值亮度（尼特，200-10000），替代显示器上报值。",
        hints: &["600", "1000", "1500"],
    },
    OverrideSpec {
        key: "VICTORY_HDR_PAPER_WHITE",
        default: "203",
        category: "显示与相机",
        desc: "SDR 白色的 HDR 亮度（F1/F3 覆盖层、Series S 界面、SDR 色调映射），单位尼特（80-500）。F1 内实时生效。",
        hints: &["150", "203", "300"],
    },
    OverrideSpec {
        key: "VICTORY_HDR_METADATA",
        default: "0",
        category: "显示与相机",
        desc: "0 = 不向交换链发送 HDR10 静态元数据（默认：用显示器自身峰值作为 mastering/MaxCLL）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_HDR_PLANE_SPACE",
        default: "0",
        category: "显示与相机",
        desc: "0 = 忽略游戏每帧声明的色彩空间；只要拿到了 HDR 模式，10 位画面就按 HDR 处理。",
        hints: &["0", "1"],
    },
    // --- Graphics & Lighting ---
    OverrideSpec {
        key: "VICTORY_AMBIENT",
        default: "0.8",
        category: "画质与光照",
        desc: "间接光照替代强度（0.0 关闭，默认 0.8）。",
        hints: &["0.0", "0.8", "1.2"],
    },
    OverrideSpec {
        key: "VICTORY_AMBIENT_AIR",
        default: "2.5",
        category: "画质与光照",
        desc: "室内空气散射限制倍数（0 = 保留游戏原版雾霭）。",
        hints: &["0", "2.5", "4.0"],
    },
    OverrideSpec {
        key: "VICTORY_REFLECT_STANDIN",
        default: "1.0",
        category: "画质与光照",
        desc: "非光追室内表面的反射替代强度。",
        hints: &["0", "1.0"],
    },
    OverrideSpec {
        key: "VICTORY_LOD_SCALE",
        default: "0.85",
        category: "画质与光照",
        desc: "几何与世界 LOD 距离倍数（越低远景越清晰）。",
        hints: &["0.7", "0.85", "1.0"],
    },
    OverrideSpec {
        key: "VICTORY_SMALL_CULL",
        default: "1.35",
        category: "画质与光照",
        desc: "小物体剔除距离倍数。",
        hints: &["1.0", "1.35", "1.75"],
    },
    OverrideSpec {
        key: "VICTORY_LOW_SHADOWS",
        default: "1024",
        category: "画质与光照",
        desc: "把太阳阴影图固定为 512、768、1024、1280、1536 或 2048 像素。",
        hints: &["512", "768", "1024", "1536"],
    },
    OverrideSpec {
        key: "VICTORY_SHADOW_CASCADES",
        default: "2",
        category: "画质与光照",
        desc: "太阳阴影的级联层数：1 到 3（游戏原版为 4）。",
        hints: &["1", "2", "3"],
    },
    OverrideSpec {
        key: "VICTORY_SHADOW_DIST",
        default: "low",
        category: "画质与光照",
        desc: "两个阴影距离都取最小值（低画质；不设则沿用游戏原值）。",
        hints: &["low"],
    },
    OverrideSpec {
        key: "VICTORY_LOW_VOLUMETRIC",
        default: "1",
        category: "画质与光照",
        desc: "体积雾/反射贴图降到 128 像素、7 级 mip（1 = 开启）。",
        hints: &["1"],
    },
    OverrideSpec {
        key: "VICTORY_TREE_TESS",
        default: "0",
        category: "画质与光照",
        desc: "关闭树木细分（0/off = 关闭，不设/1 = 游戏默认开启）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_WORLD_DIST_SCALE",
        default: "0.75",
        category: "画质与光照",
        desc: "世界 LOD 距离缩放：0.05 到 1.0（游戏原版为 1.0）。",
        hints: &["0.5", "0.75", "1.0"],
    },
    OverrideSpec {
        key: "VICTORY_VIGNETTE",
        default: "0",
        category: "画质与光照",
        desc: "切换后期屏幕边缘暗角（0 = 关，1 = 开）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_DOF",
        default: "0",
        category: "画质与光照",
        desc: "切换景深虚化通道（0 = 关，1 = 开）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_RT_PRESET",
        default: "nort",
        category: "画质与光照",
        desc: "覆盖光线追踪着色器预设（例如 nort）。",
        hints: &["nort", "default"],
    },
    OverrideSpec {
        key: "VICTORY_HW_RT",
        default: "1",
        category: "画质与光照",
        desc: "启用硬件 DXR 1.1 光线追踪（原生 BLAS/TLAS + 提升后的 RayQuery）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_BVH_BUILDER",
        default: "1",
        category: "画质与光照",
        desc: "启用软件光追 BVH 构建器（VICTORY_HW_RT=0 时的后备）。",
        hints: &["0", "1"],
    },
    // --- Performance & GPU ---
    OverrideSpec {
        key: "VICTORY_THIN_THREADS",
        default: "auto",
        category: "性能与 GPU",
        desc: "命令列表翻译的 thin 工作线程数（默认：CPU 核心数 - 2，1-32）。",
        hints: &["8", "12", "16", "24"],
    },
    OverrideSpec {
        key: "VICTORY_WIDE_THREADS",
        default: "8",
        category: "性能与 GPU",
        desc: "宽并行命令翻译工作线程数。",
        hints: &["4", "8", "10"],
    },
    OverrideSpec {
        key: "VICTORY_PIPELINE_WAIT_MS",
        default: "5",
        category: "性能与 GPU",
        desc: "每帧主机管线等待预算（毫秒）。",
        hints: &["0", "5", "50"],
    },
    OverrideSpec {
        key: "VICTORY_SHADER_OPT",
        default: "255",
        category: "性能与 GPU",
        desc: "DXIL 着色器优化器通道位掩码（0 = 关闭全部通道）。",
        hints: &["0", "255"],
    },
    OverrideSpec {
        key: "VICTORY_NATIVE_FP16",
        default: "1",
        category: "性能与 GPU",
        desc: "翻译后的着色器使用原生 FP16 运算。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_RECOMP",
        default: "2",
        category: "性能与 GPU",
        desc: "着色器重编译优化档位（0、1 或 2）。",
        hints: &["0", "1", "2"],
    },
    OverrideSpec {
        key: "VICTORY_D3D12_ADAPTER",
        default: "",
        category: "性能与 GPU",
        desc: "多 GPU 系统上按子串指定 DXGI 显卡适配器。",
        hints: &[],
    },
    OverrideSpec {
        key: "VICTORY_NVIDIA",
        default: "1",
        category: "性能与 GPU",
        desc: "强制开启或关闭 NVIDIA 兼容模式（0 或 1）。",
        hints: &["0", "1"],
    },
    // --- Memory & Streaming ---
    OverrideSpec {
        key: "VICTORY_INPLACE",
        default: "1",
        category: "内存与流式",
        desc: "就地内存模式：0 = 关，1 = Windows，2 = Windows + 缓冲区。",
        hints: &["0", "1", "2"],
    },
    OverrideSpec {
        key: "VICTORY_CARD_BUFFERS_MB",
        default: "1536",
        category: "内存与流式",
        desc: "常驻 GPU 缓冲区的显存预算（MiB）。",
        hints: &["1024", "1536", "2048"],
    },
    OverrideSpec {
        key: "VICTORY_TITLE_STREAM_RING",
        default: "32",
        category: "内存与流式",
        desc: "游戏资源任务的流式纹理环容量。",
        hints: &["16", "32", "64"],
    },
    OverrideSpec {
        key: "VICTORY_POOL_BLOCK_MB",
        default: "32",
        category: "内存与流式",
        desc: "纹理池分配块粒度（MiB）。",
        hints: &["16", "32", "64"],
    },
    // --- Gameplay & UI ---
    OverrideSpec {
        key: "VICTORY_SKIP_BINK",
        default: "intro",
        category: "玩法与界面",
        desc: "跳过 Bink 影片：intro（只跳过 4K 启动徽标）、all 或 0。",
        hints: &["intro", "all", "0"],
    },
    OverrideSpec {
        key: "VICTORY_PROMPTS",
        default: "playstation",
        category: "玩法与界面",
        desc: "游戏内按钮提示图标（xbox、playstation 或 keyboard）。",
        hints: &["xbox", "playstation", "keyboard"],
    },
    OverrideSpec {
        key: "VICTORY_KBM_GTA",
        default: "1",
        category: "玩法与界面",
        desc: "GTA V PC 风格键鼠绑定（F2 或 ` 切换鼠标视角）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_MOUSE_CAMERA",
        default: "direct",
        category: "玩法与界面",
        desc: "原生 1:1 鼠标镜头（direct = 原始位移，0 = 右摇杆平滑）。",
        hints: &["direct", "0"],
    },
    OverrideSpec {
        key: "VICTORY_MOUSE_CAMERA_SENS",
        default: "0.0015",
        category: "玩法与界面",
        desc: "1:1 鼠标镜头下每个原始鼠标计数对应的弧度。",
        hints: &["0.001", "0.0015", "0.0025"],
    },
    OverrideSpec {
        key: "VICTORY_MOUSE_RAW",
        default: "1",
        category: "玩法与界面",
        desc: "使用未经加速的 Win32 Raw Input 鼠标计数（0 = 强制用光标位移）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_MOUSE_SENS",
        default: "1.0",
        category: "玩法与界面",
        desc: "摇杆模式鼠标视角灵敏度倍数（轮盘/菜单中使用）。",
        hints: &["0.75", "1.0", "1.5"],
    },
    OverrideSpec {
        key: "VICTORY_MOUSE_INVERT_Y",
        default: "0",
        category: "玩法与界面",
        desc: "反转鼠标垂直视角轴（0 = 正常，1 = 反转）。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_KEYBOARD_DRIVING",
        default: "1",
        category: "玩法与界面",
        desc: "在汽车/摩托/船只上：W/S 油门刹车，Shift/Ctrl 倾斜，左/右键肩键。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_VEHICLE_AUTO_CENTER",
        default: "auto",
        category: "玩法与界面",
        desc: "载具跟随镜头自动回正：0 = 自由，auto = 保持 1.5 秒，1 = 原版。",
        hints: &["0", "auto", "1"],
    },
    OverrideSpec {
        key: "VICTORY_CHEATS",
        default: "1",
        category: "玩法与界面",
        desc: "在游戏内 F1 覆盖层菜单显示“作弊”页签。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_DEV_MODE",
        default: "1",
        category: "玩法与界面",
        desc: "在 F1 覆盖层菜单启用“开发”和“实时可调参数”页签。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_OVERLAY",
        default: "1",
        category: "玩法与界面",
        desc: "完全启用或禁用游戏内 F1/F3 覆盖层。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_PHONE_YOUTUBE",
        default: "1",
        category: "玩法与界面",
        desc: "在游戏内 3D 手机上启用自定义 WebView2 应用。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_DISCORD_PRESENCE",
        default: "0",
        category: "玩法与界面",
        desc: "切换 Discord Rich Presence 上报（0 = 关，1 = 开）。",
        hints: &["0", "1"],
    },
    // --- Diagnostics ---
    OverrideSpec {
        key: "VICTORY_D3D12_DRED",
        default: "1",
        category: "诊断",
        desc: "启用 D3D12 DRED 面包屑，便于排查 GPU 崩溃。",
        hints: &["0", "1"],
    },
    OverrideSpec {
        key: "VICTORY_PANEL_LOG",
        default: "1",
        category: "诊断",
        desc: "把慢呈现卡顿诊断（>150 ms）写进运行日志。",
        hints: &["0", "1"],
    },
];

/// Looks up metadata for a known `VICTORY_*` variable (case-insensitive).
pub(super) fn lookup(key: &str) -> Option<&'static OverrideSpec> {
    CATALOG.iter().find(|s| s.key.eq_ignore_ascii_case(key.trim()))
}

/// Parses `Choices::extra` (`KEY=VALUE; KEY2=VALUE2`) into an ordered list of
/// `(key, value)` pairs, deduplicating repeat keys (last value wins in place).
pub(super) fn parse_extra(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for piece in text.split(';') {
        let Some((k, v)) = piece.split_once('=') else {
            continue;
        };
        let k = k.trim();
        if k.is_empty() {
            continue;
        }
        let v = v.trim().to_owned();
        if let Some(existing) = out.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(k)) {
            existing.1 = v;
        } else {
            out.push((k.to_owned(), v));
        }
    }
    out
}

/// Serializes an ordered list of `(key, value)` overrides back into the
/// semicolon-separated `Choices::extra` format.
pub(super) fn format_extra(entries: &[(String, String)]) -> String {
    entries
        .iter()
        .filter(|(k, _)| !k.trim().is_empty())
        .map(|(k, v)| format!("{}={}", k.trim(), v.trim().replace([';', '\r', '\n'], " ")))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Filters `CATALOG` by optional category index (`0` = All Categories) and
/// case-insensitive search substring against key, category, or description.
pub(super) fn filter_catalog(query: &str, category_idx: usize) -> Vec<&'static OverrideSpec> {
    let cat_filter = CATEGORIES.get(category_idx).copied().filter(|_| category_idx > 0);
    let q = query.trim().to_ascii_lowercase();
    CATALOG
        .iter()
        .filter(|spec| {
            if let Some(cat) = cat_filter
                && spec.category != cat
            {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            spec.key.to_ascii_lowercase().contains(&q)
                || spec.desc.to_ascii_lowercase().contains(&q)
                || spec.category.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

/// If `query` looks like a custom variable name (not already an exact catalog
/// match), returns the normalized uppercase `VICTORY_*` candidate.
pub(super) fn custom_candidate(query: &str) -> Option<String> {
    let raw: String = query
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if raw.len() < 3 {
        return None;
    }
    let normalized = if raw.starts_with("VICTORY_") {
        if raw.len() <= "VICTORY_".len() {
            return None;
        }
        raw
    } else {
        format!("VICTORY_{raw}")
    };
    if lookup(&normalized).is_some() {
        return None;
    }
    Some(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_extra_roundtrip_and_deduplicate() {
        let parsed = parse_extra("VICTORY_LOD_SCALE=0.75; VICTORY_VIGNETTE=0; victory_lod_scale=0.65; junk");
        assert_eq!(
            parsed,
            vec![
                ("VICTORY_LOD_SCALE".to_owned(), "0.65".to_owned()),
                ("VICTORY_VIGNETTE".to_owned(), "0".to_owned()),
            ]
        );
        assert_eq!(format_extra(&parsed), "VICTORY_LOD_SCALE=0.65; VICTORY_VIGNETTE=0");
        assert_eq!(format_extra(&[]), "");
    }

    #[test]
    fn filter_catalog_matches_category_and_query() {
        assert_eq!(filter_catalog("", 0).len(), CATALOG.len());
        let diag = filter_catalog("", 6);
        assert!(!diag.is_empty());
        assert!(diag.iter().all(|s| s.category == "诊断"));
        let lod = filter_catalog("lod", 0);
        assert!(lod.iter().any(|s| s.key == "VICTORY_LOD_SCALE"));
    }

    #[test]
    fn catalog_carries_the_rage9_switches() {
        let keys = [
            "VICTORY_SMALL_CULL",
            "VICTORY_LOW_SHADOWS",
            "VICTORY_SHADOW_CASCADES",
            "VICTORY_SHADOW_DIST",
            "VICTORY_LOW_VOLUMETRIC",
            "VICTORY_TREE_TESS",
            "VICTORY_WORLD_DIST_SCALE",
        ];
        for key in keys {
            let spec = lookup(key).unwrap_or_else(|| panic!("{key} is not offered"));
            assert_eq!(spec.category, "画质与光照", "{key}");
            assert!(!spec.desc.is_empty(), "{key}");
        }
        // The editor's text carries them into the run as they are typed.
        let text = "VICTORY_SMALL_CULL=1.35; VICTORY_LOW_SHADOWS=1024; \
                    VICTORY_SHADOW_CASCADES=2; VICTORY_SHADOW_DIST=low; \
                    VICTORY_LOW_VOLUMETRIC=1; VICTORY_TREE_TESS=1; \
                    VICTORY_WORLD_DIST_SCALE=0.75";
        let parsed = parse_extra(text);
        assert_eq!(parsed.len(), keys.len(), "{parsed:?}");
        assert_eq!(format_extra(&parsed), text);
        // And the picker finds them by their names.
        let found = filter_catalog("shadow", 0);
        assert!(found.iter().any(|s| s.key == "VICTORY_LOW_SHADOWS"));
        assert!(found.iter().any(|s| s.key == "VICTORY_SHADOW_CASCADES"));
    }

    #[test]
    fn custom_candidate_normalizes_and_skips_known_keys() {
        assert_eq!(custom_candidate("my_flag"), Some("VICTORY_MY_FLAG".to_owned()));
        assert_eq!(custom_candidate("victory_custom_1"), Some("VICTORY_CUSTOM_1".to_owned()));
        assert_eq!(custom_candidate("VICTORY_VIGNETTE"), None);
        assert_eq!(custom_candidate("vignette"), None);
        assert_eq!(custom_candidate("ab"), None);
        assert_eq!(custom_candidate("VICTORY_"), None);
    }
}
