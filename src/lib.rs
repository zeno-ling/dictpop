// dictpop —— 划词翻译浮窗（Rust + CPUI）
// 监听 Wayland primary selection，划选文字自动弹出翻译气泡，思路对齐 fluent-read 的多引擎设计。

pub mod translate {
    use serde_json::Value;
    use std::time::Duration;

    #[derive(Debug, Clone)]
    pub struct Translation {
        pub text: String,
        pub src_lang: String,
        pub engine: &'static str,
    }

    /// 粗略判断是否以中文为主，决定译文目标语言
    pub fn target_for(text: &str) -> &'static str {
        let cjk = text.chars().filter(|c| {
            matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}')
        });
        let cjk = cjk.count();
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        if cjk * 2 > letters && cjk > 0 {
            "en"
        } else {
            "zh-CN"
        }
    }

    /// Google 翻译公开 web 端点（fluent-read google 引擎同源），免密钥
    pub fn google_gtx(text: &str, target: &str) -> Result<Translation, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;
        let url = format!(
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={target}&dt=t&q={}",
            urlencoding::encode(text)
        );
        let resp: Value = client
            .get(&url)
            .header("User-Agent", "Mozilla/5.0 (X11; Linux x86_64) dictpop/0.1")
            .send()
            .map_err(|e| format!("网络请求失败：{e}"))?
            .json()
            .map_err(|e| format!("响应解析失败：{e}"))?;
        let arr = resp
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v.as_array())
            .ok_or("响应结构异常")?;
        let text: String = arr
            .iter()
            .filter_map(|seg| seg.get(0).and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("");
        if text.is_empty() {
            return Err("翻译结果为空".into());
        }
        let src_lang = resp
            .get(2)
            .and_then(|v| v.as_str())
            .unwrap_or("auto")
            .to_string();
        Ok(Translation { text, src_lang, engine: "google" })
    }

    pub fn translate(text: &str) -> Result<Translation, String> {
        let target = target_for(text);
        google_gtx(text, target)
    }
}

/// 与 niri dictpop-rules.kdl 的锚点网格保持一致（7x7）
pub mod anchor {
    pub const XS: [f32; 7] = [10.0, 240.0, 470.0, 700.0, 930.0, 1160.0, 1376.0];
    pub const YS: [f32; 7] = [10.0, 170.0, 330.0, 490.0, 650.0, 810.0, 926.0];

    /// 光标逻辑坐标 → 最近的锚点标题（dictpop@r{r}c{c}）
    pub fn title_for(px: f32, py: f32) -> String {
        // 期望气泡左上角在光标左下方一点
        let (tx, ty) = (px - 14.0, py - 18.0);
        let (mut bi, mut bj) = (0usize, 0usize);
        let (mut bd, mut be) = (f32::MAX, f32::MAX);
        for (i, x) in XS.iter().enumerate() {
            let d = (x - tx).abs();
            if d < bd {
                bd = d;
                bi = i;
            }
        }
        for (j, y) in YS.iter().enumerate() {
            let d = (y - ty).abs();
            if d < be {
                be = d;
                bj = j;
            }
        }
        format!("dictpop@r{}c{}", bj, bi)
    }
}

pub mod cursor {
    use std::process::Command;

    /// 光标位置（逻辑坐标）+ 屏幕逻辑尺寸，供气泡定位
    pub fn pointer_logical() -> Option<(f32, f32, f32, f32)> {
        let out = Command::new("xdotool").arg("getmouselocation").output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout);
        let mut x = None;
        let mut y = None;
        for token in s.split_whitespace() {
            if let Some(v) = token.strip_prefix("x:") {
                x = v.parse::<f32>().ok();
            }
            if let Some(v) = token.strip_prefix("y:") {
                y = v.parse::<f32>().ok();
            }
        }
        let (px, py) = (x?, y?);

        // niri 输出 scale：XWayland 报物理像素，逻辑 = 物理 / scale
        let out = Command::new("niri").arg("msg").arg("--json").arg("outputs").output().ok()?;
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        let scale = v
            .as_object()?
            .values()
            .next()?
            .get("logical")?
            .get("scale")?
            .as_f64()? as f32;
        let (lx, ly) = (px / scale, py / scale);
        Some((lx, ly, lx, ly))
    }
}

pub mod selection {
    use std::process::Command;

    /// 读取 Wayland primary selection（当前划选的文字）
    pub fn primary() -> Option<String> {
        let out = Command::new("wl-paste")
            .arg("--primary")
            .arg("-n")
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

pub mod config {
    use serde_json::Value;
    use std::path::PathBuf;

    #[derive(Debug, Clone)]
    pub struct Config {
        /// "hotkey"：划选后按热键才翻译；"auto"：划选即翻译
        pub mode: String,
        pub min_len: usize,
        pub hide_after_sec: u64,
        pub max_len: usize,
    }

    impl Default for Config {
        fn default() -> Self {
            Self { mode: "hotkey".into(), min_len: 1, hide_after_sec: 8, max_len: 2000 }
        }
    }

    impl Config {
        pub fn load() -> Self {
            let path: PathBuf = std::env::var("HOME")
                .map(|h| PathBuf::from(h).join(".config/dictpop/config.json"))
                .unwrap_or_default();
            let Ok(raw) = std::fs::read_to_string(path) else {
                return Self::default();
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                return Self::default();
            };
            Self {
                mode: v.get("mode").and_then(|x| x.as_str()).unwrap_or("hotkey").to_string(),
                min_len: v.get("min_len").and_then(|x| x.as_u64()).unwrap_or(1) as usize,
                hide_after_sec: v.get("hide_after_sec").and_then(|x| x.as_u64()).unwrap_or(8),
                max_len: v.get("max_len").and_then(|x| x.as_u64()).unwrap_or(2000) as usize,
            }
        }
    }
}

// ---------- 应用 ----------

use cpui::{App, AppControl, Color, Key, Options, Theme, Ui, Window};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum Msg {
    Trigger { text: String, pos: Option<(f32, f32)> },
    Translated(Result<translate::Translation, String>),
    Tick,
}

struct Bubble {
    original: String,
    result: Result<translate::Translation, String>,
}

pub struct DictPopApp {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    started: bool,
    cfg: config::Config,
    bubble: Option<Bubble>,
    shown_at: Option<Instant>,
    last_sel: String,
    theme_set: bool,
}

impl DictPopApp {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            started: false,
            cfg: config::Config::load(),
            bubble: None,
            shown_at: None,
            last_sel: String::new(),
            theme_set: false,
        }
    }

    fn open_bubble(app: &mut AppControl<'_>) {
        if !app.windows().iter().any(|w| *w == Window::named("bubble")) {
            app.open_window(
                Window::named("bubble"),
                Options::new("dictpop")
                    .size(440, 260)
                    .decorations(false)
                    .app_id("dev.zeno.dictpop"),
            );
        }
    }
}

impl App for DictPopApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.theme_set {
            let mut t = Theme::dark();
            t.background = Color::hex(0x1e1d1af5);
            t.surface = Color::hex(0x24231ff5);
            t.muted = Color::hex(0x302e2a);
            t.border = Color::hex(0x3a3833);
            t.accent = Color::hex(0xd98a5f);
            ui.set_themes(
                {
                    let mut l = Theme::light();
                    l.background = Color::hex(0xf8f6f0f8);
                    l.surface = Color::hex(0xfdfcf8f8);
                    l.muted = Color::hex(0xecebe3);
                    l.border = Color::hex(0xdedccf);
                    l.accent = Color::hex(0xb4551e);
                    l
                },
                t,
            );
            self.theme_set = true;
        }

        if let Some(at) = self.shown_at {
            if at.elapsed() > Duration::from_secs(self.cfg.hide_after_sec) {
                let _ = self.tx.send(Msg::Tick);
            }
        }
        ui.request_repaint_after(Duration::from_millis(600));

        if ui.key_pressed(Key::Escape) {
            let _ = self.tx.send(Msg::Tick);
            return;
        }

        let Some(b) = &self.bubble else { return };
        let theme = ui.theme();

        ui.column().p(10).gap(6).fill().children(|ui| {
            // 状态行：引擎·方向 + 关闭
            ui.row().gap(6).children(|ui| {
                ui.text(match &b.result {
                    Ok(t) => format!("{} · {}→{}", t.engine, t.src_lang, translate::target_for(&b.original)),
                    Err(_) => "翻译失败".to_string(),
                })
                .muted()
                .text_sm();
                ui.spacer();
                if let Ok(t) = &b.result {
                    if ui.button("").icon(cpui::IconName::Copy).ghost().icon_only().clicked() {
                        ui.copy_text(&t.text);
                    }
                }
                if ui.button("").icon(cpui::IconName::Close).ghost().icon_only().clicked() {
                    let _ = self.tx.send(Msg::Tick);
                }
            });

            match &b.result {
                Ok(t) => {
                    // 译文为主
                    ui.text(&t.text).selectable();
                    // 原文一行弱化
                    ui.text(&b.original).muted().text_sm();
                }
                Err(e) => {
                    ui.text(e).text_color(theme.warning).text_sm();
                    ui.text(&b.original).muted().text_sm();
                }
            }
        });
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        // 启动后台：信号/划选监听线程
        if !self.started {
            self.started = true;
            let tx = self.tx.clone();
            let waker = app.waker();
            let cfg = self.cfg.clone();
            std::thread::spawn(move || {
                let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                signal_hook::flag::register(signal_hook::consts::signal::SIGUSR1, flag.clone()).ok();
                let mut last = String::new();
                loop {
                    std::thread::sleep(Duration::from_millis(150));
                    let hotkey = flag.swap(false, std::sync::atomic::Ordering::Relaxed);
                    let text = selection::primary().unwrap_or_default();
                    let text: String = text.trim().chars().take(cfg.max_len).collect();
                    let changed = !text.is_empty() && text != last;
                    if cfg.mode == "auto" && changed && text.chars().count() >= cfg.min_len {
                        last = text.clone();
                        if tx.send(Msg::Trigger { text, pos: None }).is_err() { break; }
                        waker.wake();
                    } else if hotkey && text.chars().count() >= cfg.min_len {
                        // 热键模式不去重：同一段文字再次按键也要重新弹出
                        last = text.clone();
                        if tx.send(Msg::Trigger { text, pos: None }).is_err() { break; }
                        waker.wake();
                    }
                }
            });
        }

        let mut close = false;
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Trigger { text, pos } => {
                    // 关掉旧泡，按光标位置重新开一个
                    if app.windows().iter().any(|w| *w == Window::named("bubble")) {
                        app.close_window(Window::named("bubble"));
                    }
                    self.bubble = Some(Bubble { original: text.clone(), result: Err("翻译中…".into()) });
                    self.shown_at = Some(Instant::now());
                    // 用锚点标题让 niri 规则把气泡放到光标附近
                    let title = if pos.is_none() {
                        match cursor::pointer_logical() {
                            Some((lx, ly, _, _)) => anchor::title_for(lx, ly),
                            None => "dictpop".to_string(),
                        }
                    } else {
                        "dictpop".to_string()
                    };
                    app.open_window(
                        Window::named("bubble"),
                        Options::new(title)
                            .size(320, 140)
                            .decorations(false)
                            .app_id("dev.zeno.dictpop"),
                    );
                    let tx = self.tx.clone();
                    let waker = app.waker();
                    std::thread::spawn(move || {
                        let result = translate::translate(&text);
                        let _ = tx.send(Msg::Translated(result));
                        waker.wake();
                    });
                }
                Msg::Translated(result) => {
                    if let Some(b) = &mut self.bubble {
                        b.result = result;
                    }
                    self.shown_at = Some(Instant::now());
                }
                Msg::Tick => close = true,
            }
        }
        if close {
            self.bubble = None;
            self.shown_at = None;
            if app.windows().iter().any(|w| *w == Window::named("bubble")) {
                app.close_window(Window::named("bubble"));
            }
        }
    }
}

pub fn run_app() -> Result<(), cpui::Error> {
    // 隐藏主窗口：应用本体只是后台监听 + 按需弹泡
    cpui::run(
        Options::new("dictpop")
            .visible(false)
            .size(1, 1)
            .app_id("dev.zeno.dictpop"),
        DictPopApp::new(),
    )
}
