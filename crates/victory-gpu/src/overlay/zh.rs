//! Chinese text for the F1 in-game menu.
//!
//! The menu is drawn by egui from strings built all over `ui.rs`, `live.rs`
//! and `feed.rs`.  Rather than fork every one of those call sites, the
//! helpers that put text on screen pass it through [`tr`], which maps the
//! menu's English wording to Chinese and leaves anything unknown (variable
//! names, GPU names, numbers) as it was.

#![allow(dead_code)]

/// Chinese for a menu string, or the string itself when it has no entry.
pub(crate) fn tr(s: &str) -> String {
    if let Some(t) = exact(s) {
        return t.to_owned();
    }
    // Strings built with format! around a number or a name.
    if let Some(n) = s.strip_suffix(" active") {
        return format!("{n} 项生效");
    }
    if let Some(n) = s.strip_suffix(" frames") {
        return format!("{n} 帧");
    }
    if let Some(n) = s.strip_suffix(" compiling") {
        return format!("{n} 个正在编译");
    }
    if let Some(n) = s.strip_suffix(" / frame") {
        return format!("{n} / 帧");
    }
    if let Some(n) = s.strip_suffix(" s ago") {
        return format!("{n} 秒前");
    }
    if let Some(n) = s.strip_suffix(" set") {
        return format!("{n} 已设置");
    }
    if let Some(n) = s.strip_prefix("Level ") {
        return format!("等级 {n}");
    }
    if let Some(n) = s.strip_suffix(" ms avg · ") {
        return format!("{n} ms 平均 · ");
    }
    s.to_owned()
}

/// True when the text has a Chinese character (for tab width).
pub(crate) fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| c as u32 >= 0x2e80)
}

fn exact(s: &str) -> Option<&'static str> {
    Some(match s {
        // Tabs and headings.
        "PERFORMANCE" => "性能",
        "GAME SETTINGS" => "游戏设置",
        "LIGHTING" => "光照",
        "RUNTIME" => "运行",
        "TOOLS" => "工具",
        "CHEATS" => "作弊",
        "SETTINGS" => "设置",
        "FRAME TIME HISTORY" => "帧时间历史",
        "FRAME PIPELINE" => "帧管线",
        "COMMAND TRANSLATORS" => "命令翻译",
        "HARDWARE & CPU" => "硬件与 CPU",
        "MEMORY & VRAM" => "内存与显存",
        "TEXTURES & PIPELINES" => "纹理与管线",
        "FRAME PACING" => "帧节奏",
        "TEXTURES & STREAMING" => "纹理与流送",
        "PIPELINES" => "管线",
        "OVERLAY & INTERFACE" => "覆盖层与界面",
        "UPSCALING & FRAME GENERATION" => "超分与帧生成",
        "GRAPHICS QUALITY" => "画质",
        "INDIRECT LIGHT" => "间接光",
        "CREASE SHADING" => "折痕阴影",
        "INDOOR REFLECTIONS" => "室内反射",
        "DEPTH STAND-INS" => "深度替代",
        "TELEMETRY & LOGGING" => "遥测与日志",
        "CACHES & CAPTURE" => "缓存与捕获",
        "PLAYER" => "玩家",
        "WANTED LEVEL" => "通缉等级",
        "WORLD & VEHICLE" => "世界与载具",
        "SPAWN VEHICLE" => "生成载具",
        "LIVE HOTKEYS" => "实时快捷键",
        "QUICK FPS CAP" => "快速帧率上限",
        "LAUNCH ENVIRONMENT" => "启动环境变量",
        "SESSION STATUS" => "会话状态",
        "Streaming" => "流送",
        "Title streaming (VICTORY_TITLE_STREAM_PROBE)" => "标题流送（VICTORY_TITLE_STREAM_PROBE）",
        "Title frames" => "标题帧",
        "Texture level pool" => "纹理层级池",
        "Batch ring" => "批次环",

        // Performance tab.
        "PRESENTED" => "呈现",
        "FRAME RATE" => "帧率",
        "FRAME TIME" => "帧时间",
        "90TH PERCENTILE" => "90% 分位",
        "1% LOW" => "1% 最低",
        "GPU busy" => "GPU 占用",
        "Submit thread" => "提交线程",
        "Copies / textures" => "拷贝 / 纹理",
        "List recording" => "列表录制",
        "Resolution & draws" => "分辨率与绘制",
        "Upscaler" => "超分",
        "Frame generation" => "帧生成",
        "Frame pacing" => "帧节奏",
        "Lighting" => "光照",
        "Overlay" => "覆盖层",
        "Post-processing" => "后期处理",
        "Textures" => "纹理",
        "Vignette" => "暗角",
        "Depth of field" => "景深",
        "Darkens screen corners and edges via the game's PostFX vignette layers (TimeCycle and effect vignettes). Switches live on the next frame and is remembered for future runs." => "通过游戏 PostFX 的暗角层（TimeCycle 与效果暗角）压暗画面四角与边缘。下一帧即时生效，并会记住设置供下次运行使用。",
        "Blurs out-of-focus foreground and background areas in gameplay and cutscenes via the game's DoF pass. Turning off skips the DoF passes cleanly on the next frame and is remembered for future runs." => "通过游戏的景深通道模糊游玩和过场中失焦的前景与背景。关闭后下一帧干净跳过景深通道，并会记住设置供下次运行使用。",
        "HUD-less UI pass" => "无 HUD UI 通道",
        "Draws skipped" => "跳过绘制",
        "Frame clock" => "帧时钟",
        "Translated calls" => "翻译调用",
        "Command lists" => "命令列表",
        "Submitted late" => "延迟提交",
        "Worst late list" => "最差延迟列表",
        "Inactive or waiting for first sample." => "未启用或等待首个采样。",
        "CPU load" => "CPU 负载",
        "VRAM" => "显存",
        "System RAM" => "系统内存",
        "Process commit" => "进程提交",
        "System commit" => "系统提交",
        "Texture queue" => "纹理队列",
        "Oldest due" => "最旧到期",
        "Uploaded total" => "上传总量",
        "Compiling now" => "正在编译",
        "Pipelines" => "管线",
        "Shader cache" => "着色器缓存",
        "Library" => "库",
        "Library recompiled" => "库重新编译",
        "Driver cache" => "驱动缓存",
        "Fresh compile" => "全新编译",
        "Other apps" => "其他应用",
        "Other" => "其他",
        "N/A" => "无",
        "Off" => "关",
        "On" => "开",
        "Uncapped" => "不限帧",
        "Native" => "原生",
        "Game native" => "游戏原生",
        "RT" => "光追",
        "Tex" => "纹理",
        "Buf" => "缓冲",

        // Inspector and settings.
        "RESTORE DEFAULT" => "恢复默认",
        "Active upscaler" => "当前超分",
        "Available" => "可用",
        "Inactive" => "未启用",
        "Quality knobs" => "画质选项",
        "PC FSR upscaler" => "PC FSR 超分",
        "PC FSR Upscaler" => "PC FSR 超分",
        "Replaces the console upscaler with AMD FidelityFX PC upscaling (3840×2160 output). Saved for the next launch unless overridden by command-line flags." =>
            "用 AMD FidelityFX PC 超分替换主机超分（输出 3840×2160）。会保存到下次启动，除非被命令行参数覆盖。",
        "FSR 3.1, or FSR 4 where the graphics card has it. Changes at once in a run with the PC upscaler; a short hitch while it is made." =>
            "FSR 3.1，显卡支持时可用 FSR 4。已启用 PC 超分的运行中会立即切换；切换时会有短暂卡顿。",
        "FSR version" => "FSR 版本",
        "FSR Version" => "FSR 版本",
        "Next launch" => "下次启动",
        "Active now" => "当前生效",
        "Variables" => "变量",
        "Selected" => "已选择",
        "Live value" => "当前值",
        "At launch" => "启动时",
        "Engine key" => "引擎键",
        "Pending" => "待应用",
        "Status" => "状态",
        "Current" => "当前",
        "Variable" => "变量",
        "Target rate" => "目标帧率",
        "Modified from launch" => "启动后已修改",
        "Verified" => "已验证",
        "Unavailable" => "不可用",
        "Ready" => "就绪",
        "Requires VICTORY_RECORD" => "需要 VICTORY_RECORD",

        // Lighting.
        "Indirect light stand-in is inactive this run (VICTORY_AMBIENT unset at launch, or ray tracing active)." =>
            "本次运行未启用间接光替代（启动时未设置 VICTORY_AMBIENT，或光线追踪已启用）。",
        "Adjust indirect light" => "调整间接光",
        "Toggle crease shading" => "开关折痕阴影",
        "Restore launch lighting" => "恢复启动时光照",

        // Runtime.
        "No VICTORY_* launch variables set." => "没有设置 VICTORY_* 启动变量。",
        "Inspect VICTORY_* variables" => "查看 VICTORY_* 变量",
        "Filter (e.g. VRAM, WIDE...)" => "筛选（例如 VRAM、WIDE...）",
        "CLEAR" => "清除",

        // Tools.
        "Dump performance counters" => "导出性能计数器",
        "Writes a full Stats snapshot (frametimes, GPU/CPU timings, draw counts, and translator stats) directly to the session log file." =>
            "把完整的统计数据（帧时间、GPU/CPU 耗时、绘制次数、翻译器统计）直接写入本次运行的日志。",
        "Log video memory breakdown" => "记录显存明细",
        "Records DXGI local/shared budget, residency pressure, and per-subsystem VRAM allocations (render targets, textures, buffers, BVH) into the log." =>
            "把 DXGI 本地/共享预算、驻留压力，以及各子系统的显存分配（渲染目标、纹理、缓冲、BVH）写入日志。",
        "Save pipeline library" => "保存管线库",
        "Flushes all newly compiled D3D12 host pipelines to disk immediately so they are ready on the next launch even if the process exits unexpectedly." =>
            "立即把所有新编译的 D3D12 主机管线写入磁盘，即使进程意外退出，下次启动也能直接使用。",
        "Record a frame" => "录制一帧",
        "Captures a single frame's command stream and render targets into the folder specified by VICTORY_RECORD for offline inspection." =>
            "把单帧的命令流和渲染目标保存到 VICTORY_RECORD 指定的目录，供离线检查。",
        "DUMP" => "导出",
        "LOG VRAM" => "记录显存",
        "SAVE CACHE" => "保存缓存",
        "CAPTURE" => "捕获",

        // Cheats.
        "Heal" => "治疗",
        "Clear wanted level" => "清除通缉",
        "Wanted level +1" => "通缉等级 +1",
        "Wanted level −1" => "通缉等级 −1",
        "Repair vehicle" => "修理载具",
        "Next weather" => "下一种天气",
        "Time of day" => "时间",
        "Spawn a cheat vehicle" => "生成作弊载具",
        "Add cash" => "增加现金",
        "God mode" => "无敌模式",
        "HEAL" => "治疗",
        "+$100K" => "+10 万",
        "+1 STAR" => "+1 星",
        "-1 STAR" => "-1 星",
        "REPAIR" => "修理",
        "NEXT" => "下一种",
        "Not checked." => "尚未检查。",
        "Story mode only. Disable under Runtime → Overlay & Interface → Cheats tab." =>
            "仅限故事模式。可在“运行 → 覆盖层与界面 → 作弊页签”中关闭。",
        "Time of Day" => "时间",
        "Spawn Vehicle" => "生成载具",
        "Verifying game code once loaded: each cheat is enabled only if its native game function matches." =>
            "游戏代码加载后会校验：只有原生函数匹配的作弊才可用。",
        "Cheats are off (Switches, Overlay, Cheats tab)." => "作弊已关闭（运行 → 覆盖层 → 作弊页签）。",
        "Not checked yet: the game's code is compared once it is loaded." => "尚未检查：游戏代码加载后才会比对。",
        "The game has not taken the last ones yet; try again in a moment." => "游戏还没处理上一次请求，请稍后再试。",
        "Asked; waiting for one of the game's threads." => "已请求，等待游戏线程处理。",
        "Asked; waiting for the game's settings update to take it." => "已请求，等待游戏设置更新生效。",
        "Forced; making it at the game's next frame." => "已强制，将在游戏下一帧生效。",
        "Cheats were turned off." => "作弊已关闭。",

        // Bottom bar and buttons.
        "BACK" => "返回",
        "HUD ON" => "HUD 开",
        "HUD OFF" => "HUD 关",
        "RESET LIGHTING" => "重置光照",
        "APPLY" => "应用",
        "REVERT" => "撤销",
        "FORCE APPLY" => "强制应用",
        "RESTORE ALL" => "全部恢复",
        "Q / E SWITCH TABS" => "Q / E 切换页签",
        "F6 / F7 AMBIENT  ·  F8 CREASES  ·  F9 RESET" => "F6 / F7 环境光  ·  F8 折痕  ·  F9 重置",
        "SETTINGS IDLE · QUEUED UNTIL ACTIVE" => "设置空闲 · 等待游戏生效",

        // FSR profiles.
        "Off (Native)" => "关闭（原生）",
        "Quality · 1440p" => "质量 · 1440p",
        "Balanced · 1270p" => "均衡 · 1270p",
        "Performance · 1080p" => "性能 · 1080p",
        "FSR 4 (auto)" => "FSR 4（自动）",

        _ => return None,
    })
}
